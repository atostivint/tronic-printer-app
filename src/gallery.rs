//! The picture gallery: a folder you choose, its pictures as thumbnails, and an optional watcher
//! that prints new pictures dropped into the folder by itself.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Instant, SystemTime};

use image::{GenericImageView, ImageDecoder};
use rune::Image;

pub const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "bmp", "gif", "webp"];
/// Pictures read from a folder, newest first. A folder with more is cut here.
const MAX_ENTRIES: usize = 500;
/// Default number of thumbnails. Decoding 500 big JPEGs into GPU textures is expensive; 96 fills
/// a screen and a little scrolling without making the window open slowly. Kept below
/// [`MAX_LIMIT`] on purpose (#403): fresh installs are unaffected by the lower ceiling, only a
/// saved value above it is clamped (see `settings::parse`).
pub const DEFAULT_LIMIT: usize = 96;
/// Ceiling for the saved setting: the folder still keeps 500 names, but never decodes more than
/// this many pictures at once. Lowered from 240 to 120 (#403, audit #352): every thumbnail in
/// the window costs a decode, file IO and transient full-size memory, so halving the ceiling
/// bounds all three without changing the default. Mirrors `settings::MAX_GALLERY_LIMIT`; a test
/// in this file (and one in `app::tests`) keeps the two ceilings equal.
pub const MAX_LIMIT: usize = 120;
/// How often the folder is looked at while it is watched (auto-print) or on screen (Image tab,
/// drawer open). Off screen with the watcher off, `App::tick_gallery` does not look at all and
/// asks for no wake-up; coming back on screen forces one look (see `request_rescan`).
pub const SCAN_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
/// Largest side of a gallery thumbnail, in pixels. A tile draws at 118x92 pt, so 256 px covers
/// it at about 2x without keeping the picture at its native size: Rune's ImageCache::file
/// ignores the requested size for raster files and retains the full decode plus its whole mip
/// chain in Gallery::thumbs (audit #352 measured ~1.5 GB of that). 256x256 with mips is
/// ~0.35 MB per thumbnail at worst, against tens of MB for a full-resolution picture.
pub const THUMB_MAX_PX: u32 = 256;
/// Background workers decoding gallery thumbnails. Two bound the transient full-size
/// decode memory to about two pictures while still letting thumbnails pop in fast;
/// the image decoders themselves are single-threaded per picture here.
const THUMB_WORKERS: usize = 2;
/// One unit of background thumbnail work: (folder generation, picture path).
type ThumbJob = (u64, PathBuf);
/// What a thumb worker sends back: the job tag plus thumbnail_rgba's answer (None on
/// anything it cannot decode as a raster - the caller keeps its Rune fallback for those).
type ThumbResult = (u64, PathBuf, Option<(u32, u32, Vec<u8>)>);

/// Short weekday/month names for the seven day groups, full ones for the month groups. UTC, like
/// `render::today()`; no date crate is needed for a dozen fixed names.
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MONTHS_FULL: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub modified: SystemTime,
}

/// One section of the gallery, in display order. `label` is what the UI draws above the thumbnails:
/// "Favourites", "Today", "Sat 21 Nov" or "November 2026".
pub struct Group<'a> {
    pub label: String,
    pub entries: Vec<&'a Entry>,
}

/// Days since 1970-01-01 for a file's timestamp (UTC, the same clock `render::today()` uses).
fn days_of(t: SystemTime) -> i64 {
    t.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as i64 / 86_400).unwrap_or(0)
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm). A small local copy of
/// `render::theme::civil`: drawing tickets and grouping pictures are different domains, so the
/// gallery does not reach into the renderer for a date helper.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// A relative path joined with slashes on every platform: the same label in the UI and in
/// element keys whether the folder separator is a backslash or a slash.
pub(crate) fn slash_path(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

pub fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Decode a raster picture file straight to thumbnail-sized RGBA: (width, height, pixels),
/// each side at most THUMB_MAX_PX, aspect preserved, never upscaled. The full decode is
/// transient - it is dropped here, so only the small RGBA (and the mip chain Rune builds
/// from it) is retained by the caller.
///
/// Decoding mirrors Rune's own file decode (format guessed from the content, 8192x8192 /
/// 256 MB limits, EXIF orientation applied), because thumbnails used to come from there.
/// Triangle filtering, not Lanczos3: at 256 px the finer filter is not visible on screen
/// and costs most of a large downscale (the same trade label_prepare makes).
///
/// None for anything this cannot decode as a raster - missing or corrupt files, formats
/// outside the image crate features in use (SVG included), and pictures past the limits.
/// The caller keeps its old Rune file path for those, so SVG rasterization and the failed-
/// decode placeholder behave exactly as before. A codec panic is caught the same way
/// Rune catches it on its worker, and also becomes None.
pub fn thumbnail_rgba(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    thumbnail_rgba_sized(path, THUMB_MAX_PX)
}

fn thumbnail_rgba_sized(path: &Path, max_px: u32) -> Option<(u32, u32, Vec<u8>)> {
    if max_px == 0 {
        return None;
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(256 * 1024 * 1024);
        reader.limits(limits.clone());
        let mut decoder = reader.into_decoder().ok()?;
        limits.reserve(decoder.total_bytes()).ok()?;
        decoder.set_limits(limits).ok()?;
        let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
        let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
        image.apply_orientation(orientation);
        let (w, h) = image.dimensions();
        if w == 0 || h == 0 {
            return None;
        }
        let small = if w <= max_px && h <= max_px {
            image
        } else {
            image.resize(max_px, max_px, image::imageops::FilterType::Triangle)
        };
        let rgba = small.into_rgba8();
        let (w, h) = rgba.dimensions();
        Some((w, h, rgba.into_raw()))
    }))
    .ok()
    .flatten()
}

