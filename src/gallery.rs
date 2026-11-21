//! The picture gallery: a folder you choose, its pictures as thumbnails, and an optional watcher
//! that prints new pictures dropped into the folder by itself.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use rune::Image;

pub const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "bmp", "gif", "webp"];
/// Pictures read from a folder, newest first. A folder with more is cut here.
const MAX_ENTRIES: usize = 500;
/// Default number of thumbnails. Decoding 500 big JPEGs into GPU textures is expensive; 96 fills
/// a screen and a little scrolling without making the window open slowly.
pub const DEFAULT_LIMIT: usize = 96;
/// Ceiling for the saved setting: the folder still keeps 500 names, but never decodes more than
/// this many pictures at once.
pub const MAX_LIMIT: usize = 240;
/// How often the folder is looked at.
pub const SCAN_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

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

pub fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// The pictures in `dir`, newest first. An unreadable folder is just empty.
pub fn scan(dir: &Path) -> Vec<Entry> {
    let mut out: Vec<Entry> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if !is_image(&path) {
                return None;
            }
            let meta = e.metadata().ok().filter(|m| m.is_file())?;
            Some(Entry { name: path.file_name()?.to_string_lossy().into_owned(), path, size: meta.len(), modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH) })
        })
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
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
    /// Print new pictures as they arrive.
    pub auto: bool,
    pub watch: Watch,
    pub last_scan: Option<Instant>,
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
}

impl Default for Gallery {
    fn default() -> Self {
        Gallery {
            dir: None,
            entries: Vec::new(),
            thumbs: HashMap::new(),
            auto: false,
            watch: Watch::default(),
            last_scan: None,
            queue: VecDeque::new(),
            auto_printed: 0,
            selected: None,
            favorites: Vec::new(),
            limit: DEFAULT_LIMIT,
            group_by_date: true,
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

    /// The starred pictures that are in the folder now, in the order they were starred.
    pub fn favorite_entries(&self) -> Vec<&Entry> {
        self.favorites.iter().filter_map(|f| self.entries.iter().find(|e| &e.path == f)).collect()
    }

    /// The newest pictures, up to `limit`, minus the starred ones, which have their own group.
    pub fn recent_entries(&self) -> Vec<&Entry> {
        self.entries.iter().filter(|e| !self.is_favorite(&e.path)).take(self.limit).collect()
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
        self.entries.clear();
        self.thumbs.clear();
        self.queue.clear();
        self.watch.reset();
        self.last_scan = None;
        self.selected = None;
    }

    /// Look at the folder if it is time. Returns true when the list of pictures changed, plus
    /// the pictures that just arrived.
    pub fn rescan(&mut self, now: Instant) -> (bool, Vec<PathBuf>) {
        let Some(dir) = &self.dir else { return (false, Vec::new()) };
        if self.last_scan.is_some_and(|t| now.duration_since(t) < SCAN_EVERY) {
            return (false, Vec::new());
        }
        self.last_scan = Some(now);
        let entries = scan(dir);
        let arrived = self.watch.arrivals(&entries);
        let changed = entries != self.entries;
        if changed {
            self.entries = entries;
            let keep: HashSet<PathBuf> = self.shown().map(|e| e.path.clone()).collect();
            self.thumbs.retain(|p, _| keep.contains(p));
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
    fn the_limit_controls_how_many_thumbnails_are_made() {
        let mut g = Gallery::default();
        let base = days_of(SystemTime::now());
        g.entries = (0..120).map(|i| at_day(&format!("p{i:03}.png"), base - i)).collect();

        assert_eq!(g.limit, DEFAULT_LIMIT);
        assert!(DEFAULT_LIMIT > 48, "the old hard cap of 48 is raised");
        assert_eq!(g.recent_entries().len(), DEFAULT_LIMIT, "96 by default");
        assert_eq!(g.recent_entries()[0].name, "p000.png");
        assert_eq!(g.recent_entries()[95].name, "p095.png");
        assert_eq!(g.shown().count(), DEFAULT_LIMIT);

        g.limit = MAX_LIMIT;
        assert_eq!(g.recent_entries().len(), 120, "all the pictures when the ceiling allows it");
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
}