/// The pictures in `dir` and in every folder under it, newest first. An unreadable folder
/// is just empty.
///
/// The user's folder grew sub-folders (one per theme, say) and a flat scan showed nothing
/// there. Scanning recursively is the robust simple fix: every picture below the chosen
/// root gets its full path, so thumbnails, picking, dragging, favourites and the watcher
/// all keep working on nested pictures with no special case. Symlinked folders are not
/// entered, so a link loop cannot make the walk spin; the newest-first cut at
/// [`MAX_ENTRIES`] still bounds what is kept.
pub fn scan(dir: &Path) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut pending: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            let Ok(file_type) = e.file_type() else { continue };
            if file_type.is_dir() {
                pending.push(path);
                continue;
            }
            // A symlinked folder is not entered (loop guard above); a symlinked picture
            // file is kept, like the old flat scan kept it.
            if !is_image(&path) {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
            out.push(Entry { name, path, size: meta.len(), modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH) });
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)).then_with(|| a.path.cmp(&b.path)));
    out.truncate(MAX_ENTRIES);
    out
}

/// Spots pictures that arrive in a folder. The first look only takes note of what is there, so
/// pictures already in the folder never print; a new one counts once its size has stopped
/// changing between two looks (it is not half-copied any more).
#[derive(Default)]
pub struct Watch {
    seen: HashSet<PathBuf>,
    growing: HashMap<PathBuf, u64>,
    primed: bool,
}

impl Watch {
    pub fn reset(&mut self) {
        *self = Watch::default();
    }

    pub fn arrivals(&mut self, entries: &[Entry]) -> Vec<PathBuf> {
        if !self.primed {
            self.seen.extend(entries.iter().map(|e| e.path.clone()));
            self.primed = true;
            return Vec::new();
        }
        let mut arrived = Vec::new();
        for e in entries {
            if self.seen.contains(&e.path) {
                continue;
            }
            if self.growing.get(&e.path) == Some(&e.size) && e.size > 0 {
                self.growing.remove(&e.path);
                self.seen.insert(e.path.clone());
                arrived.push(e.path.clone());
            } else {
                self.growing.insert(e.path.clone(), e.size);
            }
        }
        // A file that vanished before it settled is forgotten.
        self.growing.retain(|p, _| entries.iter().any(|e| &e.path == p));
        arrived
    }
}

/// Everything the gallery keeps.
pub struct Gallery {
    pub dir: Option<PathBuf>,
    pub entries: Vec<Entry>,
    pub thumbs: HashMap<PathBuf, Image>,
    /// Thumbnail decodes queued or running on the background thumb workers, so the tick
    /// thread never decodes a picture itself (#398 follow-up: opening a gallery at the
    /// thumbnail ceiling of large pictures used to freeze the window for the sum of every
    /// decode). A path
    /// stays here from queue_thumbnail until its result is drained; generation tags on
    /// jobs and results let a folder change discard work queued before it.
    thumb_pending: HashSet<PathBuf>,
    /// Job sender for the thumb workers, spawned lazily on the first queued thumbnail.
    /// Dropping it (Gallery drop, or every job sent) closes the job channel and the
    /// detached workers exit after their current picture - no join, so no hang on drop.
    thumb_jobs: Option<mpsc::Sender<ThumbJob>>,
    /// Finished decodes waiting for the tick to drain them into thumbs.
    thumb_rx: Option<mpsc::Receiver<ThumbResult>>,
    /// Bumped by set_dir: jobs and results from an older folder are stale and dropped.
    thumb_gen: u64,
    /// Print new pictures as they arrive.
    pub auto: bool,
    pub watch: Watch,
    pub last_scan: Option<Instant>,
    /// How many times the folder was actually walked: a `rescan` past its interval gate, or a
    /// forced one. The tick's schedule is otherwise invisible from outside, so tests read this
    /// to prove no scan happened while the gallery was off screen.
    pub scan_count: u64,
    /// A rescan was asked for out of schedule (folder changed, or the gallery came back on
    /// screen): the next `rescan` walks the folder whatever the interval says, once.
    pub force_scan: bool,
    /// Pictures waiting for the printer to be free.
    pub queue: VecDeque<PathBuf>,
    /// How many pictures were printed by the watcher since it was switched on.
    pub auto_printed: usize,
    pub selected: Option<PathBuf>,
    /// Starred pictures, in the order they were starred. They stay shown even when newer pictures
    /// push them out of the newest-first window.
    pub favorites: Vec<PathBuf>,
    /// How many non-starred pictures get a thumbnail (the saved `gallery_limit`).
    pub limit: usize,
    /// Group the pictures by day and month, or show one plain "Newest" list.
    pub group_by_date: bool,
    /// The sub-folder being browsed, as a path relative to the chosen root. None shows
    /// every picture under the root (the recursive flat view); Some shows only the
    /// pictures directly in that folder. Session-only browsing state: the persisted
    /// setting stays the root in `dir`, so reopening the app starts at the whole folder.
    pub view_folder: Option<PathBuf>,
}

impl Default for Gallery {
    fn default() -> Self {
        Gallery {
            dir: None,
            entries: Vec::new(),
            thumbs: HashMap::new(),
            thumb_pending: HashSet::new(),
            thumb_jobs: None,
            thumb_rx: None,
            thumb_gen: 0,
            auto: false,
            watch: Watch::default(),
            last_scan: None,
            scan_count: 0,
            force_scan: false,
            queue: VecDeque::new(),
            auto_printed: 0,
            selected: None,
            favorites: Vec::new(),
            limit: DEFAULT_LIMIT,
            group_by_date: true,
            view_folder: None,
        }
    }
}

impl Gallery {
    pub fn is_favorite(&self, path: &Path) -> bool {
        self.favorites.iter().any(|p| p == path)
    }

    pub fn toggle_favorite(&mut self, path: PathBuf) {
        match self.favorites.iter().position(|p| *p == path) {
            Some(i) => {
                self.favorites.remove(i);
            }
            None => self.favorites.push(path),
        }
    }

    /// The path of a picture relative to the chosen root. Pictures handed in without the
    /// root prefix (tests, and starred paths from before) keep their own path, whose
    /// parent is then read as their folder.
    fn relative(&self, path: &Path) -> PathBuf {
        if let Some(root) = &self.dir {
            if let Ok(rel) = path.strip_prefix(root) {
                return rel.to_path_buf();
            }
        }
        path.to_path_buf()
    }

    fn parent_relative(&self, path: &Path) -> PathBuf {
        self.relative(path).parent().map(|p| p.to_path_buf()).unwrap_or_default()
    }

    /// Whether a picture belongs to the view on screen: everything when browsing the
    /// whole root, or only the pictures directly in the entered sub-folder.
    pub fn in_view(&self, entry: &Entry) -> bool {
        match &self.view_folder {
            None => true,
            Some(folder) => &self.parent_relative(&entry.path) == folder,
        }
    }

    /// What a tile says under its picture: the file name at the root, or the path from
    /// the root for a nested picture, so two pictures with the same name in different
    /// sub-folders stay tellable apart (and their element keys stay unique).
    pub fn entry_label(&self, entry: &Entry) -> String {
        let rel = self.relative(&entry.path);
        if rel.parent().is_some_and(|p| !p.as_os_str().is_empty()) {
            let label = slash_path(&rel);
            if !label.is_empty() {
                return label;
            }
        }
        entry.name.clone()
    }

    /// The immediate sub-folders of the view on screen, as paths relative to the root,
    /// sorted by their label. Derived from the pictures themselves, so a folder with no
    /// picture under it offers nothing to open.
    pub fn subfolders(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for entry in &self.entries {
            let parent = self.parent_relative(&entry.path);
            if parent.as_os_str().is_empty() {
                continue;
            }
            let folder = match &self.view_folder {
                None => match parent.components().next() {
                    Some(std::path::Component::Normal(first)) => PathBuf::from(first),
                    _ => continue,
                },
                Some(base) => {
                    let Ok(rest) = parent.strip_prefix(base) else { continue };
                    match rest.components().next() {
                        Some(std::path::Component::Normal(first)) => base.join(first),
                        _ => continue,
                    }
                }
            };
            if !out.contains(&folder) {
                out.push(folder);
            }
        }
        out.sort_by(|a, b| slash_path(a).to_lowercase().cmp(&slash_path(b).to_lowercase()).then_with(|| a.cmp(b)));
        out
    }

    /// Open a sub-folder (a path relative to the root, as [`Self::subfolders`] hands out).
    /// The watcher is left alone on purpose: new pictures in any sub-folder must still be
    /// noticed while another folder is being browsed.
    pub fn enter_folder(&mut self, folder: PathBuf) {
        if !folder.as_os_str().is_empty() {
            self.view_folder = Some(folder);
        }
    }

    /// Go one folder up: a nested folder returns to its parent folder, a top-level one
    /// to the whole root.
    pub fn leave_folder(&mut self) {
        self.view_folder = match &self.view_folder {
            None => None,
            Some(folder) => folder.parent().filter(|p| !p.as_os_str().is_empty()).map(|p| p.to_path_buf()),
        };
    }

    /// The starred pictures that are in the folder now, in the order they were starred.
    pub fn favorite_entries(&self) -> Vec<&Entry> {
        self.favorites.iter().filter_map(|f| self.entries.iter().find(|e| &e.path == f && self.in_view(e))).collect()
    }

    /// The newest pictures, up to `limit`, minus the starred ones, which have their own group.
    pub fn recent_entries(&self) -> Vec<&Entry> {
        self.entries.iter().filter(|e| !self.is_favorite(&e.path) && self.in_view(e)).take(self.limit).collect()
    }

    /// Every picture that gets a thumbnail: the starred ones and the newest. It is exactly the
    /// union of the groups below, so no thumbnail is made for a picture that is not on screen.
    pub fn shown(&self) -> impl Iterator<Item = &Entry> {
        let fav = self.favorite_entries();
        let recent = self.recent_entries();
        fav.into_iter().chain(recent)
    }

    /// The gallery's sections, in display order: starred pictures first, then the seven newest
    /// calendar days, then older pictures by month. Each group is newest first, and a starred
    /// picture never appears twice. With `group_by_date` off, all non-starred pictures share one
    /// "Newest" group (still after the starred ones).
    pub fn groups(&self) -> Vec<Group<'_>> {
        let mut out = Vec::new();

        let mut favorites = self.favorite_entries();
        favorites.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
        if !favorites.is_empty() {
            out.push(Group { label: "Favourites".into(), entries: favorites });
        }

        let recent = self.recent_entries();
        if !self.group_by_date {
            if !recent.is_empty() {
                out.push(Group { label: "Newest".into(), entries: recent });
            }
            return out;
        }

        let today = days_of(SystemTime::now());
        let mut days: Vec<Vec<&Entry>> = vec![Vec::new(); 7];
        // Filled from `recent`, which is newest first, so both lists of groups come out newest first.
        let mut months: Vec<((i64, u32), Vec<&Entry>)> = Vec::new();
        for e in recent {
            let day = days_of(e.modified);
            let age = today - day;
            if (0..7).contains(&age) {
                days[age as usize].push(e);
            } else {
                let (y, m, _) = civil(day);
                match months.iter_mut().find(|((my, mm), _)| *my == y && *mm == m) {
                    Some((_, entries)) => entries.push(e),
                    None => months.push(((y, m), vec![e])),
                }
            }
        }

        for (age, entries) in days.into_iter().enumerate() {
            if entries.is_empty() {
                continue;
            }
            let label = match age {
                0 => "Today".to_string(),
                1 => "Yesterday".to_string(),
                _ => {
                    let day = today - age as i64;
                    let (_, m, d) = civil(day);
                    // 1970-01-01 was a Thursday: index 4 in a Sunday-first week.
                    format!("{} {d} {}", WEEKDAYS[(day + 4).rem_euclid(7) as usize], MONTHS[(m - 1) as usize])
                }
            };
            out.push(Group { label, entries });
        }
        for ((y, m), entries) in months {
            out.push(Group { label: format!("{} {y}", MONTHS_FULL[(m - 1) as usize]), entries });
        }
        out
    }

    pub fn set_dir(&mut self, dir: PathBuf) {
        self.dir = Some(dir);
        self.view_folder = None;
        self.entries.clear();
        self.thumbs.clear();
        // Thumbnail work queued for the old folder is stale from here on: its results
        // carry the old generation and drain_thumbs drops them.
        self.thumb_gen = self.thumb_gen.wrapping_add(1);
        self.thumb_pending.clear();
        self.queue.clear();
        self.watch.reset();
        self.last_scan = None;
        self.scan_count = 0;
        // A new folder is walked at the next tick, interval or not (the `last_scan = None`
        // above already says so; the flag says it again out loud).
        self.force_scan = true;
        self.selected = None;
    }

    /// Queue one missing thumbnail for background decoding. Returns at once: the decode
    /// runs on a thumb worker, never on the caller's thread. True when the path is
    /// already queued, already decoded, or now queued; false only when the workers
    /// could not be spawned (the picture simply stays without a thumbnail and the next
    /// call retries). Queuing the same path twice sends one job.
    pub fn queue_thumbnail(&mut self, path: PathBuf) -> bool {
        if self.thumbs.contains_key(&path) || self.thumb_pending.contains(&path) {
            return true;
        }
        for _ in 0..2 {
            if !self.ensure_thumb_workers() {
                return false;
            }
            let generation = self.thumb_gen;
            let sent = self.thumb_jobs.as_ref().expect("workers ensured above").send((generation, path.clone()));
            if sent.is_ok() {
                self.thumb_pending.insert(path);
                return true;
            }
            // Every worker is gone (its result channel was dropped with a stale rx, say):
            // dropping the senders closes the job channel so any straggler exits, then
            // spawn a fresh pair and try once more.
            self.thumb_jobs = None;
            self.thumb_rx = None;
        }
        false
    }

    /// Whether a background decode is queued or running right now.
    pub fn has_pending_thumbs(&self) -> bool {
        !self.thumb_pending.is_empty()
    }

    /// Collect every finished thumbnail decode without blocking, oldest folder first
    /// in arrival order. Results from a previous folder generation, and results for
    /// pictures no longer shown, are dropped; dropped paths leave the pending set
    /// either way once their generation is current. A disconnected worker channel
    /// (workers exited) resets the endpoints so the next queue respawns them.
    pub fn drain_thumbs(&mut self) -> Vec<(PathBuf, Option<(u32, u32, Vec<u8>)>)> {
        let shown: HashSet<PathBuf> = self.shown().map(|e| e.path.clone()).collect();
        let generation = self.thumb_gen;
        let mut raw: Vec<ThumbResult> = Vec::new();
        let mut disconnected = false;
        {
            let Some(rx) = self.thumb_rx.as_ref() else { return Vec::new() };
            loop {
                match rx.try_recv() {
                    Ok(result) => raw.push(result),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if disconnected {
            self.thumb_jobs = None;
            self.thumb_rx = None;
        }
        raw.into_iter()
            .filter_map(|(job_gen, path, thumb)| {
                if job_gen == generation {
                    self.thumb_pending.remove(&path);
                    if shown.contains(&path) {
                        return Some((path, thumb));
                    }
                }
                None
            })
            .collect()
    }

    /// Drop every retained thumbnail and forget all queued or running decode work, so a
    /// gallery that is no longer on screen holds no picture memory at all (#399). The
    /// maps are replaced rather than cleared, so their bucket allocations go too, not
    /// just the entries: `thumbs` held up to `MAX_LIMIT` handles, each keeping its
    /// decoded pixels and mip chain alive (Rune's ImageCache keeps only weak refs to
    /// them, so dropping the last handle releases the pixels). Bumping the generation
    /// makes any result still in flight stale, and dropping both channels closes the
    /// workers' job and result paths: a worker finishes at most the picture it is
    /// decoding now, then its result send fails and it exits without touching the
    /// queued jobs behind it. The next `queue_thumbnail` spawns a fresh worker pair.
    pub fn release_thumbs(&mut self) {
        if self.thumbs.is_empty()
            && self.thumb_pending.is_empty()
            && self.thumb_jobs.is_none()
            && self.thumb_rx.is_none()
        {
            return;
        }
        self.thumbs = HashMap::new();
        self.thumb_pending = HashSet::new();
        self.thumb_gen = self.thumb_gen.wrapping_add(1);
        self.thumb_jobs = None;
        self.thumb_rx = None;
    }

    /// Spawn the thumb workers if they are not running. Each worker pulls one job at a
    /// time (the shared receiver lock is held only while waiting for that job, never
    /// across a decode), decodes it with thumbnail_rgba off the caller's thread, and
    /// sends the small result back. Workers are detached: they exit when the job
    /// channel closes (Gallery dropped its sender) or when sending a result fails,
    /// so dropping a Gallery with work queued finishes its current picture at most
    /// and never hangs.
    fn ensure_thumb_workers(&mut self) -> bool {
        if self.thumb_jobs.is_some() {
            return true;
        }
        let (job_tx, job_rx) = mpsc::channel::<ThumbJob>();
        let (res_tx, res_rx) = mpsc::channel::<ThumbResult>();
        let jobs = Arc::new(Mutex::new(job_rx));
        let mut spawned = 0;
        for _ in 0..THUMB_WORKERS {
            let jobs = Arc::clone(&jobs);
            let res_tx = res_tx.clone();
            let worker = std::thread::Builder::new().name("gallery-thumbs".to_string()).spawn(move || loop {
                let job = {
                    let rx = jobs.lock().unwrap_or_else(|e| e.into_inner());
                    rx.recv()
                };
                let Ok((generation, path)) = job else { return };
                let thumb = thumbnail_rgba(&path);
                if res_tx.send((generation, path, thumb)).is_err() {
                    return;
                }
            });
            if worker.is_ok() {
                spawned += 1;
            }
        }
        // The template sender must go so the result channel closes when workers exit.
        drop(res_tx);
        if spawned == 0 {
            return false;
        }
        self.thumb_jobs = Some(job_tx);
        self.thumb_rx = Some(res_rx);
        true
    }
    /// Ask for the next `rescan` to walk the folder now, even inside `SCAN_EVERY`. Used when
    /// the gallery comes back on screen after a stretch where it was not looked at: what
    /// arrived meanwhile should show at once, not up to one interval late.
    pub fn request_rescan(&mut self) {
        self.force_scan = true;
    }

    /// Look at the folder if it is time (or a rescan was requested). Returns true when the list
    /// of pictures changed, plus the pictures that just arrived.
    pub fn rescan(&mut self, now: Instant) -> (bool, Vec<PathBuf>) {
        let Some(dir) = &self.dir else { return (false, Vec::new()) };
        if !self.force_scan && self.last_scan.is_some_and(|t| now.duration_since(t) < SCAN_EVERY) {
            return (false, Vec::new());
        }
        self.force_scan = false;
        self.last_scan = Some(now);
        self.scan_count += 1;
        let entries = scan(dir);
        let arrived = self.watch.arrivals(&entries);
        let changed = entries != self.entries;
        if changed {
            self.entries = entries;
            let keep: HashSet<PathBuf> = self.shown().map(|e| e.path.clone()).collect();
            self.thumbs.retain(|p, _| keep.contains(p));
            // Queued decodes for pictures no longer shown would be dropped at drain
            // time anyway; forget them now so pending means work that can still land.
            self.thumb_pending.retain(|p| keep.contains(p));
        }
        (changed, arrived)
    }

    pub fn folder_name(&self) -> Option<String> {
        let dir = self.dir.as_ref()?;
        Some(dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dir.display().to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tronic-gallery-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_pictures_are_listed_newest_first() {
        let dir = temp_dir("scan");
        fs::write(dir.join("a.PNG"), b"x").unwrap();
        fs::write(dir.join("notes.txt"), b"x").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        fs::write(dir.join("b.jpg"), b"xx").unwrap();
        fs::create_dir_all(dir.join("sub.png")).unwrap();
        let names: Vec<String> = scan(&dir).into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["b.jpg", "a.PNG"], "a folder named like a picture is not one");
        assert!(scan(&dir.join("missing")).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_sees_pictures_in_sub_folders() {
        let dir = temp_dir("nested-scan");
        let holidays = dir.join("holidays");
        let deep = holidays.join("2026");
        fs::create_dir_all(&deep).unwrap();
        fs::write(dir.join("root.png"), b"x").unwrap();
        fs::write(holidays.join("cat.png"), b"xx").unwrap();
        fs::write(deep.join("dog.jpg"), b"xxx").unwrap();
        fs::write(holidays.join("notes.txt"), b"x").unwrap();
        let found = scan(&dir);
        let mut paths: Vec<PathBuf> = found.iter().map(|e| e.path.clone()).collect();
        paths.sort();
        let mut expected = vec![dir.join("root.png"), holidays.join("cat.png"), deep.join("dog.jpg")];
        expected.sort();
        assert_eq!(paths, expected, "every picture under the root, at any depth");
        assert_eq!(found.len(), 3, "text files stay out, nested pictures are in");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pictures_already_in_sub_folders_never_count_as_arrivals_but_new_nested_ones_do() {
        let dir = temp_dir("nested-watch");
        let sub = dir.join("holidays");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("old.png"), b"1").unwrap();
        let mut g = Gallery::default();
        let t0 = Instant::now();
        g.set_dir(dir.clone());
        let (changed, arrived) = g.rescan(t0);
        assert!(changed && arrived.is_empty(), "the first look only notes nested pictures already there");
        assert_eq!(g.entries.len(), 1);
        assert_eq!(g.entries[0].path, sub.join("old.png"));
        fs::write(sub.join("new.png"), b"22").unwrap();
        let (_, arrived) = g.rescan(t0 + SCAN_EVERY);
        assert!(arrived.is_empty(), "first sight of a new nested file");
        let (_, arrived) = g.rescan(t0 + SCAN_EVERY * 2);
        assert_eq!(arrived, [sub.join("new.png")], "a settled nested arrival counts");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn browsing_a_sub_folder_filters_groups_and_back_returns_to_the_parent() {
        let root = PathBuf::from("pics");
        let at = |rel: &str| Entry {
            path: root.join(rel),
            name: Path::new(rel).file_name().unwrap().to_string_lossy().into_owned(),
            size: 1,
            modified: SystemTime::now(),
        };
        let mut g = Gallery::default();
        g.dir = Some(root.clone());
        g.entries = vec![
            at("root.png"),
            at("holidays/bird.png"),
            at("holidays/cat.png"),
            at("holidays/2026/dog.png"),
            at("holidays/2026/cat.png"),
            at("other/cat.png"),
        ];
        g.favorites = vec![root.join("other/cat.png"), root.join("holidays/cat.png")];

        assert_eq!(g.subfolders(), [PathBuf::from("holidays"), PathBuf::from("other")]);
        assert_eq!(g.entry_label(&g.entries[0]), "root.png");
        assert_eq!(g.entry_label(&g.entries[2]), "holidays/cat.png", "a nested label keeps its folder");
        assert_eq!(g.entry_label(&g.entries[5]), "other/cat.png", "the same file name elsewhere is told apart");
        assert_eq!(g.shown().count(), 6, "the whole-root view shows every picture");

        g.enter_folder(PathBuf::from("holidays"));
        assert_eq!(g.subfolders(), [PathBuf::from("holidays").join("2026")], "only the deeper folder is offered next");
        assert_eq!(g.favorite_entries().iter().map(|e| e.path.as_path()).collect::<Vec<_>>(), [root.join("holidays/cat.png").as_path()], "favourites follow the folder being browsed");
        assert_eq!(g.recent_entries().iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["bird.png"], "only direct pictures of the folder are recent there");
        assert_eq!(g.shown().count(), 2);

        g.enter_folder(PathBuf::from("holidays").join("2026"));
        assert!(g.subfolders().is_empty());
        assert_eq!(g.recent_entries().iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["dog.png", "cat.png"]);

        g.leave_folder();
        assert_eq!(g.view_folder.as_deref(), Some(Path::new("holidays")), "back from a deep folder lands in its parent");
        g.leave_folder();
        assert!(g.view_folder.is_none(), "back again returns to the whole root");
        assert_eq!(g.shown().count(), 6);
    }

    fn entry(name: &str, size: u64) -> Entry {
        Entry { path: PathBuf::from(name), name: name.into(), size, modified: SystemTime::UNIX_EPOCH }
    }

    #[test]
    fn pictures_already_there_never_print_and_new_ones_wait_until_they_stop_growing() {
        let mut w = Watch::default();
        assert!(w.arrivals(&[entry("old.png", 10)]).is_empty(), "the first look only takes note");
        assert!(w.arrivals(&[entry("old.png", 10)]).is_empty());
        assert!(w.arrivals(&[entry("new.png", 100), entry("old.png", 10)]).is_empty(), "just appeared");
        assert!(w.arrivals(&[entry("new.png", 400), entry("old.png", 10)]).is_empty(), "still being copied");
        assert_eq!(w.arrivals(&[entry("new.png", 400), entry("old.png", 10)]), [PathBuf::from("new.png")], "settled");
        assert!(w.arrivals(&[entry("new.png", 400), entry("old.png", 10)]).is_empty(), "and only once");
    }

    #[test]
    fn an_empty_file_and_a_vanished_one_never_count() {
        let mut w = Watch::default();
        w.arrivals(&[]);
        assert!(w.arrivals(&[entry("zero.png", 0)]).is_empty());
        assert!(w.arrivals(&[entry("zero.png", 0)]).is_empty(), "empty is not done");
        assert!(w.arrivals(&[]).is_empty());
        assert!(w.arrivals(&[entry("zero.png", 5)]).is_empty(), "it starts over after it vanished");
    }

    #[test]
    fn the_gallery_looks_at_its_folder_every_two_seconds_and_reports_arrivals() {
        let dir = temp_dir("rescan");
        let mut g = Gallery::default();
        let t0 = Instant::now();
        assert_eq!(g.rescan(t0), (false, vec![]), "no folder, nothing to do");
        fs::write(dir.join("one.png"), b"1").unwrap();
        g.set_dir(dir.clone());
        let (changed, arrived) = g.rescan(t0);
        assert!(changed && arrived.is_empty());
        assert_eq!(g.entries.len(), 1);
        assert_eq!(g.rescan(t0 + Duration::from_millis(500)), (false, vec![]), "too soon");
        fs::write(dir.join("two.png"), b"22").unwrap();
        let (changed, arrived) = g.rescan(t0 + SCAN_EVERY);
        assert!(changed && arrived.is_empty(), "first sight of a new file");
        let (_, arrived) = g.rescan(t0 + SCAN_EVERY * 2);
        assert_eq!(arrived, [dir.join("two.png")]);
        assert_eq!(g.folder_name().as_deref(), dir.file_name().and_then(|n| n.to_str()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_requested_rescan_walks_the_folder_out_of_schedule_and_scans_are_counted() {
        let dir = temp_dir("forced-rescan");
        fs::write(dir.join("one.png"), b"1").unwrap();
        let mut g = Gallery::default();
        let t0 = Instant::now();
        g.set_dir(dir.clone());
        assert_eq!(g.scan_count, 0, "setting the folder has not walked it yet");
        let _ = g.rescan(t0);
        assert_eq!(g.scan_count, 1, "the new folder is walked at once");
        let _ = g.rescan(t0 + Duration::from_millis(500));
        assert_eq!(g.scan_count, 1, "inside the interval, no walk");
        fs::write(dir.join("two.png"), b"22").unwrap();
        g.request_rescan();
        let (changed, _) = g.rescan(t0 + Duration::from_millis(600));
        assert!(changed, "the requested rescan sees the new picture at once");
        assert_eq!(g.scan_count, 2, "and counts");
        let _ = g.rescan(t0 + Duration::from_millis(700));
        assert_eq!(g.scan_count, 2, "the request is spent: back to the interval");
        g.set_dir(dir.clone());
        assert_eq!(g.scan_count, 0, "a new folder starts the count over");
        let _ = fs::remove_dir_all(&dir);
    }

    fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
        // Inverse of `civil`, for building fixed dates in the tests with no date crate.
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
        let doy = (153 * mp + 2) / 5 + d as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    fn at_day(name: &str, day: i64) -> Entry {
        Entry {
            path: PathBuf::from(name),
            name: name.into(),
            size: 1,
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(day as u64 * 86_400),
        }
    }

    /// What `groups` should label a picture at `day`, computed independently of the grouping code.
    fn expected_label(day: i64, today: i64) -> String {
        let age = today - day;
        if (0..7).contains(&age) {
            match age {
                0 => "Today".into(),
                1 => "Yesterday".into(),
                _ => {
                    let (_, m, d) = civil(day);
                    format!("{} {d} {}", WEEKDAYS[(day + 4).rem_euclid(7) as usize], MONTHS[(m - 1) as usize])
                }
            }
        } else {
            let (y, m, _) = civil(day);
            format!("{} {y}", MONTHS_FULL[(m - 1) as usize])
        }
    }

    #[test]
    fn groups_are_favourites_then_seven_days_then_months() {
        let today = days_of(SystemTime::now());
        let (y, m, _) = civil(today);
        let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
        let (oy, om) = if pm == 1 { (py - 1, 12) } else { (py, pm - 1) };

        let mut g = Gallery::default();
        // Nine pictures: two today, yesterday, six days ago, eight days ago, last month,
        // the month before, and two starred (one old, to survive any window).
        g.entries = vec![
            at_day("eight.png", today - 8),
            at_day("older.png", days_from_civil(oy, om, 10)),
            at_day("six.png", today - 6),
            at_day("fav-old.png", days_from_civil(py, pm, 10)),
            at_day("lastmonth.png", days_from_civil(py, pm, 12)),
            at_day("yesterday.png", today - 1),
            at_day("b-today.png", today),
            at_day("a-today.png", today),
            at_day("fav-today.png", today),
        ];
        g.entries.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
        g.favorites = vec![PathBuf::from("fav-today.png"), PathBuf::from("fav-old.png")];

        let groups = g.groups();
        let labels: Vec<&str> = groups.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels[0], "Favourites");
        assert_eq!(labels[1], "Today");
        assert_eq!(labels[2], "Yesterday");
        assert_eq!(groups[0].entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["fav-today.png", "fav-old.png"]);
        assert_eq!(groups[1].entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["a-today.png", "b-today.png"]);
        assert_eq!(groups[2].entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["yesterday.png"]);

        let six_label = expected_label(today - 6, today);
        assert!(labels.contains(&six_label.as_str()), "a six-day-old picture gets its own day group");
        // "Tue 18 Nov" style, not just a date number.
        assert_eq!(six_label.split_whitespace().count(), 3);
        // Day groups come before month groups, and months are newest first.
        let first_month = labels.iter().position(|l| l.ends_with(&format!(" {y}")) && l.chars().next().unwrap().is_uppercase()).unwrap_or(labels.len());
        let six_at = labels.iter().position(|l| *l == six_label).unwrap();
        assert!(six_at < first_month, "day groups precede month groups");

        // Every shown picture is in exactly one group, with the right label; favourites are not
        // repeated in a date group.
        let mut seen = HashSet::new();
        let mut count = 0;
        for group in &groups {
            for e in &group.entries {
                assert!(seen.insert(&e.name), "{} appears in two groups", e.name);
                count += 1;
                if group.label != "Favourites" {
                    assert_eq!(group.label, expected_label(days_of(e.modified), today), "{} has the wrong heading", e.name);
                }
            }
        }
        assert_eq!(count, g.shown().count());
        assert_eq!(count, 9);
    }

    #[test]
    fn the_thumbnail_ceiling_is_120_and_mirrors_the_saved_setting_ceiling() {
        // #403 lowered both ceilings from the old 240 to 120 (audit #352: decode work, IO and
        // transient memory grow with every thumbnail in the window). The literal pins the value
        // so an accidental bump is a deliberate test change; the equality keeps the gallery and
        // the persisted setting from drifting apart (also checked in `app::tests`).
        assert_eq!(MAX_LIMIT, 120, "the gallery ceiling was lowered to 120");
        assert_eq!(crate::settings::MAX_GALLERY_LIMIT, 120, "the settings ceiling was lowered to 120");
        assert_eq!(MAX_LIMIT, crate::settings::MAX_GALLERY_LIMIT, "the two ceilings agree");
        assert_eq!(DEFAULT_LIMIT, crate::settings::DEFAULT_GALLERY_LIMIT, "the two defaults agree");
        assert!(DEFAULT_LIMIT < MAX_LIMIT, "the unchanged default stays below the lowered ceiling");
    }

    #[test]
    fn the_limit_controls_how_many_thumbnails_are_made() {
        let mut g = Gallery::default();
        let base = days_of(SystemTime::now());
        // More pictures than the ceiling, so the ceiling itself (not the folder size) cuts.
        g.entries = (0..MAX_LIMIT + 10).map(|i| at_day(&format!("p{i:03}.png"), base - i as i64)).collect();

        assert_eq!(g.limit, DEFAULT_LIMIT);
        assert!(DEFAULT_LIMIT > 48, "the old hard cap of 48 is raised");
        assert_eq!(g.recent_entries().len(), DEFAULT_LIMIT, "96 by default");
        assert_eq!(g.recent_entries()[0].name, "p000.png");
        assert_eq!(g.recent_entries()[95].name, "p095.png");
        assert_eq!(g.shown().count(), DEFAULT_LIMIT);

        g.limit = MAX_LIMIT;
        assert_eq!(g.recent_entries().len(), MAX_LIMIT, "the ceiling cuts the newest-first window");
        assert_eq!(g.recent_entries()[MAX_LIMIT - 1].name, "p119.png");
        g.limit = 10;
        assert_eq!(g.shown().count(), 10);
        assert_eq!(g.recent_entries()[9].name, "p009.png");
    }

    #[test]
    fn without_date_grouping_everything_is_in_one_newest_group() {
        let mut g = Gallery::default();
        let base = days_of(SystemTime::now());
        g.entries = vec![at_day("new.png", base), at_day("old.png", base - 40), at_day("fav.png", base - 100)];
        g.favorites = vec![PathBuf::from("fav.png")];
        g.group_by_date = false;

        let groups = g.groups();
        assert_eq!(groups.iter().map(|x| x.label.as_str()).collect::<Vec<_>>(), ["Favourites", "Newest"]);
        assert_eq!(groups[0].entries[0].name, "fav.png");
        assert_eq!(groups[1].entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["new.png", "old.png"]);
        assert_eq!(g.shown().count(), 3);
    }

    fn write_solid_png(path: &Path, w: u32, h: u32, px: [u8; 4]) {
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(w, h, image::Rgba(px)));
        img.save(path).unwrap();
    }

    #[test]
    fn a_large_picture_decodes_to_a_bounded_thumbnail() {
        // The regression this guards: gallery thumbnails used to retain full-resolution
        // decodes plus mip chains. The helper must hand back thumbnail-sized RGBA only.
        let dir = temp_dir("thumb-large");
        let path = dir.join("big.png");
        write_solid_png(&path, 1024, 768, [200, 30, 30, 255]);
        let (w, h, rgba) = thumbnail_rgba(&path).expect("a plain PNG decodes");
        assert!(w <= THUMB_MAX_PX && h <= THUMB_MAX_PX, "{w}x{h} past the thumbnail bound");
        assert_eq!((w, h), (256, 192), "aspect preserved, largest side at the bound");
        assert_eq!(rgba.len(), w as usize * h as usize * 4);
        let centre = ((h / 2 * w + w / 2) * 4) as usize;
        assert!(rgba[centre] > 190 && rgba[centre + 1] < 45, "the picture survives the resize");

        // A tall picture fits by its height instead, keeping the same aspect.
        let tall = dir.join("tall.png");
        write_solid_png(&tall, 400, 1200, [30, 200, 30, 255]);
        let (w, h, rgba) = thumbnail_rgba(&tall).expect("a tall PNG decodes");
        assert_eq!(h, THUMB_MAX_PX);
        assert!((80..=90).contains(&w), "width follows the aspect: {w}");
        assert_eq!(rgba.len(), w as usize * h as usize * 4);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_small_picture_is_not_upscaled_into_a_thumbnail() {
        let dir = temp_dir("thumb-small");
        let path = dir.join("small.png");
        write_solid_png(&path, 48, 32, [30, 30, 200, 255]);
        let (w, h, rgba) = thumbnail_rgba(&path).expect("a small PNG decodes");
        assert_eq!((w, h), (48, 32));
        assert_eq!(rgba.len(), 48 * 32 * 4);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_undecodable_picture_has_no_thumbnail_to_fall_back_from() {
        // None is the signal for the caller to keep its old Rune file path, so SVG
        // content and failed decodes behave exactly as they did before.
        let dir = temp_dir("thumb-bad");
        let corrupt = dir.join("corrupt.png");
        fs::write(&corrupt, b"not a picture").unwrap();
        assert!(thumbnail_rgba(&corrupt).is_none());
        let svg = dir.join("drawing.png");
        fs::write(&svg, b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>").unwrap();
        assert!(thumbnail_rgba(&svg).is_none(), "SVG stays on the Rune rasterizer path");
        assert!(thumbnail_rgba(&dir.join("missing.jpg")).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_queued_thumbnail_decodes_in_the_background_and_drains_small() {
        // Queueing must not decode on this thread: pending is marked synchronously,
        // nothing is inserted, and the small RGBA only appears when drained.
        let dir = temp_dir("thumb-bg");
        write_solid_png(&dir.join("big.png"), 1024, 768, [200, 30, 30, 255]);
        let mut g = Gallery::default();
        g.entries = scan(&dir);
        let path = g.entries[0].path.clone();
        assert!(g.queue_thumbnail(path.clone()));
        assert!(g.has_pending_thumbs(), "queued work is pending before any drain");
        assert!(g.thumbs.is_empty(), "queueing inserts nothing on the calling thread");
        assert!(g.queue_thumbnail(path.clone()), "re-queueing a pending path is a no-op");

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut got = Vec::new();
        while got.is_empty() && Instant::now() < deadline {
            got.extend(g.drain_thumbs());
            if got.is_empty() {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert_eq!(got.len(), 1, "one queued path, one result");
        assert_eq!(got[0].0, path);
        let (w, h, rgba) = got[0].1.clone().expect("a plain PNG decodes");
        assert_eq!((w, h), (256, 192));
        assert_eq!(rgba.len(), w as usize * h as usize * 4);
        assert!(!g.has_pending_thumbs(), "draining settles the pending set");
        drop(g);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn results_from_a_previous_folder_are_discarded_after_set_dir() {
        let dir_a = temp_dir("thumb-bg-old");
        let dir_b = temp_dir("thumb-bg-new");
        write_solid_png(&dir_a.join("old.png"), 1024, 768, [200, 30, 30, 255]);
        let mut g = Gallery::default();
        g.entries = scan(&dir_a);
        let path_a = g.entries[0].path.clone();
        assert!(g.queue_thumbnail(path_a.clone()));

        g.set_dir(dir_b.clone());
        assert_eq!(g.thumb_gen, 1, "the folder change bumps the generation");
        assert!(!g.has_pending_thumbs(), "old pending work is forgotten at once");

        // The same workers keep serving the new folder, and the stale result (whenever
        // it lands) never comes out of a drain.
        write_solid_png(&dir_b.join("new.png"), 800, 600, [30, 200, 30, 255]);
        g.entries = scan(&dir_b);
        let path_b = g.entries[0].path.clone();
        assert!(g.queue_thumbnail(path_b.clone()));
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut got = Vec::new();
        while !got.iter().any(|(p, _)| p == &path_b) && Instant::now() < deadline {
            for result in g.drain_thumbs() {
                assert_ne!(result.0, path_a, "a stale pre-set_dir result leaked through");
                got.push(result);
            }
            if !got.iter().any(|(p, _)| p == &path_b) {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert_eq!(got.len(), 1, "only the current folder's thumbnail lands");
        assert_eq!(got[0].0, path_b);
        let (w, h, rgba) = got[0].1.clone().expect("a plain PNG decodes");
        assert_eq!((w, h), (256, 192));
        assert_eq!(rgba.len(), w as usize * h as usize * 4);
        drop(g);
        let _ = fs::remove_dir_all(&dir_a);
        let _ = fs::remove_dir_all(&dir_b);
    }

    #[test]
    fn dropping_the_gallery_with_queued_thumbnails_does_not_hang() {
        // Workers are detached and exit on the closed job channel, so dropping a
        // Gallery mid-batch is prompt - at most a current decode finishes, off-thread.
        let dir = temp_dir("thumb-bg-drop");
        for name in ["a.png", "b.png", "c.png", "d.png"] {
            write_solid_png(&dir.join(name), 1024, 768, [90, 90, 200, 255]);
        }
        let mut g = Gallery::default();
        g.entries = scan(&dir);
        assert_eq!(g.entries.len(), 4);
        for entry in g.entries.clone() {
            assert!(g.queue_thumbnail(entry.path));
        }
        assert!(g.has_pending_thumbs());
        let started = Instant::now();
        drop(g);
        assert!(started.elapsed() < Duration::from_secs(5), "drop waited on thumbnail workers");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn releasing_thumbnails_forgets_pending_work_and_a_requeue_decodes_again() {
        // #399: releasing drops retained thumbs and pending work at once, in-flight
        // results can no longer land (their channel and generation are gone), and
        // queueing the same path afterwards starts a fresh background decode.
        let dir = temp_dir("thumb-release");
        write_solid_png(&dir.join("pic.png"), 64, 48, [30, 200, 30, 255]);
        let mut g = Gallery::default();
        g.entries = scan(&dir);
        let path = g.entries[0].path.clone();
        assert!(g.queue_thumbnail(path.clone()));
        assert!(g.has_pending_thumbs());
        let gen_before = g.thumb_gen;

        g.release_thumbs();
        assert!(g.thumbs.is_empty(), "nothing retained after a release");
        assert!(!g.has_pending_thumbs(), "pending work is forgotten at once");
        assert_ne!(g.thumb_gen, gen_before, "in-flight results are stale by generation");
        assert!(g.drain_thumbs().is_empty(), "no result can drain after a release");

        assert!(g.queue_thumbnail(path.clone()), "the same path queues again after a release");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut got = Vec::new();
        while got.is_empty() && Instant::now() < deadline {
            got.extend(g.drain_thumbs());
            if got.is_empty() {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert_eq!(got.len(), 1, "the re-queued thumbnail lands");
        assert_eq!(got[0].0, path);
        let (w, h, _) = got[0].1.clone().expect("a plain PNG decodes");
        assert_eq!((w, h), (64, 48));
        assert!(!g.has_pending_thumbs());
        drop(g);
        let _ = fs::remove_dir_all(&dir);
    }
}
