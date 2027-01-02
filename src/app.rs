//! Application state and what happens to it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use rune::{Image, ImageCache, KeyEvent, PhysicalKeyCode, TextEdit, Tx};
use tokio::sync::mpsc::UnboundedSender;

use crate::ble::{Cmd, DeviceInfo, Event, PrinterInfo};
use crate::egg::Konami;
use crate::gallery::{self, Gallery};
use crate::ipc::IpcMsg;
use crate::jobs::{clamp_copies, MAX_CM};
use crate::protocol::{self, Bitmap, Density};
use crate::render::{self, Align, CodeOpts, Family, FontChoice, FrameId, PictureOpts, Source, TextOpts, Theme};
use crate::settings;
use crate::term::{self, Term};
use crate::update::Update;
use crate::voice;

/// How far (in points) a press on a gallery thumbnail must travel to count as a drag, not a click.
pub const DRAG_MIN: f32 = 6.0;

/// A gallery picture being dragged toward the printer.
pub struct ThumbDrag {
    pub path: PathBuf,
    /// Set when the thing dragged is a writing theme from the Text tab, not a picture.
    pub theme: Option<Theme>,
    /// How far the pointer has moved since the press.
    pub travel: f32,
}

/// The preview image can't be taller than this many dots (Rune's limit is 8192 pixels).
const MAX_PREVIEW_ROWS: usize = 8000;
/// Tallest raster handed to Rune for the preview, in pixels. Rune keeps the whole mip chain
/// (about a third more again) alive for as long as the preview handle lives, so the old
/// 464 x 8012 raster retained roughly 19.8 MB for one extremely tall ticket even though the
/// stage scales such a ticket down to fit its window. Above this height the raster is
/// block-averaged down first (see `preview_raster_capped`): the stage element sets only the
/// width and takes its height from the image's aspect ratio, so the displayed geometry - and
/// the layout height every overlay reads from the composed bitmap - does not change, only the
/// retained bytes do (about 5.0 MB worst case instead of 19.8 MB). Normal tickets are far
/// below this height and keep a dot-for-dot raster.
const MAX_PREVIEW_RASTER_ROWS: u32 = 4096;

/// Shrink an RGBA raster by the smallest whole-pixel block factor that brings its height
/// within [`MAX_PREVIEW_RASTER_ROWS`], averaging each block (edge blocks average the pixels
/// they actually cover). A raster already within the cap is returned untouched, so normal
/// previews are byte-for-byte what they were.
fn preview_raster_capped(w: u32, h: u32, rgba: Vec<u8>) -> (u32, u32, Vec<u8>) {
    let factor = h.div_ceil(MAX_PREVIEW_RASTER_ROWS).max(1);
    if factor == 1 {
        return (w, h, rgba);
    }
    let (w, h, f) = (w as usize, h as usize, factor as usize);
    let (out_w, out_h) = (w.div_ceil(f), h.div_ceil(f));
    let mut out = Vec::with_capacity(out_w * out_h * 4);
    for by in 0..out_h {
        for bx in 0..out_w {
            let mut sums = [0u32; 4];
            let mut n = 0u32;
            for dy in 0..f {
                let y = by * f + dy;
                if y >= h {
                    break;
                }
                for dx in 0..f {
                    let x = bx * f + dx;
                    if x >= w {
                        break;
                    }
                    let i = (y * w + x) * 4;
                    for c in 0..4 {
                        sums[c] += u32::from(rgba[i + c]);
                    }
                    n += 1;
                }
            }
            for c in 0..4 {
                out.push((sums[c] / n) as u8);
            }
        }
    }
    (out_w as u32, out_h as u32, out)
}

/// A clipboard picture is untrusted: a tiny PNG can decode into a giant image. Shrink anything past
/// this side before keeping it — the paper is 384 dots wide, so this is already a generous cap.
const MAX_PASTE_DIM: u32 = 8192;

/// Footer line in `--review` mode. The window is safe to click, but nothing can reach a printer.
pub const REVIEW_STATUS: &str = "REVIEW MODE — printing disabled";

/// Size of a pictogram, in dots (40 dots is about 5 mm on the 203 dpi head).
const ICON_DOTS: u32 = 40;
/// Where a newly picked pictogram lands: just inside the paper's top-left corner, in dots.
const ICON_DEFAULT_X: i32 = 24;
const ICON_DEFAULT_Y: i32 = 24;

/// One pictogram pinned to a pocket ticket. `x` and `y` are paper dots from the ticket's top-left
/// and mark the icon's top-left corner. The user may drop one right over printed ink on purpose;
/// the app only keeps the box inside the paper (see [`App::move_icon`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconPlacement {
    pub name: String,
    pub x: i32,
    pub y: i32,
}

/// One pictogram being dragged on the preview. Rune's `Drag.dx/dy` is the pointer's *total*
/// travel since the press, not the per-frame step, so the placement's start is kept and every
/// move sets an absolute position from it instead of adding the travel again and again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconDrag {
    pub index: usize,
    pub x0: i32,
    pub y0: i32,
    pub dx0: f32,
    pub dy0: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Text,
    Image,
    Codes,
    Terminal,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Text, Mode::Image, Mode::Codes, Mode::Terminal];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Text => "Text",
            Mode::Image => "Image",
            Mode::Codes => "Codes",
            Mode::Terminal => "Terminal",
        }
    }
}

/// The three spaces of the drawer. One selector at its top shows one at a time: the printer list,
/// the mode's galleries, or the print settings. Nothing from one space is drawn in another, so a
/// theme can never be found under a printer's name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DrawerSpace {
    Printer,
    #[default]
    Themes,
    Print,
}

/// Which section of the right drawer is open, if any. One at a time: opening another closes it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RightSection {
    Theme,
    Print,
    App,
}

/// Which Atelier popover is open, if any. One at a time: opening another replaces it.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popover {
    Printers,
    App,
    Fonts,
    Frames,
    Pictograms,
    Presets,
    PrintOpts,
    ImageMore,
}

// `Family` (src/render/theme.rs) does not derive `Ord`, but the Atelier gallery keeps its folded
// families in a `BTreeSet<Family>`. The type is local to this crate, so the order lives here
// rather than widening the theme model's derives in this lot. Declaration order is the order.
impl PartialOrd for Family {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Family {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (*self as u8).cmp(&(*other as u8))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Offline,
    Connecting,
    Online(String),
}

/// Where a print is in its life: one value instead of `busy` + `progress` + `done_at`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Printing {
    Idle,
    Sending,
    Running { progress: f32 },
    Done { at: f64 },
    Failed { at: f64 },
}

impl Printing {
    /// A job has been handed to the worker, or is on its way through the printer.
    pub fn is_busy(&self) -> bool {
        matches!(self, Printing::Sending | Printing::Running { .. })
    }

    /// How far the running job is, 0 to 1 (0 when no job runs).
    pub fn progress(&self) -> f32 {
        match self {
            Printing::Running { progress } => *progress,
            _ => 0.0,
        }
    }

    /// When the last job finished, for the effects that die down after it.
    pub fn done_at(&self) -> Option<f64> {
        match self {
            Printing::Done { at } => Some(*at),
            _ => None,
        }
    }
}

pub struct App {
    // Infrastructure.
    /// `--review`: the UI runs with no Bluetooth, IPC or update worker, and every `Cmd` is refused.
    pub review_mode: bool,
    pub cmd: Option<UnboundedSender<Cmd>>,
    pub events: Option<Receiver<Event>>,
    pub images: Option<ImageCache>,
    pub ipc: Option<Receiver<IpcMsg>>,
    /// Hears from the background update check, which sends at most one message.
    pub update_rx: Option<Receiver<Update>>,
    /// A newer release, once the check has found one, until the user dismisses it.
    pub update: Option<Update>,
    /// The app's mark, shown in the header.
    pub logo: Option<Image>,
    /// The printer's shell, an SVG drawn once at startup.
    pub printer_art: Option<Image>,
    /// The label printer's shell, an SVG drawn once at startup.
    pub printer_art_label: Option<Image>,
    /// The title last given to the window, so it is only set when it changes.
    pub title_shown: String,
    // Effects and fun.
    /// GPU effects on or off (the in-app switch).
    pub fx_on: bool,
    /// The colour palette being worn (kept in the settings).
    pub palette: crate::style::PaletteId,
    /// Rune's clock, in seconds, as of the last frame.
    pub clock: f64,
    /// Whether the window currently holds keyboard focus (see `main::on_focus`). A window that
    /// loses it pauses its ambient effects at once: nobody is looking at them.
    pub window_focused: bool,
    /// Rune's clock when the user last did anything the app can see (a `touch`, a key, the
    /// pointer moving, a print starting or ending): the foreground-idle pause is measured from
    /// here. Ambient ticks themselves never stamp it, or the pause could never arrive.
    pub last_activity_at: f64,
    /// Ambient effects are paused at rest (Perf 317d): the ghost stops bobbing and the aurora
    /// clock freezes. Refreshed by `refresh_ambient_pause` from focus, idleness, printing and
    /// dragging, and cleared the moment any of those says the user is back.
    pub fx_paused: bool,
    /// How many times the ambient pause has lifted (Perf 317d review): the compositor and the
    /// ghost's bob clock compare it between renders, because a wake render is already
    /// unpaused and may follow a pause that no frame ever observed — neither clock may add
    /// the slept span to its first step back.
    pub fx_wake_epoch: u64,
    /// When the Print button was last pressed (the shockwave starts there).
    pub press_at: Option<f64>,
    pub error_at: Option<f64>,
    /// Konami flames burn until this time.
    pub fire_until: Option<f64>,
    /// The ghost says boo until this time.
    pub boo_until: Option<f64>,
    pub konami: Konami,
    pub logo_taps: u8,
    /// Taps on the ghost's bubble: each one makes it say something else.
    pub ghost_taps: u64,
    /// The ghost's line changes every few minutes: the last turn it showed.
    pub ghost_turn: u64,
    /// When the ghost's line last changed by a tap: its new line types out from there.
    pub ghost_said_at: Option<f64>,
    /// When the tab last changed: the ghost explains the new tab for a moment afterwards.
    pub mode_at: f32,
    /// Where the ghost floats round a ticket: 0 right of it, 1 left, 2 above, 3 beside the case.
    /// The stage with a ticket only; the empty state keeps its place over the slit.
    pub ghost_spot: u8,
    /// When the ghost last drifted to another spot, so it does not drift on every frame.
    pub ghost_moved_at: f64,
    /// The ghost bob's own clock (Perf 317d review): the app clock accumulated only while
    /// effects are on and unpaused, stamped by `tick_ghost`. The bob reads this, never the
    /// raw clock, so a pause freezes the bob in place and waking resumes its phase instead
    /// of teleporting to wherever the raw clock has got to.
    pub ghost_clock_t: f64,
    /// The app clock at the last ghost-clock stamp.
    pub ghost_clock_seen: Option<f64>,
    /// The last stamp was frozen (effects off or paused): the next live stamp steps zero.
    pub ghost_clock_frozen: bool,
    /// The wake epoch as of the last ghost-clock stamp, so a wake with no stamp in between
    /// (the idle timeout pauses before any stamp sees it) also steps zero.
    pub ghost_clock_epoch: u64,
    /// Where the ghost's column stood when the hand grabbed it, in stage points from the stage's
    /// top-left. While the button is held, a move puts the column back there plus the pointer's
    /// travel since the press, so the ghost does not jump under the hand.
    pub ghost_drag: Option<(f32, f32)>,
    /// Where the user dragged the ghost, in stage points from its top-left. It wins over the
    /// drifting spots until the next drift clears it.
    pub ghost_at: Option<(f32, f32)>,
    /// The lean of the ghost's column after a sideways drag, in radians: it trails behind the
    /// hand, and `tick_ghost_swing` fades it back to upright once the hand lets go.
    pub ghost_swing: f32,
    /// The clock when the lean was last driven or faded, so the fade follows real time.
    pub ghost_swing_at: f32,
    /// The line under the wordmark changes every minute: the last turn it showed.
    pub tagline_turn: u64,
    /// The pointer in window points, so the ghost's eyes can look at it.
    pub pointer_at: Option<(f32, f32)>,
    /// The pointer position `poll` last stamped as activity, so a genuine move counts as input
    /// (and keeps the ambient pause away) without the pointer handler needing to know.
    pub pointer_seen: Option<(f32, f32)>,
    /// When the timer already asked for is due (see `main::schedule`): one timer at a time.
    pub wake_pending: Option<f64>,
    /// The bitmap the preview picture was last made from, so an unchanged ticket keeps its picture.
    pub shown: Option<Bitmap>,
    pub seed: u64,
    // Printer.
    pub link: Link,
    pub battery: Option<u8>,
    /// Model, firmware, battery and paper status as last reported by the printer.
    pub info: DeviceInfo,
    /// Signal strength of the connected printer, in dBm.
    pub rssi: Option<i16>,
    /// Printers seen during the last discovery, strongest first. Nothing draws it yet.
    pub discovered: Vec<PrinterInfo>,
    /// A scan for printers is running.
    pub scanning: bool,
    /// The printer the user picked, by the name discovery gave it. `None` means nothing is chosen
    /// yet: the app then never connects, and waits for a pick in the drawer's Printer space.
    pub preferred: Option<String>,
    /// The kind of the picked printer, so a print can be refused before it is built.
    pub preferred_kind: Option<protocol::Kind>,
    /// Connect by itself on startup and try again whenever the link drops. With no remembered
    /// target the worker picks the first printer of its scan; once one has come up its name is
    /// remembered and the retries go back to that same head.
    pub auto_connect: bool,
    /// The user pressed Disconnect: stay off until they press Connect.
    pub user_disconnected: bool,
    pub last_attempt: Option<Instant>,
    /// The last Connect came from the ticker, not from the user. "Not found" is normal when a
    /// printer is off: such an attempt stays Offline quietly, without the ghost's error bubble.
    pub auto_attempt: bool,
    pub status: String,
    pub error: Option<String>,
    /// The life of the current (or last) print.
    pub printing: Printing,
    // What to print.
    pub mode: Mode,
    /// The drawer on the left (theme or picture gallery, the mode's extras, density and copies).
    /// Closed by default: the window is the printer and its ticket.
    pub drawer_open: bool,
    /// The printers panel folded under the scene (footer), closed by default.
    pub printers_open: bool,
    /// Which section of the right drawer is open, if any (one at a time).
    pub right_open: Option<RightSection>,    /// Which of the drawer's three spaces it shows while open. The selector at the drawer's top
    /// changes it; the content below follows this and never the mode alone.
    pub drawer_space: DrawerSpace,
    pub density: usize,
    pub copies: usize,
    /// Blank paper below the ticket, in millimetres (0 to [`render::MAX_SPACE_MM`]): fed out after
    /// the print so it can be torn off without cutting into the next one. Shown at the bottom of
    /// the preview. Kept between runs in `settings.txt` (the window has no control for it yet).
    pub space_after: u8,
    pub text: TextEdit,
    pub text_opts: TextOpts,
    /// How the text is dressed, and the little form that theme asks for.
    pub theme: Theme,
    /// The ornament drawn on the finished ticket, after the theme. `None` means no frame: the
    /// reserved `_frame` field is then absent, so old presets and golden tickets keep their ink.
    pub frame: Option<FrameId>,
    /// The name of the last pictogram picked, from [`crate::render::svg::ICONS`]. The UI highlights
    /// its chip with this; the ink itself comes from [`App::placements`], which may hold several.
    pub icon: String,
    /// Every pictogram drawn on the pocket ticket, in the order they were picked. Each is ORed
    /// where it sits, so several can overlap. Labels and blank sheets receive none of them.
    pub placements: Vec<IconPlacement>,
    /// The pictogram currently being dragged, with the position and pointer travel it started
    /// from. `None` when no drag is active.
    pub icon_drag: Option<IconDrag>,
    /// What is written in the form's boxes, by field key. Keyed, not positional: a theme reloaded
    /// under the form cannot move a value into another field's box.
    pub theme_edits: BTreeMap<&'static str, TextEdit>,
    /// The body the user left on each theme, keyed by `theme.id()`: a theme keeps what was written
    /// on it, so a Receipt's item list can never ride into a Wanted poster.
    pub theme_bodies: BTreeMap<&'static str, String>,
    /// The part of the ticket being written on in the preview (a field's key, or `body`).
    /// `&'static str` like the keys of `Field`: a key that no theme has any more cannot be stored.
    pub editing: Option<&'static str>,
    /// The ticket's height in dots (with its teeth) when the box opened: the preview lays the
    /// ticket out at that height for as long as the box is open, so typing another line cannot
    /// move the printer, the sheet's window or the write box. `None` when nothing is being written.
    pub edit_room: Option<f32>,
    /// Where the parts of the ticket that can be written on are, in dots on the paper.
    pub regions: Vec<render::Region>,
    /// Presses of "Shuffle" on a silly form: each one picks other wording for its boxes and closing line.
    pub form_shuffle: u64,
    /// Whether a silly form prints its closing line.
    pub closing_line: bool,
    /// The port box of the MCP section.
    pub mcp_port: TextEdit,
    /// What `mcp_port` held at the last poll, so typing in it counts as activity even though
    /// the focused editor takes those keys before `main::on_key` (see `note_text_input_activity`).
    pub mcp_port_seen: String,
    /// QA/dev: print one label automatically once connected (armed by `--print-label`).
    pub print_label_once: bool,
    /// Small pictures of every theme, for the Text tab's gallery.
    pub theme_thumbs: std::collections::HashMap<Theme, Image>,
    /// Small pictures of the vendored pictograms, for the Text tab's settings card. Keyed by the
    /// name in [`crate::render::svg::ICONS`], the same key [`App::set_icon`] takes.
    pub icon_thumbs: BTreeMap<&'static str, Image>,
    /// Themes whose example would not draw: no picture, and no use trying again every frame.
    pub theme_bad: std::collections::HashSet<Theme>,
    /// What the last read of the themes folder gave (how many, and which files were refused).
    pub theme_report: render::custom::Report,
    /// Fingerprint of the themes folder when it was last read, and when it was last looked at.
    pub theme_sig: u64,
    pub theme_checked: Option<Instant>,
    /// Ids of the starred themes, kept between runs.
    pub fav_themes: Vec<String>,
    /// Named tickets, loaded at startup and written back whenever one is saved or removed.
    pub presets: Vec<settings::TicketPreset>,
    /// The name typed in the Presets box of the right column, passed to `save_preset` on Save.
    pub preset_name: TextEdit,
    /// What `preset_name` held at the last poll (see `mcp_port_seen`).
    pub preset_name_seen: String,
    /// Test seam: write presets here instead of the config folder. `None` in the running app.
    pub preset_file: Option<PathBuf>,
    pub source: Option<Source>,
    /// The scaled picture for (picture id, rotation, flip, crop), kept between slider moves.
    pub prepared: Option<(u64, u8, bool, Option<render::Crop>, render::Prepared)>,
    /// The scaled label for (picture id, rotation, flip, crop x×100, crop y×100), kept while the
    /// crop window is dragged: only the tone is redone on each move.
    pub label_prepared: Option<(u64, u8, bool, u16, u16, render::Prepared)>,
    pub pic_opts: PictureOpts,
    pub code_text: TextEdit,
    /// What `code_text` held at the last poll (see `mcp_port_seen`).
    pub code_text_seen: String,
    pub code_opts: CodeOpts,
    pub term: Term,
    pub gallery: Gallery,
    /// How many gallery thumbnails to make, kept between runs (`gallery_limit`).
    pub gallery_limit: usize,
    /// Whether the gallery groups by day and month, kept between runs (`group_by_date`).
    pub group_by_date: bool,
    /// Whether the window is in front of the user (not minimised or put away). Written
    /// together with `window_focused` by `set_window_focused` (Rune's `App::on_focus`): a minimised window
    /// deactivates on Windows, so it reads `false` too. Rests at `true` until the first focus
    /// event (unknown counts as active; headless snapshots never hear one). The gallery tick
    /// reads it, so the folder is not walked while the window is away (see `tick_gallery`).
    pub window_active: bool,
    /// Whether the picture gallery was on screen at the last gallery tick (Image tab, drawer
    /// open, window active). The tick spots the false-to-true edge — however the user got
    /// there: tab, rail tile, drawer caret — and rescans at once; the false side is also
    /// where the tick releases every retained thumbnail (#399).
    pub gallery_visible: bool,
    /// A gallery picture is being dragged; the compositor feeds in where the pointer is.
    pub drag: Option<ThumbDrag>,
    pub pointer: Option<(f32, f32)>,
    /// While dragging: the pointer is over the preview, where letting go prints.
    pub over_stage: bool,
    // The composed result, shown as the preview and sent to the printer.
    pub dirty: bool,
    pub composed: Result<Bitmap, String>,
    pub preview: Option<Image>,
    /// The preview shows only the end of a very long ticket.
    pub preview_cropped: bool,
    /// How many rows were cut off the top of the preview (0 when nothing was cropped). Region
    /// coordinates are already shifted by this amount.
    pub preview_crop: usize,
    /// Atelier: which popover is open above the strip, if any.
    #[allow(dead_code)]
    pub active_popover: Option<Popover>,
    /// Atelier: what is typed in the gallery's theme search box.
    #[allow(dead_code)]
    pub theme_search: TextEdit,
    /// Atelier: theme families the gallery has folded shut.
    #[allow(dead_code)]
    pub collapsed_families: BTreeSet<Family>,
    /// Atelier+: the preview is shown at its actual size (one paper dot per point).
    #[allow(dead_code)]
    pub zoom_actual: bool,
}

impl Default for App {
    fn default() -> Self {
        // The gallery's two settings live here as well as in `settings.txt`, so a snapshot (which
        // skips the normal settings load in `main`) still gets the same starting gallery.
        let saved = settings::load();
        let gallery_limit = saved.gallery_limit;
        let group_by_date = saved.group_by_date;
        // The drawer and its folded families come back as they were left; an unknown slug is
        // ignored rather than failing the restore, and no saved choice keeps the default.
        let drawer_open = saved.drawer_open.unwrap_or(false);
        let collapsed_families: BTreeSet<Family> = saved.collapsed_families.iter().filter_map(|slug| family_from_slug(slug)).collect();
        App {
            review_mode: false,
            cmd: None,
            events: None,
            images: None,
            ipc: None,
            update_rx: None,
            update: None,
            logo: None,
            printer_art: None,
            printer_art_label: None,
            title_shown: String::new(),
            fx_on: false,
            palette: crate::style::PaletteId::default(),
            clock: 0.0,
            window_focused: true,
            last_activity_at: 0.0,
            fx_paused: false,
            fx_wake_epoch: 0,
            press_at: None,
            error_at: None,
            fire_until: None,
            boo_until: None,
            konami: Konami::default(),
            logo_taps: 0,
            ghost_taps: 0,
            ghost_turn: 0,
            ghost_said_at: None,
            // Before any clock: the first frame shows the usual line, never a hint.
            mode_at: f32::NEG_INFINITY,
            ghost_spot: 0,
            ghost_moved_at: 0.0,
            ghost_clock_t: 0.0,
            ghost_clock_seen: None,
            ghost_clock_frozen: false,
            ghost_clock_epoch: 0,
            ghost_drag: None,
            ghost_at: None,
            ghost_swing: 0.0,
            ghost_swing_at: 0.0,
            tagline_turn: 0,
            pointer_at: None,
            pointer_seen: None,
            wake_pending: None,
            shown: None,
            seed: 0x5EED,
            link: Link::Offline,
            battery: None,
            info: DeviceInfo::default(),
            rssi: None,
            discovered: Vec::new(),
            scanning: false,
            preferred: None,
            preferred_kind: None,
            auto_connect: true,
            user_disconnected: false,
            last_attempt: None,
            auto_attempt: false,
            status: "Not connected".into(),
            error: None,
            printing: Printing::Idle,
            mode: Mode::Text,
            drawer_open,
            printers_open: false,
            right_open: Some(RightSection::Theme),
            drawer_space: DrawerSpace::default(),
            density: 1,
            copies: 1,
            space_after: 0,
            text: TextEdit::new(""),
            text_opts: TextOpts::default(),
            theme: Theme::Plain,
            frame: None,
            icon: String::new(),
            placements: Vec::new(),
            icon_drag: None,
            theme_edits: BTreeMap::new(),
            theme_bodies: BTreeMap::new(),
            editing: None,
            edit_room: None,
            regions: Vec::new(),
            form_shuffle: 0,
            closing_line: true,
            mcp_port: TextEdit::new(&crate::mcp_setup::http_port().to_string()),
            mcp_port_seen: crate::mcp_setup::http_port().to_string(),
            print_label_once: false,
            theme_thumbs: Default::default(),
            icon_thumbs: Default::default(),
            theme_bad: Default::default(),
            theme_report: Default::default(),
            theme_sig: 0,
            theme_checked: None,
            fav_themes: Vec::new(),
            presets: settings::load_presets(),
            preset_name: TextEdit::new(""),
            preset_name_seen: String::new(),
            preset_file: None,
            source: None,
            prepared: None,
            label_prepared: None,
            pic_opts: PictureOpts::default(),
            code_text: TextEdit::new(""),
            code_text_seen: String::new(),
            code_opts: CodeOpts::default(),
            term: Term::default(),
            gallery: {
                let mut gallery = Gallery::default();
                gallery.limit = gallery_limit;
                gallery.group_by_date = group_by_date;
                gallery
            },
            gallery_limit,
            group_by_date,
            window_active: true,
            gallery_visible: false,
            drag: None,
            pointer: None,
            over_stage: false,
            dirty: true,
            composed: Err("nothing to print".into()),
            preview: None,
            preview_cropped: false,
            preview_crop: 0,
            active_popover: None,
            theme_search: TextEdit::new(""),
            collapsed_families,
            zoom_actual: false,
        }
    }
}

/// Blank paper below a bitmap: `mm` millimetres of empty rows (8 dots each), 0 to
/// [`render::MAX_SPACE_MM`]. Nothing is added at 0 mm: the bitmap is exactly what it was.
fn with_space_after(bitmap: Bitmap, mm: u8) -> Bitmap {
    match mm.min(render::MAX_SPACE_MM) as usize * render::DOTS_PER_MM {
        0 => bitmap,
        rows => render::stack(&[bitmap, Bitmap::blank(rows)], 0),
    }
}

/// The stable slug `settings.txt` spells a family by (its `collapsed-family=<slug>` lines).
/// One mapping for the whole app — saving, restoring and the library's keys all read it here,
/// so a slug written by one build is the slug the next build folds back.
pub(crate) fn family_slug(family: Family) -> &'static str {
    match family {
        Family::Shop => "shops",
        Family::Travel => "travel",
        Family::OldWorld => "old-world",
        Family::Papers => "papers",
        Family::Forms => "forms",
        Family::Retro => "retro",
        Family::Labels => "labels",
        Family::Mine => "my-themes",
    }
}

/// The family a saved slug names, or `None` for a slug this build does not know (a hand-edited
/// file, or one from a newer build): restoring simply leaves that family unfolded.
pub(crate) fn family_from_slug(slug: &str) -> Option<Family> {
    Family::ALL.into_iter().find(|f| family_slug(*f) == slug)
}

/// Seconds the ghost keeps one line before saying another. It is a slow, ambient line.
pub const GHOST_TURN: f64 = 15.0 * 60.0;
/// Seconds the ghost explains the tab that just opened before going back to its usual lines.
pub const GHOST_HINT: f64 = 12.0;
/// Seconds the ghost floats in one spot before drifting round the ticket to another.
pub const GHOST_MOVE: f64 = 26.0;
/// The spots it drifts between: right of the ticket, left of it, above it, then beside the case.
pub const GHOST_SPOTS: u8 = 4;
/// The furthest the ghost's column leans while a hand drags its face, in radians (about nine
/// degrees): enough to read as paper on a spring, not enough to leave the stage.
pub const GHOST_SWING_MAX: f32 = 0.16;
/// Radians of lean for each point the hand travels sideways: a slow drag leans it a hair, a flick
/// reaches the limit after about twenty points in a frame.
pub const GHOST_SWING_PER_POINT: f32 = 0.008;
/// How long the lean takes to fall to about a third of itself, in seconds.
pub const GHOST_SWING_FALL: f64 = 0.22;
/// Below this many radians the lean is settled, and the tick stops asking for frames.
pub const GHOST_SWING_SETTLED: f32 = 0.005;
/// Seconds the line under the wordmark keeps before printing another one.
pub const TAGLINE_TURN: f64 = 60.0;
/// Seconds the line under the wordmark takes to come up out of the slot, like paper leaving the
/// printer. Short: it is a gesture, not a wait.
pub const TAGLINE_RISE: f64 = 0.7;
/// How fast the typed-out lines appear, in characters per second.
pub const TYPE_CPS: f64 = 28.0;
/// The gap between two frames of the app's own clock while a hand is on something: a picture
/// pulled toward the printer, the ghost's face, or the lean a drag left that is still falling back.
/// 120 frames a second, so the thing stays glued to the pointer instead of lagging in steps.
const FRAME_DRAG: Duration = Duration::from_millis(8);
/// The gap for everything that moves quickly: 60 frames a second — the tagline rising, a line
/// typing out, flames, smoke, a shake. The ghost's bob alone no longer pays this rate (Perf
/// 317d, see `FRAME_FLOAT`); these are short gestures, not a constant look.
const FRAME_MOVE: Duration = Duration::from_millis(16);
/// The gap for purely ambient motion (Perf 317d): the ghost's sinusoidal bob and the aurora,
/// when no fast effect (flames, lightning, a shockwave, sparkles, a pulse, heat haze) is on
/// screen. 20 frames a second keeps the bob reading as floating — its largest step is well
/// under half a point — while asking for a third of the view rebuilds the 60 Hz tier did.
const FRAME_FLOAT: Duration = Duration::from_millis(50);
/// Seconds without input, printing or dragging after which the ambient effects pause even in
/// the foreground window (Perf 317d). Long enough that reading the ticket never freezes the
/// ghost mid-glance, short enough that a window left open stops costing a core.
pub const FX_IDLE_PAUSE: f64 = 45.0;

// ---- named ticket presets: the saved labels back to the types the renderer uses ---------------

fn preset_font(label: &str) -> FontChoice {
    match label {
        "Bold" => FontChoice::Bold,
        "Mono" => FontChoice::Mono,
        "Serif" => FontChoice::Serif,
        "Script" => FontChoice::Script,
        "Old English" => FontChoice::OldEnglish,
        "Stencil" => FontChoice::Stencil,
        "Impact" => FontChoice::Impact,
        "Playbill" => FontChoice::Playbill,
        "Typewriter" => FontChoice::Typewriter,
        "Chancery" => FontChoice::Chancery,
        "Papyrus" => FontChoice::Papyrus,
        "OCR" => FontChoice::Ocr,
        "Marker" => FontChoice::Marker,
        "Symbols" => FontChoice::Symbols,
        _ => FontChoice::Sans,
    }
}

fn preset_align(label: &str) -> Align {
    match label {
        "Center" => Align::Center,
        "Right" => Align::Right,
        _ => Align::Left,
    }
}

fn preset_mode(label: &str) -> Mode {
    match label {
        "Image" => Mode::Image,
        "Codes" => Mode::Codes,
        "Terminal" => Mode::Terminal,
        _ => Mode::Text,
    }
}

impl App {
    /// Ask for the preview to be rebuilt before the next frame. Nearly every handler that
    /// changes something on screen calls this, so it also stamps the moment as user activity:
    /// the ambient pause (Perf 317d) measures its foreground idle time from here. Only real
    /// input, print and drag handlers may call this — see [`App::touch_auto`] for the rest.
    pub fn touch(&mut self) {
        self.dirty = true;
        self.note_activity();
    }

    /// Ask for the preview to be rebuilt before the next frame, without stamping activity:
    /// an automatic source changed something on screen — a Bluetooth discovery cycle, a
    /// watched folder or themes folder changing, a terminal line arriving over the pipe —
    /// which must redraw but never restart the foreground idle clock. Stamping here would
    /// hold the ambient pause off forever behind an idle window the user has walked away
    /// from (the auto-connect retry alone cycles faster than `FX_IDLE_PAUSE`). Automatic
    /// paths take this; user input, print and drag paths take [`App::touch`].
    pub fn touch_auto(&mut self) {
        self.dirty = true;
    }

    /// Note that the user (or a print) just did something, so the ambient effects are awake:
    /// the idle clock restarts and any pause lifts at once. `poll` re-derives the pause from
    /// focus and printing on its next pass, so stamping activity in a background window does
    /// not wake its effects for more than that pass. Lifting an actual pause bumps the wake
    /// epoch, which is how the effects' clocks learn the span was slept through even when
    /// no frame ran paused in between.
    pub fn note_activity(&mut self) {
        self.last_activity_at = self.clock;
        if self.fx_paused {
            self.fx_paused = false;
            self.fx_wake_epoch += 1;
        }
    }

    /// Typing in the small editors counts as activity (Perf 317d review), even though the
    /// focused editor takes those keys before `main::on_key` ever sees them: `mcp_port` and
    /// `preset_name` have no `on_input_change` handler, so `poll` compares what they hold
    /// against the `*_seen` notes here, once per poll, and stamps any change. `code_text`
    /// already stamps through its `on_input_change` in the stage; covering it here too keeps
    /// one rule for every editor a keystroke can land in without an app handler.
    pub fn note_text_input_activity(&mut self) {
        let mut typed = false;
        let mcp = self.mcp_port.display().0.to_string();
        if mcp != self.mcp_port_seen {
            self.mcp_port_seen = mcp;
            typed = true;
        }
        let preset = self.preset_name.display().0.to_string();
        if preset != self.preset_name_seen {
            self.preset_name_seen = preset;
            typed = true;
        }
        let code = self.code_text.display().0.to_string();
        if code != self.code_text_seen {
            self.code_text_seen = code;
            typed = true;
        }
        if typed {
            self.note_activity();
        }
    }

    /// The window gained or lost focus (`main::on_focus` forwards Rune's transition here).
    /// Gaining it is activity; losing it pauses the ambient effects on the next refresh.
    /// The one handler behind both focus fields: `window_focused` drives the ambient pause
    /// and `window_active` gates the gallery tick, so they always move together. A change
    /// marks the app dirty — a user-visible state change the next poll must apply at once
    /// (pause on loss, gallery rescan on return) — but on loss it stamps no activity:
    /// `note_activity` above is the gain side only, never a `touch` on the way out.
    pub fn set_window_focused(&mut self, focused: bool) {
        let changed = self.window_focused != focused || self.window_active != focused;
        self.window_focused = focused;
        self.window_active = focused;
        if focused {
            self.note_activity();
        } else {
            self.refresh_ambient_pause();
        }
        if changed {
            self.dirty = true;
        }
    }

    /// Re-derive `fx_paused` from where things stand now: focus, time since the last activity,
    /// a print in flight, a drag (the window's own frame drag included). Called from `poll`
    /// before the tick is read, and from `set_window_focused` on focus loss.
    pub fn refresh_ambient_pause(&mut self) {
        let dragging = crate::chrome::window_moving() || self.drag.is_some() || self.ghost_drag.is_some();
        let due = ambient_pause_due(
            self.window_focused,
            self.clock - self.last_activity_at,
            self.printing.is_busy(),
            dragging,
        );
        // A refresh that lifts the pause (a print started, a drag began) is a wake like any
        // other: bump the epoch once, on the transition only.
        if self.fx_paused && !due {
            self.fx_wake_epoch += 1;
        }
        self.fx_paused = due;
    }

    /// Open the drawer, or close it. The `touch` is the whole point: `poll` only rebuilds the view
    /// when the app is dirty, so a control that flips the flag alone does nothing on screen.
    pub fn toggle_drawer(&mut self) {
        self.drawer_open = !self.drawer_open;
        self.persist(|s| s.drawer_open = Some(self.drawer_open));
        self.touch();
    }

    /// Open or close the printers panel folded under the scene, and ask for the redraw.
    pub fn toggle_printers(&mut self) {
        self.printers_open = !self.printers_open;
        self.touch();
    }

    /// Open or close one section of the right drawer: opening another closes the current one.
    pub fn toggle_right(&mut self, section: RightSection) {
        self.right_open = if self.right_open == Some(section) { None } else { Some(section) };
        self.touch();
    }
    /// Open the popover `p`, or close it when it is already the open one; ask for the redraw.
    #[allow(dead_code)]
    pub fn toggle_popover(&mut self, p: Popover) {
        self.active_popover = if self.active_popover == Some(p) { None } else { Some(p) };
        self.touch();
    }

    /// Close whichever popover is open (if any), and ask for the redraw.
    #[allow(dead_code)]
    pub fn close_popover(&mut self) {
        self.active_popover = None;
        self.touch();
    }

    /// Fold or unfold one theme family in the gallery's list, and ask for the redraw.
    pub fn toggle_family_collapse(&mut self, f: Family) {
        if !self.collapsed_families.remove(&f) {
            self.collapsed_families.insert(f);
        }
        self.persist_collapsed_families();
        self.touch();
    }

    /// Write the folded families to `settings.txt` as slugs, in `Family::ALL` order so the file
    /// reads the same whatever order the user folded things in (the set iterates by variant,
    /// not by fold order). In review mode `persist` drops the write.
    fn persist_collapsed_families(&self) {
        let slugs: Vec<String> = Family::ALL.into_iter().filter(|f| self.collapsed_families.contains(f)).map(|f| family_slug(f).to_string()).collect();
        self.persist(|s| s.collapsed_families = slugs);
    }

    /// The gallery theme search as plain text: the native `TextInput` edits the `TextEdit`,
    /// the theme filter reads this.
    pub fn theme_search_text(&self) -> String {
        self.theme_search.display().0
    }

    /// Empty the gallery theme search and ask for the redraw that restores every theme. An
    /// already-empty search changes nothing, so it asks for no redraw either.
    pub fn clear_theme_search(&mut self) {
        if !self.theme_search_text().is_empty() {
            self.theme_search.clear();
            self.touch();
        }
    }

    /// Atelier+: show the preview at its actual size (one paper dot per point), or back to fit.
    #[allow(dead_code)]
    pub fn toggle_zoom_actual(&mut self) {
        self.zoom_actual = !self.zoom_actual;
        self.touch();
    }

    /// Atelier+: fold every theme family in the gallery, and ask for the redraw.
    pub fn collapse_all_families(&mut self) {
        self.collapsed_families = Family::ALL.into_iter().collect();
        self.persist_collapsed_families();
        self.touch();
    }

    /// Atelier+: unfold every theme family in the gallery, and ask for the redraw.
    pub fn expand_all_families(&mut self) {
        self.collapsed_families.clear();
        self.persist_collapsed_families();
        self.touch();
    }

    /// Atelier+: encode the composed ticket as a PNG (the on-screen preview picture, teeth and
    /// paper included), for a copy or share action wired up later. An error carries the reason
    /// composing failed, or the encoder's own message.
    #[allow(dead_code)]
    pub fn encode_preview_png(&self) -> Result<Vec<u8>, String> {
        use image::ImageEncoder as _;

        let bitmap = self.composed.as_ref().map_err(|e| e.clone())?;
        let (w, h, rgba) = render::preview_rgba(bitmap);
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(std::io::Cursor::new(&mut out))
            .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }

    /// Atelier+: go to the Text tab with the drawer open on the themes, on the first label theme
    /// when label is true or on Plain when it is false. The theme pick goes through set_theme,
    /// so each theme keeps the body written on it and the redraw is asked for as on a gallery click.
    #[allow(dead_code)]
    pub fn switch_to_target_themes(&mut self, label: bool) {
        self.mode = Mode::Text;
        self.drawer_open = true;
        self.active_popover = None;
        let theme = if label {
            Theme::BUILTIN
                .into_iter()
                .find(|t| t.target() == render::Target::Label)
                .unwrap_or(Theme::Plain)
        } else {
            Theme::Plain
        };
        self.set_theme(theme);
    }

    /// Put the drawer away (Escape, and the "×" in its header), and ask for the redraw.
    pub fn close_drawer(&mut self) {
        self.drawer_open = false;
        self.persist(|s| s.drawer_open = Some(self.drawer_open));
        self.touch();
    }

    /// The window title doubles as a status line, so the taskbar says what the printer is doing.
    pub fn window_title(&self) -> String {
        let state = if self.printing.is_busy() {
            format!("Printing {:.0}%", self.printing.progress() * 100.0)
        } else {
            match &self.link {
                Link::Offline => return "Tronic Printer".into(),
                Link::Connecting => "Connecting…".into(),
                Link::Online(_) => match self.battery {
                    Some(b) => format!("Connected · {b}%"),
                    None => "Connected".into(),
                },
            }
        };
        format!("Tronic Printer · {state}")
    }

    pub fn compose(&self) -> Result<Bitmap, String> {
        match self.mode {
            Mode::Text => {
                if self.on_a_label_printer() {
                    // A label theme is the label printer's own ticket: draw it. The pocket themes
                    // do not fit that head, so they get a blank label instead.
                    return match self.theme.target() {
                        render::Target::Label => render::themed(self.theme, &self.text.display().0, &self.theme_fields(), self.text_opts),
                        render::Target::Pocket => Ok(Bitmap::blank_at(render::LABEL_WIDTH, render::LABEL_HEIGHT)),
                    };
                }
                let body = self.text.display().0;
                if self.theme == Theme::Plain && body.trim().is_empty() {
                    // Plain has no frame, so an empty box would leave the stage with only the
                    // ghost: no paper to click on. Keep a short blank sheet instead. Printing it
                    // is still refused by `print` (and by `jobs`), so this is a surface to write
                    // on, not a ticket.
                    return Ok(self.blank_sheet());
                }
                Ok(self.with_icon(render::themed(self.theme, &body, &self.theme_fields(), self.text_opts)?))
            }
            // The other tabs have nothing to draw either: a blank sheet keeps paper on the stage
            // (and the ghost round it) instead of an empty hole. `can_print` and `print` refuse
            // it, so it is a place to start, never an empty job.
            Mode::Image => match &self.source {
                Some(src) => {
                    if self.on_a_label_printer() {
                        Ok(render::label_picture(src, self.pic_opts))
                    } else {
                        // A pocket picture is a ticket too: the same free pictogram placements
                        // belong on it (the label head has no room for them).
                        Ok(self.with_icon(render::picture(src, self.pic_opts)))
                    }
                }
                None => Ok(self.blank_sheet()),
            },
            Mode::Codes => {
                let code = self.code_text.display().0;
                if code.trim().is_empty() {
                    Ok(self.blank_sheet())
                } else {
                    render::code(&code, self.code_opts)
                }
            }
            Mode::Terminal => {
                let text = self.term.text();
                if text.trim().is_empty() {
                    Ok(self.blank_sheet())
                } else {
                    render::text(&text, self.terminal_opts())
                }
            }
        }
    }

    /// OR every pinned pictogram onto a pocket ticket or picture where the user put it. A placement
    /// may cover printed ink — that is the point of a free placement — so no row is added and the
    /// ticket keeps its height. A box that would fall off a short ticket is clamped onto it, never
    /// silently dropped: a one-line Plain body is shorter than `ICON_DEFAULT_Y + ICON_DOTS`.
    /// Labels, Codes, Terminal and the empty tabs' blank sheets take no pictogram.
    fn with_icon(&self, ticket: Bitmap) -> Bitmap {
        if !matches!(self.mode, Mode::Text | Mode::Image) || self.on_a_label_printer() || self.shows_blank_sheet() {
            return ticket;
        }
        // No paper to draw onto. Otherwise a placement is clamped in, not skipped.
        if ticket.width == 0 || ticket.height == 0 {
            return ticket;
        }
        let mut ticket = ticket;
        for p in &self.placements {
            // A stale name (from an older build) is ignored, not fatal.
            let Ok(icon) = render::svg::icon_bitmap(&p.name, ICON_DOTS) else {
                continue;
            };
            let x = p.x.clamp(0, ticket.width.saturating_sub(ICON_DOTS as usize) as i32);
            let y = p.y.min(ticket.height.saturating_sub(ICON_DOTS as usize) as i32);
            render::draw::or_at(&mut ticket, &icon, x, y);
        }
        ticket
    }

    /// The height of the blank sheet every tab shows when it has nothing to compose: three lines
    /// of the text settings, so the empty tabs all hand the stage paper of the same size.
    fn blank_sheet(&self) -> Bitmap {
        let line = (self.text_opts.px + self.text_opts.line_gap).max(1.0) as usize;
        Bitmap::blank(render::TEETH + 3 * line)
    }

    /// What the theme's little form holds, by field key.
    pub fn theme_fields(&self) -> render::Fields {
        let mut out: render::Fields =
            self.theme.fields().iter().map(|f| (f.key.to_string(), self.theme_edits.get(f.key).map_or_else(String::new, |e| e.display().0.to_string()))).collect();
        // Settings of the app, not text on the ticket (see `Ctx`).
        // Placements replaced the `_icon*` slot fields; the slots stay as a renderer capability only.
        if self.theme.shuffles() {
            out.insert("_shuffle".into(), self.form_shuffle.to_string());
        }
        if self.theme.is_form() {
            out.insert("_closing".into(), if self.closing_line { "on" } else { "off" }.into());
        }
        if let Some(id) = self.frame {
            out.insert("_frame".into(), id.id().into());
        }
        out
    }

    /// Pick a frame, or clear it when the same one is picked again. Pressing the chosen pill a
    /// second time is the "none" choice: five pills, no sixth chip to find room for in the card.
    pub fn set_frame(&mut self, id: FrameId) {
        self.frame = if self.frame == Some(id) { None } else { Some(id) };
        self.touch();
    }

    /// Set the name highlighted on the pictogram chip. The ink comes from [`App::add_icon`]; this
    /// only tracks which pictogram was picked last so the UI can keep its border on it.
    pub fn set_icon(&mut self, name: &str) {
        self.icon = name.to_string();
        self.touch();
    }

    /// Pin a new pictogram onto the pocket ticket. A name outside [`render::svg::ICONS`] is ignored
    /// outright. There is no cap: every pick adds another placement, even over existing ink.
    pub fn add_icon(&mut self, name: &str) {
        if !render::svg::ICONS.iter().any(|(n, _)| *n == name) {
            return;
        }
        self.placements.push(IconPlacement { name: name.to_string(), x: ICON_DEFAULT_X, y: ICON_DEFAULT_Y });
        self.icon = name.to_string();
        self.touch();
    }

    /// Unpin the pictogram at `index`. Other placements keep their spots and order. The highlighted
    /// pictogram (`icon`) follows the remaining placements, so it is never left pointing at one
    /// that was just removed: it names the first survivor, or nothing when none remain.
    pub fn remove_icon(&mut self, index: usize) {
        if index < self.placements.len() {
            self.placements.remove(index);
            self.icon = self.placements.first().map(|p| p.name.clone()).unwrap_or_default();
        }
        self.touch();
    }

    /// Drag a placement by (`dx`, `dy`) dots. The x box stays on the 384-dot paper; y only has to
    /// stay positive — a ticket's height is known after composition, so [`App::with_icon`] clamps
    /// the box onto a short sheet (this is only a safety net for that case).
    pub fn move_icon(&mut self, index: usize, dx: i32, dy: i32) {
        if let Some(p) = self.placements.get_mut(index) {
            let max_x = protocol::WIDTH_DOTS as i32 - ICON_DOTS as i32;
            p.x = (p.x + dx).clamp(0, max_x);
            p.y = (p.y + dy).max(0);
        }
        self.touch();
    }

    /// Start dragging the placement at `index`. `dx0`/`dy0` are the pointer's travel at the press
    /// (normally zero, but given by the view so no hidden state is read). Keeping both the start
    /// position and the start travel lets every later move set an absolute position.
    pub fn begin_icon_drag(&mut self, index: usize, dx0: f32, dy0: f32) {
        self.icon_drag = self.placements.get(index).map(|p| IconDrag {
            index,
            x0: p.x,
            y0: p.y,
            dx0,
            dy0,
        });
    }

    /// Put the dragged placement where the pointer now says. `dx`/`dy` are the pointer's *total*
    /// travel since the press and `fit` turns window points into paper dots, so adding them to the
    /// recorded start keeps the icon under the pointer instead of letting it run away. Clamped
    /// exactly as [`App::move_icon`] clamps.
    pub fn drag_icon_to(&mut self, dx: f32, dy: f32, fit: f32) {
        let Some(drag) = self.icon_drag else { return };
        // A collapsed stage has no usable scale; ignore the move rather than divide by zero.
        if fit <= 0.0 {
            return;
        }
        let Some(p) = self.placements.get_mut(drag.index) else { return };
        let max_x = protocol::WIDTH_DOTS as i32 - ICON_DOTS as i32;
        p.x = (drag.x0 + ((dx - drag.dx0) / fit) as i32).clamp(0, max_x);
        p.y = (drag.y0 + ((dy - drag.dy0) / fit) as i32).max(0);
        self.touch();
    }

    /// The pointer was released or the gesture was cancelled: forget the drag, so later moves do
    /// nothing until a new press begins one.
    pub fn end_icon_drag(&mut self) {
        self.icon_drag = None;
    }

    /// The box a part of the form is written in. Boxes are made when first written on: a theme
    /// that has no field by that key never reads it (`theme_fields` only asks for its own), so the
    /// value cannot land in another field's box.
    pub fn edit_for(&mut self, key: &'static str) -> &mut TextEdit {
        self.theme_edits.entry(key).or_insert_with(|| TextEdit::new(""))
    }

    /// "Shuffle" on a silly form: other wording for its boxes and closing line.
    pub fn shuffle_form(&mut self) {
        self.form_shuffle += 1;
        self.touch();
    }

    /// A clean sheet to write on: no text and no details.
    pub fn blank_form(&mut self) {
        self.text = TextEdit::new("");
        self.theme_edits.clear();
        self.touch();
    }

    /// Pick a theme. Each theme keeps the body that was written on it: nothing typed on one
    /// theme ever rides along into another. A theme never written on shows its own example, so
    /// the Receipt's item list cannot land on a Wanted poster. Plain is the exception: its body
    /// is always empty so plain tickets show the user's own text.
    pub fn set_theme(&mut self, theme: Theme) {
        self.set_theme_stamped(theme, true);
    }

    /// `set_theme`, with the redraw stamped as user activity only when `user` says so:
    /// the automatic calls (a printer connecting, the watched themes folder changing) must
    /// redraw without restarting the idle clock — see [`App::touch_auto`].
    fn set_theme_stamped(&mut self, theme: Theme, user: bool) {
        let body = self.text.display().0.to_string();
        if !body.trim().is_empty() {
            // What was left on the theme we are leaving stays there, keyed by its id. An emptied
            // box leaves nothing behind: the next visit starts from the example again.
            self.theme_bodies.insert(self.theme.id(), body);
        }
        self.theme = theme;
        self.editing = None;
        self.edit_room = None;
        self.form_shuffle = 0;
        self.theme_edits.clear();
        self.text = TextEdit::new(self.theme_bodies.get(theme.id()).cloned().unwrap_or_else(|| if theme == Theme::Plain { String::new() } else { theme.sample().to_string() }));
        if user {
            self.touch();
        } else {
            self.touch_auto();
        }
    }

    /// Clear everything written on this ticket: close any open box, drop the form's values and
    /// the body left on this theme, and show the theme's example again.
    pub fn reset_writing(&mut self) {
        self.editing = None;
        self.edit_room = None;
        self.theme_edits.clear();
        self.theme_bodies.remove(self.theme.id());
        self.text = TextEdit::new(self.theme.sample());
        self.touch();
    }

    // ---- named ticket presets ----------------------------------------------------------------
    //
    // Different from `render::presets`: those are static sets of filler words a theme draws for
    // fields the user left empty, picked from the ticket's seed. These are whole tickets the user
    // named, kept on disk and put back exactly as they were.

    fn persist_presets(&self) {
        if self.review_mode {
            return;
        }
        match &self.preset_file {
            Some(path) => settings::save_presets_to(path, &self.presets),
            None => settings::save_presets(&self.presets),
        }
    }

    fn preset_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
        self.touch();
    }

    fn preset_index(&self, name: &str) -> Option<usize> {
        self.presets.iter().position(|p| p.name == name)
    }

    /// The named tickets, in the order they were saved (oldest first).
    pub fn presets(&self) -> &[settings::TicketPreset] {
        &self.presets
    }

    /// Save the current ticket under `name`: theme, body, form values, text settings, print
    /// settings and pictogram placements. An existing name is replaced; at the cap the oldest
    /// preset goes. A bad name is reported in `error` and changes nothing.
    pub fn save_preset(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.preset_error("Give the preset a name first.");
            return;
        }
        if name.chars().count() > 48 || name.chars().any(char::is_control) {
            self.preset_error("That preset name is too long or has a control character.");
            return;
        }
        self.error = None;
        let preset = settings::TicketPreset {
            name: name.to_string(),
            theme: self.theme.id().to_string(),
            body: self.text.display().0.to_string(),
            fields: self
                .theme_edits
                .iter()
                .filter(|(_, edit)| !edit.display().0.is_empty())
                .map(|(key, edit)| ((*key).to_string(), edit.display().0.to_string()))
                .collect(),
            px: self.text_opts.px.to_bits(),
            line_gap: self.text_opts.line_gap.to_bits(),
            margin_y: self.text_opts.margin_y.to_bits(),
            margin_x: self.text_opts.margin_x.to_bits(),
            font: self.text_opts.font.label().to_string(),
            frame: self.frame.map(|id| id.id().to_string()).unwrap_or_default(),
            align: match self.text_opts.align {
                Align::Left => "Left",
                Align::Center => "Center",
                Align::Right => "Right",
            }
            .to_string(),
            invert: self.text_opts.invert,
            break_anywhere: self.text_opts.break_anywhere,
            density: self.density,
            copies: self.copies,
            space_after: self.space_after,
            mode: self.mode.label().to_string(),
            placements: self
                .placements
                .iter()
                .map(|p| settings::PresetIcon { name: p.name.clone(), x: p.x, y: p.y })
                .collect(),
            form_shuffle: self.form_shuffle,
            closing_line: self.closing_line,
        };
        match self.preset_index(name) {
            Some(i) => self.presets[i] = preset,
            None if self.presets.len() >= settings::MAX_PRESETS => {
                self.presets.remove(0);
                self.presets.push(preset);
            }
            None => self.presets.push(preset),
        }
        self.persist_presets();
        self.touch();
    }

    /// Put a saved ticket back and rebuild the composed bitmap. Unknown names are reported in
    /// `error` and leave the current ticket alone. Field keys are matched against the theme being
    /// restored, so a value saved for one theme can never land in another one's box.
    pub fn apply_preset(&mut self, name: &str) {
        let Some(i) = self.preset_index(name) else {
            self.preset_error(format!("No preset called “{name}”."));
            return;
        };
        let preset = self.presets[i].clone();
        let theme = Theme::from_id(&preset.theme).unwrap_or(Theme::Plain);
        let fields: Vec<(&'static str, TextEdit)> = preset
            .fields
            .iter()
            .filter_map(|(key, value)| theme.fields().iter().find(|f| f.key == key).map(|f| (f.key, TextEdit::new(value))))
            .collect();
        self.error = None;
        self.theme = theme;
        self.text = TextEdit::new(&preset.body);
        self.theme_bodies.insert(self.theme.id(), preset.body.clone());
        self.theme_edits = fields.into_iter().collect();
        self.text_opts.px = f32::from_bits(preset.px);
        self.text_opts.line_gap = f32::from_bits(preset.line_gap);
        self.text_opts.margin_y = f32::from_bits(preset.margin_y);
        self.text_opts.margin_x = f32::from_bits(preset.margin_x);
        self.text_opts.font = preset_font(&preset.font);
        // An older preset has an empty value: `parse` gives no frame, as for any reserved field.
        self.frame = FrameId::parse(&preset.frame);
        self.text_opts.align = preset_align(&preset.align);
        self.text_opts.invert = preset.invert;
        self.text_opts.break_anywhere = preset.break_anywhere;
        self.density = preset.density;
        self.copies = preset.copies;
        self.space_after = preset.space_after.min(render::MAX_SPACE_MM);
        self.mode = preset_mode(&preset.mode);
        self.placements = preset
            .placements
            .iter()
            .map(|icon| IconPlacement { name: icon.name.clone(), x: icon.x, y: icon.y })
            .collect();
        self.icon = self.placements.last().map(|p| p.name.clone()).unwrap_or_default();
        self.form_shuffle = preset.form_shuffle;
        self.closing_line = preset.closing_line;
        // A ticket put back from a name is a fresh ticket: no box left open over its ink.
        self.editing = None;
        self.edit_room = None;
        self.icon_drag = None;
        self.refresh();
        self.touch();
    }

    /// Forget one named ticket. Other presets keep their names and their order. An unknown name
    /// is reported in `error` and changes nothing.
    pub fn delete_preset(&mut self, name: &str) {
        let Some(i) = self.preset_index(name) else {
            self.preset_error(format!("No preset called “{name}”."));
            return;
        };
        self.presets.remove(i);
        self.error = None;
        self.persist_presets();
        self.touch();
    }

    /// Monospace, breaking anywhere so columns stay put.
    pub fn terminal_opts(&self) -> TextOpts {
        TextOpts { px: term::SIZES[self.term.size.min(2)], font: FontChoice::Mono, break_anywhere: true, margin_y: 2.0, ..TextOpts::default() }
    }

    /// The same, without the vertical margin: a live batch printed with feed 0 has to
    /// continue the previous batch, so it carries no blank rows of its own.
    fn terminal_opts_tight(&self) -> TextOpts {
        TextOpts { margin_y: 0.0, ..self.terminal_opts() }
    }

    /// The picture, with its slow rescale done once and kept: only a different picture, rotation
    /// or flip redoes it, so brightness and contrast follow a slider without stutter.
    fn compose_image(&mut self) -> Result<Bitmap, String> {
        let Some(src) = &self.source else { return Err("Choose a picture.".into()) };
        if self.on_a_label_printer() {
            let (gamma, bias) = match self.density_level() {
                protocol::Density::Light => (0.70, 16.0),
                protocol::Density::Medium => (0.82, 8.0),
                protocol::Density::Dark => (0.95, 0.0),
            };
            // The 112×240 render is cheap, but dragging the crop window changes the position on
            // every frame: keep the scale+gray step and only redo the tone while the window moves.
            let (id, rotate, flip) = (src.id, self.pic_opts.rotate, self.pic_opts.flip_h);
            let (cx, cy) = self.pic_opts.crop.map_or((0.5, 0.5), |c| (c.x, c.y));
            let key = (id, rotate, flip, (cx * 100.0).round() as u16, (cy * 100.0).round() as u16);
            let fresh = matches!(&self.label_prepared, Some((i, r, f, x, y, _)) if (*i, *r, *f, *x, *y) == key);
            if !fresh {
                let prepared = render::label_prepare(src, rotate, flip, self.pic_opts.crop);
                self.label_prepared = Some((key.0, key.1, key.2, key.3, key.4, prepared));
            }
            let Some((_, _, _, _, _, prepared)) = &self.label_prepared else { return Err("Choose a picture.".into()) };
            return Ok(render::label_tone(prepared, self.pic_opts, gamma, bias));
        }
        let (id, rotate, flip, crop) = (src.id, self.pic_opts.rotate, self.pic_opts.flip_h, self.pic_opts.crop);
        let fresh = matches!(&self.prepared, Some((i, r, f, c, _)) if (*i, *r, *f, *c) == (id, rotate, flip, crop));
        if !fresh {
            self.prepared = Some((id, rotate, flip, crop, render::prepare_with(src, rotate, flip, crop)));
        }
        let Some((_, _, _, _, prepared)) = &self.prepared else { return Err("Choose a picture.".into()) };
        // `refresh` reads this bitmap (and so does `print`) while `compose` builds its own from
        // `render::picture`: both must carry the pictograms or the preview and the paper disagree.
        Ok(self.with_icon(render::tone(prepared, self.pic_opts)))
    }

    /// Rebuild the composed bitmap and its preview picture.
    pub fn refresh(&mut self) {
        self.dirty = false;
        // Any ticket can be written on in the preview: it says where its writable parts are (the
        // text, each field), and a silly form being typed on is drawn blank there (the others
        // are covered by the text box instead). Drawn once: when nothing is being typed on,
        // that drawing is the ticket itself.
        self.regions.clear();
        // Every part of the form gets its (empty) box before the ticket is drawn: the paper reads
        // the boxes by key, and the UI shows the same ones.
        for f in self.theme.fields() {
            self.theme_edits.entry(f.key).or_insert_with(|| TextEdit::new(""));
        }
        let mut shown_form: Option<Bitmap> = None;
        // A label printer takes none of the pocket themes (384 dots wide), so `compose` hands it a
        // blank 112×240 label instead. Drawing the theme here would put the pocket ticket on the
        // stage and the label branch of `compose` would never be reached: leave `shown_form` empty
        // and `self.composed` falls back to `compose`. The label themes are the exception: they
        // are drawn at the label's own width, so they go through here like any other ticket.
        if self.mode == Mode::Text && (!self.on_a_label_printer() || self.theme.target() == render::Target::Label) {
            let mut fields = self.theme_fields();
            if let (true, Some(key)) = (self.theme.is_form(), self.editing) {
                fields.insert("_editing".into(), key.to_string());
            }
            if let Ok((bitmap, regions)) = render::themed_mapped(self.theme, &self.text.display().0, &fields, self.text_opts) {
                self.regions = regions;
                // The preview and the print read this bitmap, not `compose`, so the pictogram
                // belongs here too — on a row below the drawing, never over its ink.
                shown_form = Some(self.with_icon(bitmap));
            }
        } else if !(self.mode == Mode::Codes && self.editing == Some("_code")) {
            // Leaving the Text tab ends any form writing; the Codes sheet is the exception: its
            // box stays up while the first character turns the blank sheet into a code.
            self.editing = None;
            self.edit_room = None;
        }
        let blank_part = self.theme.is_form() && self.editing.is_some();
        self.composed = match &shown_form {
            Some(b) if !blank_part => Ok(b.clone()),
            // Image goes through `compose_image` normally; with no picture there is nothing to
            // prepare, so it gets the same blank sheet as the other empty tabs.
            _ if self.mode == Mode::Image && self.source.is_none() => Ok(self.blank_sheet()),
            _ if self.mode == Mode::Image => self.compose_image(),
            _ => self.compose(),
        };
        // Blank paper below every real ticket (`space_after`), never below the blank sheet an
        // empty tab shows: there is no job there to leave paper after. Never on a label printer
        // either: a label job is cut at 240 dots, so blank rows below it would be cut or lose the
        // tag. The preview reads this bitmap and `print` sends the same one, so the rows seen at
        // the bottom are the rows the printer feeds out.
        if !self.shows_blank_sheet() && !self.on_a_label_printer() {
            let drawn = std::mem::replace(&mut self.composed, Err(String::new()));
            self.composed = drawn.map(|b| with_space_after(b, self.space_after));
        }
        // The blank sheets come from `compose`, not from a theme, so nothing marked their inside
        // as writable. Plain is all body; an empty Codes sheet is all code text. Not on a label
        // printer: its 112-dot label has no room for a 384-dot write box, and `compose` sends the
        // text nowhere there anyway.
        let blank_plain = self.mode == Mode::Text
            && self.theme == Theme::Plain
            && self.text.display().0.trim().is_empty()
            && !self.on_a_label_printer();
        let blank_code = self.mode == Mode::Codes && self.code_text.display().0.trim().is_empty();
        if blank_plain || blank_code {
            if let Ok(sheet) = &self.composed {
                let key = if blank_code { "_code" } else { "body" };
                self.regions.push(render::Region { key: key.into(), x0: 0, x1: protocol::WIDTH_DOTS, y0: 0, y1: sheet.height });
            }
        }
        self.preview_cropped = false;
        self.preview_crop = 0;
        let source: Option<&Bitmap> = shown_form.as_ref().or(self.composed.as_ref().ok());
        let unchanged = self.preview.is_some() && source.is_some() && source == self.shown.as_ref();
        if !unchanged {
            self.preview = match (source, &self.images) {
                (Some(bitmap), Some(cache)) => {
                    let tail;
                    let shown = if bitmap.height > MAX_PREVIEW_ROWS {
                        tail = render::tail(bitmap, MAX_PREVIEW_ROWS);
                        &tail
                    } else {
                        bitmap
                    };
                    let (w, h, rgba) = render::preview_rgba(shown);
                    // Cap the raster Rune decodes and retains (uniform colour paper and ink
                    // average cleanly; the toothed edge is one flat colour with varying
                    // alpha). Dropping the previous handle on the next rebuild is what
                    // releases the old chain: Rune has no per-mip drop for a live image.
                    let (w, h, rgba) = preview_raster_capped(w, h, rgba);
                    let image = cache.rgba(w, h, rgba);
                    if rune::is_headless() {
                        // A snapshot draws a single frame, so don't leave the picture pending. A real
                        // window never waits: that made dragging a slider stutter.
                        let _ = image.wait();
                    }
                    Some(image)
                }
                _ => None,
            };
            self.shown = source.cloned();
        }
        self.preview_cropped = source.is_some_and(|b| b.height > MAX_PREVIEW_ROWS);
        if self.preview_cropped {
            // Keep the regions that fall in the visible tail, shifted up by the cropped rows, so
            // the in-place boxes still line up with what is on screen. Parts above the crop land in
            // unmapped() and are typed in the bar under the ticket instead.
            if let Some(b) = source {
                let offset = b.height.saturating_sub(MAX_PREVIEW_ROWS);
                self.preview_crop = offset;
                self.regions.retain_mut(|r| {
                    if r.y1 <= offset {
                        return false;
                    }
                    r.y0 = r.y0.saturating_sub(offset);
                    r.y1 = (r.y1 - offset).min(MAX_PREVIEW_ROWS);
                    true
                });
            }
        }
    }

    /// The parts of the ticket that cannot be written on in the preview (the theme draws them in
    /// a way that cannot be read back): `(key, name)`, to be typed in the bar under the ticket.
    pub fn unmapped(&self) -> Vec<(&'static str, &'static str)> {
        if self.mode != Mode::Text || self.composed.is_err() {
            return Vec::new();
        }
        let mut all: Vec<(&'static str, &'static str)> = vec![("body", "Text")];
        all.extend(self.theme.fields().iter().map(|f| (f.key, f.label)));
        all.retain(|(key, _)| !self.regions.iter().any(|r| r.key == *key));
        all
    }

    /// Themes drawn lying on their side (they print down the paper but read across it): the
    /// preview shows them turned, so a long ticket uses the width of the stage, not its height.
    pub fn preview_turned(&self) -> bool {
        self.mode == Mode::Text && matches!(self.theme.id(), "flight" | "train-old" | "banner")
    }

    /// The text box behind a part of the ticket: the text itself, the code text, or the field's own
    /// box, made when first written on. A key the theme does not have gets a box of its own, never
    /// the body's.
    pub fn region_edit_mut(&mut self, key: &'static str) -> &mut TextEdit {
        match key {
            "body" => &mut self.text,
            "_code" => &mut self.code_text,
            _ => self.edit_for(key),
        }
    }

    /// The `'static` key of a part of the picked theme (`body` counts, and `code` on the Codes tab),
    /// when it exists: a key left over from a theme loaded before (the themes folder reloaded under
    /// an open form) is not one, and nothing can be written there.
    fn region_key(&self, key: &str) -> Option<&'static str> {
        if key == "body" {
            return Some("body");
        }
        if key == "_code" && self.mode == Mode::Codes {
            return Some("_code");
        }
        self.theme.fields().iter().find(|f| f.key == key).map(|f| f.key)
    }

    /// Start writing on a part of the ticket in the preview.
    pub fn edit_region(&mut self, key: &str) {
        let Some(key) = self.region_key(key) else { return };
        // Freeze the layout at the ticket's height now, before the box blanks its part and the
        // text starts growing: `paper()` reads the composed bitmap otherwise, so every keystroke
        // would resize the printer and the sheet's window under the user's fingers.
        self.edit_room = self.composed.as_ref().ok().map(|b| render::preview_height(b) as f32);
        if let Some(old) = self.editing.take() {
            self.region_edit_mut(old).focused = false;
        }
        self.region_edit_mut(key).focused = true;
        self.editing = Some(key);
        self.touch();
    }

    /// The height the preview lays the ticket out at, paper effects included (a pocket ticket's
    /// toothed edge, a label's pad of liner): frozen while a box is open, the live bitmap's height
    /// otherwise. `paper()` and `stage_fit` both go through here, so the machine, the sheet and the
    /// write box can never disagree.
    pub fn ticket_height(&self) -> f32 {
        match (self.editing, self.edit_room) {
            (Some(_), Some(h)) => h,
            _ => self.composed.as_ref().map_or(0.0, |b| render::preview_height(b) as f32),
        }
    }

    /// Done writing on the preview: the ticket shows the text again.
    pub fn stop_editing(&mut self) {
        self.edit_room = None;
        if let Some(old) = self.editing.take() {
            self.region_edit_mut(&old).focused = false;
            self.touch();
        }
    }

    /// The stage is showing the empty sheet an empty tab falls back to (`blank_sheet`): there is no
    /// job to print, so no blank paper is left after it either.
    fn shows_blank_sheet(&self) -> bool {
        match self.mode {
            // On a label printer the Text tab shows the blank label `compose` makes, unless the
            // theme is one of the label printer's own: that one is a real job.
            Mode::Text => (self.on_a_label_printer() && self.theme.target() != render::Target::Label)
                || (self.theme == Theme::Plain && self.text.display().0.trim().is_empty()),
            Mode::Image => self.source.is_none(),
            Mode::Codes => self.code_text.display().0.trim().is_empty(),
            Mode::Terminal => self.term.text().trim().is_empty(),
        }
    }

    /// The kind of the head that decides what can be printed. The pick is authoritative: `prefer`
    /// sets it, and `Event::Connected` reconciles it with the head that actually came up. Only
    /// without a pick does the live link's name decide — auto-connect has no pick, and a name we
    /// cannot classify leaves the answer to the pick.
    fn active_kind(&self) -> Option<protocol::Kind> {
        self.preferred_kind.or_else(|| match &self.link {
            Link::Online(name) => protocol::kind_of(name),
            _ => None,
        })
    }

    /// True when the active head takes 112-dot labels, not 384-dot tickets. Every guard goes
    /// through here, so there is one answer to "is the printer we would print to a Label?".
    pub(crate) fn on_a_label_printer(&self) -> bool {
        self.active_kind() == Some(protocol::Kind::Label)
    }

    pub fn can_print(&self) -> bool {
        if self.printing.is_busy() || !matches!(self.link, Link::Online(_)) || self.composed.is_err() {
            return false;
        }
        if self.on_a_label_printer() {
            // A label printer takes the two jobs it has paper for: a picture, and one of its own
            // label themes typed on the Text tab. A pocket theme is still refused.
            return match self.mode {
                Mode::Image => self.source.is_some(),
                Mode::Text => self.theme.target() == render::Target::Label,
                Mode::Codes | Mode::Terminal => false,
            };
        }
        let empty_unprintable = match self.mode {
            Mode::Text => self.text.display().0.trim().is_empty() && !self.theme.body_optional(),
            Mode::Image => self.source.is_none(),
            Mode::Codes => self.code_text.display().0.trim().is_empty(),
            Mode::Terminal => self.term.text().trim().is_empty(),
        };
        !empty_unprintable
    }

    pub fn send(&mut self, cmd: Cmd) -> bool {
        if self.review_mode {
            // No worker exists in `--review`, but refuse even a hand-built Cmd here: every path
            // to the radio (jobs, scans, connects, queries) goes through this one gate.
            self.error = Some("Review mode: printing and Bluetooth are disabled.".into());
            self.status = REVIEW_STATUS.into();
            return false;
        }
        match &self.cmd {
            Some(tx) if tx.send(cmd).is_ok() => true,
            _ => {
                self.error = Some("The Bluetooth worker is not running.".into());
                false
            }
        }
    }

    /// Send one Connect. Every path to the radio goes through `send`, so `--review` still refuses
    /// it; `None` asks the worker to take the first printer of its scan.
    fn send_connect(&mut self, wanted: Option<String>) {
        self.error = None;
        self.user_disconnected = false;
        self.last_attempt = Some(Instant::now());
        self.status = voice::connecting(self.next_seed()).into();
        // Only show "Connecting…" when the command actually reached a worker. A refused send
        // (notably in `--review`, where there is no worker) would otherwise leave the pill stuck.
        if self.send(Cmd::Connect(wanted)) {
            self.link = Link::Connecting;
        } else {
            self.link = Link::Offline;
        }
    }

    /// The user pressed Connect. With no remembered target there is nothing to reconnect to: the
    /// ticker does that first scan on its own, so say what to do instead and send nothing.
    pub fn connect(&mut self) {
        self.auto_attempt = false;
        let Some(preferred) = self.preferred.clone() else {
            self.link = Link::Offline;
            self.status = "Choose a printer".into();
            self.touch();
            return;
        };
        self.send_connect(Some(preferred));
        // Pressing Connect (or picking the printer, which ends here) is user activity, even
        // when the theme picks above had nothing to change and so stamped nothing themselves.
        self.touch();
    }

    pub fn disconnect(&mut self) {
        self.user_disconnected = true;
        self.send(Cmd::Disconnect);
    }

    /// Ask the printer again for its battery and status.
    pub fn refresh_info(&mut self) {
        self.send(Cmd::Refresh);
    }

    /// Scan for printers without touching the current link. The Scan button is user activity;
    /// the startup chooser's automatic first scan is not (see `scan_printers_stamped`).
    pub fn scan_printers(&mut self) {
        self.scan_printers_stamped(true);
    }

    /// `scan_printers`, stamped as activity only when `user` says so: automatic scans (the
    /// startup chooser) must redraw without restarting the idle clock — see [`App::touch_auto`].
    fn scan_printers_stamped(&mut self, user: bool) {
        self.status = "Looking for printers…".into();
        // The scan flag is ours, but only a worker can clear it (on Discovered/Error). If the send
        // is refused there is no worker to do that, so don't leave "Scanning…" up forever.
        self.scanning = self.send(Cmd::Scan);
        if user {
            self.touch();
        } else {
            self.touch_auto();
        }
    }

    /// Remember the printers found by the last discovery. Nothing reads this yet.
    pub fn set_discovered(&mut self, list: Vec<PrinterInfo>) {
        self.discovered = list;
    }

    /// The user picked a printer: remember it and connect to it. The kind travels with the name,
    /// so a picked Label printer is refused at print time instead of being sent to.
    pub fn prefer(&mut self, id: &str, kind: protocol::Kind) {
        self.preferred = Some(id.into());
        self.preferred_kind = Some(kind);
        match kind {
            protocol::Kind::Label => self.pick_label_theme(true),
            // Going back to a pocket printer: its head is 384 dots wide and would draw a 112-dot
            // label theme as a sliver in the left corner. Back to a plain ticket.
            protocol::Kind::Pocket => self.drop_label_theme(true),
        }
        self.connect();
    }

    /// The label printer's paper is a 14 × 30 mm tag: a pocket theme has nothing to draw on it, so
    /// `compose` would leave a blank label under the user's eyes. Reach for a label theme, but
    /// never take away one the user already chose.
    /// `user` stamps the redraw as activity (the user picked the printer); an automatic
    /// connect does not — see [`App::touch_auto`].
    fn pick_label_theme(&mut self, user: bool) {
        if self.theme.target() == render::Target::Label {
            return;
        }
        self.set_theme_stamped(Theme::LabelAddress, user);
        if user {
            self.touch();
        } else {
            self.touch_auto();
        }
    }

    /// The other way round: on a 384-dot pocket head a label theme is a sliver. Leave it for
    /// Plain, which keeps whatever the user typed, but never take away a pocket theme already
    /// chosen (this runs on every connect to a pocket printer).
    fn drop_label_theme(&mut self, user: bool) {
        if self.theme.target() != render::Target::Label {
            return;
        }
        self.set_theme_stamped(Theme::Plain, user);
        if user {
            self.touch();
        } else {
            self.touch_auto();
        }
    }

    /// The first thing the app does without a chosen printer: open the drawer on the Printer
    /// space and look for devices. With auto-connect on (the default) the first scan then goes
    /// and the worker picks the printer it finds.
    pub fn startup_chooser(&mut self) {
        self.drawer_open = true;
        self.drawer_space = DrawerSpace::Printer;
        // Automatic first scan: redraw without stamping user activity.
        self.scan_printers_stamped(false);
    }

    /// The only path from an App setter to `settings.txt`. In review mode the click still changes
    /// the in-memory state the setters set just before calling here — palette, effects, switches —
    /// so the window repaints, but nothing is written to disk. `settings.rs` repeats the guard for
    /// callers outside `App`; this one keeps the whole review flow testable without a window.
    fn persist(&self, f: impl FnOnce(&mut settings::Settings)) {
        if self.review_mode {
            return;
        }
        settings::update(f);
    }

    /// `error` drives both the footer line and the ghost's error banner. A bubble press clears it
    /// (see `ui::ghost`); in review mode that must not hide the "REVIEW" banner. A genuine error
    /// written after startup is left alone.
    pub fn reaffirm_review_banner(&mut self) {
        if !self.review_mode {
            return;
        }
        self.status = REVIEW_STATUS.into();
        if self.error.is_none() {
            self.error = Some(REVIEW_STATUS.into());
        }
    }

    /// Blank paper below the ticket, in millimetres: kept between runs, like the palette.
    pub fn set_space_after(&mut self, mm: u8) {
        self.space_after = mm.min(render::MAX_SPACE_MM);
        self.persist(|s| s.space_after = self.space_after);
        self.touch();
    }

    /// Called every frame: start the first connection and try again after a drop or a miss.
    /// Returns when to look again. Without a remembered target the worker picks the first printer
    /// of its scan; once one has come up, `preferred` holds its name and every retry goes back to
    /// that same head, until the user picks another one with `prefer`.
    pub fn tick_connection(&mut self, now: Instant) -> Option<std::time::Duration> {
        const RETRY: std::time::Duration = std::time::Duration::from_secs(12);
        if !self.auto_connect
            || self.user_disconnected
            || self.link != Link::Offline
            || self.cmd.is_none()
        {
            // Nothing to do: auto-connect off, the user pressed Disconnect, or a link is already
            // up (connecting, online, or printing rides on an online link).
            return None;
        }
        match self.last_attempt {
            Some(t) if now.duration_since(t) < RETRY => Some(RETRY - now.duration_since(t)),
            _ => {
                self.auto_attempt = true;
                // No target yet: the worker takes the first printer it finds, Label included.
                // Otherwise retry the head that came up — never silently switch device.
                let wanted = self.preferred.clone();
                self.send_connect(wanted);
                // The scan takes a while; look again once it has had time to end.
                Some(RETRY)
            }
        }
    }

    pub fn density_level(&self) -> Density {
        [Density::Light, Density::Medium, Density::Dark][self.density.min(2)]
    }

    /// Cmd/Ctrl+`c` without Shift or Alt, the chord shape every editor shortcut shares with
    /// Print: Rune sends a character typed with Cmd (Ctrl off macOS) held as `Key::Command`,
    /// letters in either case. A plain `Key::Text` never matches, so typing keeps its keys.
    fn is_command_chord(e: &KeyEvent, c: char) -> bool {
        let hit = e.is_command(c) || matches!(&e.key, rune::Key::Command(k) if k.eq_ignore_ascii_case(&c));
        hit && !e.mods.shift && !e.mods.alt
    }

    /// Ctrl+P (Cmd+P on a Mac) is the Print button, wherever the focus is.
    pub fn is_print_shortcut(e: &KeyEvent) -> bool {
        App::is_command_chord(e, 'p')
    }

    /// The shortcut as the button shows it.
    pub fn print_shortcut_label() -> &'static str {
        if cfg!(target_os = "macos") { "⌘P" } else { "Ctrl+P" }
    }

    /// Ctrl/Cmd+B toggles the library drawer.
    pub fn is_drawer_shortcut(e: &KeyEvent) -> bool {
        App::is_command_chord(e, 'b')
    }

    /// Ctrl/Cmd+K and Ctrl/Cmd+F both find a theme (`open_theme_search`).
    pub fn is_theme_search_shortcut(e: &KeyEvent) -> bool {
        App::is_command_chord(e, 'k') || App::is_command_chord(e, 'f')
    }

    /// The mode a Ctrl/Cmd+1..4 chord asks for, if the press is one. The logical half is
    /// Rune's `Key::Command('1'..'4')` (the QWERTY digit row under Cmd/Ctrl). The physical
    /// half is for layouts like AZERTY, whose digit row types symbols unshifted: Ctrl+& there
    /// arrives as `Key::Command('&')`, so only where the key sits (`Tx::physical_key`, the
    /// handler's) still says Digit1. Shift is allowed on the physical half — an AZERTY digit
    /// needs Shift to type at all — but not Alt (AltGr types real characters on Win/Linux)
    /// and never without Cmd/Ctrl: plain digits stay typing.
    pub fn mode_shortcut(e: &KeyEvent, physical: Option<PhysicalKeyCode>) -> Option<Mode> {
        for (d, mode) in [('1', Mode::Text), ('2', Mode::Image), ('3', Mode::Codes), ('4', Mode::Terminal)] {
            if App::is_command_chord(e, d) {
                return Some(mode);
            }
        }
        if (e.mods.cmd || e.mods.ctrl) && !e.mods.alt {
            return match physical {
                Some(PhysicalKeyCode::Digit1) => Some(Mode::Text),
                Some(PhysicalKeyCode::Digit2) => Some(Mode::Image),
                Some(PhysicalKeyCode::Digit3) => Some(Mode::Codes),
                Some(PhysicalKeyCode::Digit4) => Some(Mode::Terminal),
                _ => None,
            };
        }
        None
    }

    /// One Escape press puts one layer away, in strict priority: the ticket box being written
    /// on, then the open popover, then a non-blank gallery search, then the drawer. True when
    /// a layer closed. `key_shortcut`, the popover layer's own Escape handler in `ui/mod.rs`
    /// (which runs before the window handler) and the search box's key handler in
    /// `ui/library.rs` (which delegates its Escape straight here) all go through this, so the
    /// order holds whatever has the focus. `print_key` keeps its own editing check ahead of
    /// delegating — layer 1 again, by its own path. The search layer is trim-based, like the
    /// gallery filter that trims the query: a whitespace-only query filters nothing, so it is
    /// not a layer at all.
    pub fn escape_layer(&mut self) -> bool {
        if self.editing.is_some() {
            self.stop_editing();
        } else if self.active_popover.is_some() {
            self.close_popover();
        } else if !self.theme_search_text().trim().is_empty() {
            self.clear_theme_search();
        } else if self.drawer_open {
            self.close_drawer();
        } else {
            return false;
        }
        true
    }

    /// Ctrl/Cmd+K/F: the popover goes, any ticket box being written on stops, the Text tab
    /// comes up through `switch_mode` (the same recomposition a tab click does), and the
    /// drawer opens with the search box focused and its whole query selected. The focus and
    /// selection are set on the model, the way Rune's own focus tests do it: a `TextEdit`
    /// with `focused = true` is a focus request the runtime honours at the next commit (and
    /// syncs back to `false` when focus moves on or the field unmounts with the drawer), and
    /// `anchor`/`focus` are the byte offsets of the selection it renders and edits against.
    /// `Tx::select_all_text` cannot do this job: it drives Rune's read-only selectable-text
    /// selection, from which editable inputs are excluded, so it selects nothing here.
    pub fn open_theme_search(&mut self) {
        self.close_popover();
        self.stop_editing();
        if self.mode != Mode::Text {
            self.switch_mode(Mode::Text);
        }
        self.drawer_open = true;
        let len = self.theme_search.text.len();
        self.theme_search.anchor = 0;
        self.theme_search.focus = len;
        self.theme_search.focused = true;
        self.touch();
    }

    /// A key the app owns whatever has the focus: true when it was one (and has been dealt with).
    /// This is the text fields' path (`print_key`, which has no `Tx` to give): the physical
    /// half of Ctrl+1..4 simply cannot happen here.
    pub fn key_shortcut(&mut self, e: &KeyEvent) -> bool {
        self.key_shortcut_inner(e, None)
    }

    /// `key_shortcut` with the handler's `Tx`: the window's own `on_key` (main.rs), the one
    /// place that can see the physical key (AZERTY digits). The Tx stays for that alone now
    /// that the theme-search focus/selection is model-side (`open_theme_search`).
    pub fn key_shortcut_tx(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        self.key_shortcut_inner(e, Some(tx))
    }

    fn key_shortcut_inner(&mut self, e: &KeyEvent, tx: Option<&mut Tx>) -> bool {
        let physical = tx.as_ref().and_then(|tx| tx.physical_key());
        // Print first, as ever: Ctrl+P is the button's own key and no other chord may take it.
        if App::is_print_shortcut(e) {
            self.print();
            return true;
        }
        // Escape closes exactly one layer, topmost first (`escape_layer`): whatever has the
        // focus, a field handler ends up here too via print_key.
        if matches!(e.key, rune::Key::Escape) {
            return self.escape_layer();
        }
        if App::is_drawer_shortcut(e) {
            self.toggle_drawer();
            return true;
        }
        if App::is_theme_search_shortcut(e) {
            self.open_theme_search();
            return true;
        }
        if let Some(mode) = App::mode_shortcut(e, physical) {
            self.switch_mode(mode);
            return true;
        }
        false
    }

    /// Refuse a print that cannot run now, saying why where the banner shows it. True when the
    /// printer is ready to take a job.
    fn printer_ready(&mut self) -> bool {
        if self.printing.is_busy() {
            self.error = Some("The printer is busy with another job, try again in a few seconds.".into());
            return false;
        }
        if !matches!(self.link, Link::Online(_)) {
            self.error = Some("The printer is not connected: press Connect.".into());
            return false;
        }
        true
    }

    pub fn print(&mut self) {
        // Pressing Print is activity even when the job is refused: the ambient pause must not
        // freeze the very frame that shows the refusal (and making sure not to pause while a
        // job runs is `refresh_ambient_pause`'s busy guard).
        self.note_activity();
        if self.review_mode {
            // Before `press_at` and before the bitmap is composed: a review click must leave no
            // trace of a job, not even the button's shockwave.
            self.error = Some("Review mode: printing is disabled.".into());
            self.status = REVIEW_STATUS.into();
            return;
        }
        self.error = None;
        if self.on_a_label_printer() && self.mode != Mode::Image && !(self.mode == Mode::Text && self.theme.target() == render::Target::Label) {
            self.error = Some(voice::label_pictures_only().into());
            return;
        }
        self.press_at = Some(self.clock);
        let bitmap = match &self.composed {
            Ok(b) => b.clone(),
            Err(e) => {
                self.error = Some(e.clone());
                return;
            }
        };
        // An emptied text box is refused here, not by the renderer: the preview keeps showing the
        // theme's frame with a blank body. A silly form prints blank (it is meant to be filled in
        // by hand), and so does a theme that makes something of an empty box (a fortune, a boarding
        // pass): `body_optional` covers both. A label theme draws its own fields and ignores the
        // body, so its empty text box is no reason to refuse it. Plain has no frame, so it is
        // already refused above.
        if self.mode == Mode::Text
            && self.text.display().0.trim().is_empty()
            && !self.theme.body_optional()
            && !(self.on_a_label_printer() && self.theme.target() == render::Target::Label)
        {
            self.error = Some("nothing to print".into());
            return;
        }
        // The other tabs put a blank sheet on the stage when they have nothing to compose; the
        // refusal stays here, where it was when `compose` returned the error itself.
        if self.mode == Mode::Image && self.source.is_none() {
            self.error = Some("Choose a picture.".into());
            return;
        }
        if self.mode == Mode::Codes && self.code_text.display().0.trim().is_empty() {
            self.error = Some("nothing to encode".into());
            return;
        }
        if self.mode == Mode::Terminal && self.term.text().trim().is_empty() {
            self.error = Some("nothing to print".into());
            return;
        }
        // One guard for every entry point: the button, Ctrl+P and a theme dropped on the stage all
        // end up here, so none of them can queue a job while offline, connecting or already busy.
        if !self.printer_ready() {
            return;
        }
        if self.mode == Mode::Terminal {
            // Printing from the Terminal tab means "what has not been printed yet".
            if self.term.unprinted() == 0 {
                self.error = Some("Everything in the buffer is already printed.".into());
                return;
            }
            self.flush_terminal(protocol::TEAR_OFF_DOTS);
            return;
        }
        self.send_bitmap(&bitmap, clamp_copies(self.copies), protocol::TEAR_OFF_DOTS, self.space_after);
    }

    /// `feed` is the paper pushed out afterwards; live batches pass 0 so they join up.
    /// `space_after` is the blank paper below the ticket, in millimetres. It goes in after the
    /// blank edges are trimmed: `trimmed` takes exactly those trailing blank rows away, so a
    /// ticket padded before the trim would print without its space.
    pub(crate) fn send_bitmap(&mut self, bitmap: &Bitmap, copies: usize, feed: u8, space_after: u8) -> bool {
        if self.on_a_label_printer() {
            let job = protocol::label_job(bitmap, self.density_level());
            self.printing = Printing::Sending;
            self.status = "Printing…".into();
            let sent = self.send(Cmd::Print(job));
            if !sent {
                self.printing = Printing::Idle;
            }
            return sent;
        }
        // A finished ticket sheds its blank edges; live batches must join up, so they stay whole.
        let spaced;
        let bitmap = if feed > 0 {
            spaced = with_space_after(bitmap.trimmed(protocol::EDGE_DOTS), space_after);
            &spaced
        } else {
            bitmap
        };
        let mut job = Vec::new();
        for _ in 0..copies {
            job.extend(protocol::job_with_feed(bitmap, self.density_level(), feed));
        }
        self.send_job(job)
    }

    fn send_job(&mut self, job: Vec<Vec<u8>>) -> bool {
        // Defense in depth: no caller may put a job on a label printer, whatever the path.
        if self.on_a_label_printer() {
            return false;
        }
        self.printing = Printing::Sending;
        self.status = "Printing…".into();
        let sent = self.send(Cmd::Print(job));
        if !sent {
            self.printing = Printing::Idle;
        }
        sent
    }

    /// Print the terminal lines that have not been printed yet.
    pub fn flush_terminal(&mut self, feed: u8) {
        // A label printer speaks a protocol this app does not know: refuse before the lines are
        // rendered and sent to the head that cannot take them, and cut the debt they were about to
        // clear — `term.due` stays true while lines are pending, so the tick would refuse in place
        // of printing forever.
        if self.on_a_label_printer() {
            self.term.mark_printed();
            self.term.owes_feed = false;
            self.error = Some(voice::label_unprintable().into());
            return;
        }
        let text = self.term.pending_text();
        // A batch with feed 0 is one of several live batches: without its margin the
        // batches join up; a one-shot or the closing batch keeps its small margin.
        let opts = if feed == 0 { self.terminal_opts_tight() } else { self.terminal_opts() };
        // A live batch (feed 0) joins the next one: it leaves no blank paper of its own.
        let space_after = if feed == 0 { 0 } else { self.space_after };
        match render::text(&text, opts) {
            Ok(bitmap) => {
                if self.send_bitmap(&bitmap, 1, feed, space_after) {
                    self.term.mark_printed();
                    self.term.owes_feed = feed == 0;
                }
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Push the paper out by `dots` dots without printing anything (80 dots is about 10 mm).
    /// Same gates as a print: refused in review mode, while offline or busy, and on a label
    /// printer whose protocol this app does not speak. Returns whether the job was sent.
    pub fn feed(&mut self, dots: u8) -> bool {
        if self.review_mode {
            self.error = Some("Review mode: printing is disabled.".into());
            self.status = REVIEW_STATUS.into();
            return false;
        }
        if !self.printer_ready() {
            return false;
        }
        if self.on_a_label_printer() {
            self.error = Some(voice::label_unprintable().into());
            return false;
        }
        self.error = None;
        self.send_job(protocol::feed_only(dots))
    }

    /// Something arrived on the named pipe.
    pub fn handle_ipc(&mut self, msg: IpcMsg, now: Instant) {
        match msg {
            IpcMsg::Once { text, force, reply } => {
                let _ = reply.send(self.print_once(&text, force));
            }
            IpcMsg::Job { job, force, reply } => {
                let _ = reply.send(self.run_job(&job, force));
            }
            IpcMsg::Line(line) => {
                self.term.push(&line, now);
                // A streamed line is automatic (see `touch_auto`): a continuously printing live
                // terminal must not hold the foreground idle pause off forever.
                self.touch_auto();
            }
            IpcMsg::Live(on) => {
                self.term.live = on;
                self.status = if on { "Terminal connected".into() } else { "Terminal closed".into() };
            }
        }
    }

    /// One-shot printing for `cmd | tronic-print`. The answer goes back to the command line.
    fn print_once(&mut self, text: &str, force: bool) -> String {
        if !matches!(self.link, Link::Online(_)) {
            return "ERR the printer is not connected: press Connect in Tronic Printer".into();
        }
        if self.printing.is_busy() {
            return "ERR the printer is busy".into();
        }
        // A label printer speaks a protocol this app does not know: refuse before the text is even
        // rendered into a raster the head cannot take.
        if self.on_a_label_printer() {
            return format!("ERR {}", voice::label_unprintable());
        }
        let bitmap = match render::text(&crate::ansi::clean(text), self.terminal_opts()) {
            Ok(b) => b,
            Err(e) => return format!("ERR {e}"),
        };
        let cm = render::length_cm(&bitmap);
        if cm > MAX_CM && !force {
            return format!("ERR that is {cm:.0} cm of paper; add --force if you mean it");
        }
        if self.send_bitmap(&bitmap, 1, protocol::TEAR_OFF_DOTS, self.space_after) { format!("OK {cm:.1} cm") } else { "ERR cannot reach the printer".into() }
    }

    /// Called every frame: print live terminal output once it is due. Returns when to look again.
    pub fn tick_terminal(&mut self, now: Instant) -> Option<std::time::Duration> {
        if !matches!(self.link, Link::Online(_)) {
            return None;
        }
        // A label printer never takes a job, not even the feed that closes a live batch: cut the
        // debt and stop the tick, so nothing is sent and no loop is re-armed.
        if self.on_a_label_printer() {
            self.term.owes_feed = false;
            return None;
        }
        let soon = Some(term::IDLE / 3);
        if self.term.unprinted() == 0 {
            // The stream ended and its last batch left no gap: push the paper out once.
            if self.term.owes_feed && !self.term.live {
                if self.printing.is_busy() {
                    return soon;
                }
                // Keep the debt until the worker really took the job, or a dying link would
                // leave the paper sticking out of the printer.
                if self.send_job(protocol::feed_only(protocol::TEAR_OFF_DOTS)) {
                    self.term.owes_feed = false;
                }
            }
            return None;
        }
        if !self.term.auto {
            return None;
        }
        if self.printing.is_busy() {
            return soon;
        }
        if self.term.due(now) {
            // While a stream runs the batches join up; a lone buffer gets its tear-off space.
            self.flush_terminal(if self.term.live { 0 } else { protocol::TEAR_OFF_DOTS });
            return soon;
        }
        soon
    }

    pub fn choose_picture(&mut self, path: PathBuf) {
        match render::load_picture(&path) {
            Ok(src) => {
                self.source = Some(src);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
        self.touch();
    }

    /// Show a picture copied to the clipboard, ready to print like one picked from the gallery.
    /// The bytes are untrusted: a bad image only reports an error and leaves the old picture alone,
    /// and an oversized decode is shrunk before it becomes a `Source`.
    pub fn paste_picture(&mut self, png: &[u8]) {
        let decoded = match image::load_from_memory(png) {
            Ok(image) => image,
            Err(e) => {
                self.error = Some(format!("That is not a picture I can print: {e}"));
                self.touch();
                return;
            }
        };
        let (w, h) = (decoded.width(), decoded.height());
        if w == 0 || h == 0 {
            self.error = Some("That picture is empty.".into());
            self.touch();
            return;
        }
        let picture = if w > MAX_PASTE_DIM || h > MAX_PASTE_DIM {
            decoded.thumbnail(MAX_PASTE_DIM, MAX_PASTE_DIM)
        } else {
            decoded
        };
        self.source = Some(render::Source::from_image("Clipboard", picture));
        self.mode = Mode::Image;
        self.error = None;
        self.touch();
    }

    /// One event from the Bluetooth worker. These are automatic sources, so they redraw
    /// (`touch_auto`) and never stamp user activity — with one exception class: the printing
    /// machine's own steps (`Progress`, `PrintDone`, and a loss or error that ends a running
    /// job) stamp like a print press, because while a job runs the busy guard holds the
    /// pause off anyway, and stamping at its end starts the idle grace from the job's end
    /// instead of freezing its done/failed feedback the moment it lands. Discovery is the
    /// case that matters most: the auto-connect retry cycles a scan faster than
    /// `FX_IDLE_PAUSE`, so stamping there would hold the pause off forever.
    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Status(s) => {
                self.status = s;
                self.touch_auto();
            }
            Event::Discovered(list) => {
                self.scanning = false;
                self.set_discovered(list);
                self.touch_auto();
            }
            Event::Connected(name, rssi) => {
                let kind = protocol::kind_of(&name);
                self.status = match rssi {
                    Some(r) => format!("Connected to {name} ({r} dBm)"),
                    None => format!("Connected to {name}"),
                };
                self.rssi = rssi;
                // The head that came up is the target to retry if it drops, even when the worker
                // picked it for us. An explicit `prefer` later overwrites it.
                self.preferred = Some(name.clone());
                self.auto_attempt = false;
                self.link = Link::Online(name);
                // The head that came up is the truth: reconcile the pick with it, so a stale Label
                // cannot make a connected Pocket refuse pocket jobs (or the other way round).
                if let Some(kind) = kind {
                    self.preferred_kind = Some(kind);
                }
                // Arriving on a label printer with a pocket theme would show a blank tag: take one
                // of its own, unless the user already picked one (or the pick said Label already).
                if kind == Some(protocol::Kind::Label) {
                    self.pick_label_theme(false);
                } else if kind == Some(protocol::Kind::Pocket) {
                    // And back on the pocket head a label theme would print 112 dots on 384.
                    self.drop_label_theme(false);
                }
                // A fresh link starts clean: a print that died with the old link must not latch
                // the machine. `Done` stays, the effects still read its stamp.
                if matches!(self.printing, Printing::Failed { .. }) {
                    self.printing = Printing::Idle;
                }
            }
            Event::Disconnected => {
                self.link = Link::Offline;
                self.battery = None;
                self.info = DeviceInfo::default();
                self.rssi = None;
                // A job in flight dies with the link; a finished one keeps its effects. A loss
                // that ends a running job stamps like a print press (see the doc above), so the
                // failed feedback plays out instead of freezing with the idle pause that the
                // long job outlasted; a disconnect at idle stamps nothing.
                if self.printing.is_busy() {
                    self.printing = Printing::Failed { at: self.clock };
                    self.note_activity();
                }
                self.status = voice::offline().into();
                // Start the retry clock now, so a lost link is picked up again soon.
                self.last_attempt = Some(Instant::now());
            }
            Event::Battery(b) => self.battery = Some(b),
            Event::Info(info) => {
                if info.battery.is_some() {
                    self.battery = info.battery;
                }
                self.info = info;
            }
            Event::Progress(p) => {
                self.printing = Printing::Running { progress: p };
                self.status = voice::printing(p).into();
                // The job's own steps stamp like a print press (see the doc above): the busy
                // guard holds the pause off while it runs, and stamping here keeps the idle
                // grace measured from the job's steps — above all from its end below.
                self.note_activity();
            }
            Event::PrintDone => {
                self.printing = Printing::Done { at: self.clock };
                self.status = voice::done(self.next_seed()).into();
                // Stamp the completion, so a job longer than `FX_IDLE_PAUSE` does not freeze
                // its own done feedback (flames, smoke, sparkles) in the very poll that lands it.
                self.note_activity();
            }
            Event::Error(e) => {
                self.scanning = false;
                // Only a print that was running ends here: an error while idle belongs to the link
                // (a scan that found nothing) and must not leave the Print button locked. An error
                // that ends a running job stamps like a print press, so its failed feedback (the
                // shake) plays out; an idle link error stamps nothing.
                if self.printing.is_busy() {
                    self.printing = Printing::Failed { at: self.clock };
                    self.note_activity();
                }
                if self.link == Link::Connecting {
                    self.link = Link::Offline;
                    self.last_attempt = Some(Instant::now());
                }
                // Nobody answered an automatic scan (printer off, out of range): that is not a
                // failure worth a bubble, just stay Offline and look again after the retry pause.
                // Everything else — Bluetooth down, a refused pick, a failed print — stays visible.
                let quiet_miss = self.auto_attempt && e.to_lowercase().contains("not found");
                self.auto_attempt = false;
                if quiet_miss {
                    self.status = voice::offline().into();
                } else {
                    self.error_at = Some(self.clock);
                    self.error = Some(e);
                }
            }
        }
    }

    // ---- effects and fun

    /// A fresh number for picking a line of microcopy.
    pub fn next_seed(&mut self) -> u64 {
        self.seed = voice::mix(self.seed, self.clock.to_bits());
        self.seed
    }

    /// Wear another colour palette, now and for the next runs.
    pub fn set_palette(&mut self, id: crate::style::PaletteId) {
        self.palette = id;
        crate::style::set_palette(id);
        // The native title bar is painted by Windows, not by Rune: tell it the new colours now,
        // or it would keep the ones it got at startup until the next run.
        #[cfg(windows)]
        crate::chrome::repaint();
        self.persist(|s| s.palette = id.id().to_string());
        self.touch();
    }

    pub fn set_effects(&mut self, on: bool) {
        self.set_effects_quiet(on);
        self.persist(|s| s.effects = Some(on));
    }

    /// The part of `set_effects` that does not touch the settings file, so the redraw contract can
    /// be tested without writing on the machine running the tests.
    fn set_effects_quiet(&mut self, on: bool) {
        self.fx_on = on;
        // The FX switch lives in the top bar, which only redraws when the app is dirty.
        self.touch();
    }

    /// Move the HTTP MCP endpoint to the port typed in the box, now and for the next runs.
    pub fn apply_mcp_port(&mut self) {
        let typed = self.mcp_port.display().0.trim().to_string();
        match typed.parse::<u16>() {
            Ok(port) if port >= 1024 => {
                crate::mcp_setup::set_http_port(port);
                self.persist(|s| s.port = Some(port));
                crate::mcp_http::rebind();
                self.status = format!("MCP endpoint moved to port {port}");
            }
            _ => self.status = "Pick a port between 1024 and 65535".into(),
        }
        // Pressing Apply is user activity, on the refused side too. (Typing in the box is
        // stamped by `note_text_input_activity`; this covers the press itself.)
        self.touch();
    }

    // ---- favorites

    pub fn is_fav_theme(&self, theme: Theme) -> bool {
        self.fav_themes.iter().any(|id| id == theme.id())
    }

    /// Star or unstar a theme, and remember it.
    pub fn toggle_fav_theme(&mut self, theme: Theme) {
        let id = theme.id();
        match self.fav_themes.iter().position(|t| t == id) {
            Some(i) => {
                self.fav_themes.remove(i);
            }
            None => self.fav_themes.push(id.to_string()),
        }
        let favs = self.fav_themes.clone();
        self.persist(|s| s.fav_themes = favs);
        self.touch();
    }

    /// The starred themes that exist right now (a deleted custom theme just drops out), in the
    /// order they were starred.
    pub fn favorite_themes(&self) -> Vec<Theme> {
        self.fav_themes.iter().filter_map(|id| Theme::from_id(id)).collect()
    }

    /// Star or unstar a picture, and remember it.
    pub fn toggle_fav_picture(&mut self, path: PathBuf) {
        self.gallery.toggle_favorite(path);
        let favs = self.gallery.favorites.clone();
        self.persist(|s| s.fav_pictures = favs);
        self.make_thumbs();
        self.touch();
    }

    // ---- the picture gallery

    pub fn set_gallery_dir(&mut self, dir: PathBuf) {
        self.persist(|s| s.gallery = Some(dir.clone()));
        self.gallery.set_dir(dir);
        self.error = None;
        self.touch();
    }

    /// Open a sub-folder of the gallery root (a path relative to it): the gallery then
    /// shows that folder's own pictures. Thumbnails are made now, because an older
    /// nested picture may sit past the newest-first limit of the whole-root view and
    /// have no thumbnail yet. Browsing only: the saved root does not change.
    pub fn enter_gallery_folder(&mut self, folder: PathBuf) {
        self.gallery.enter_folder(folder);
        self.make_thumbs();
        self.touch();
    }

    /// Go back up one gallery folder, toward the whole-root view (see
    /// [`Gallery::leave_folder`]).
    pub fn leave_gallery_folder(&mut self) {
        self.gallery.leave_folder();
        self.make_thumbs();
        self.touch();
    }

    pub fn set_auto_print(&mut self, on: bool) {
        // The watched folder is the one path that prints without a Print press. In review mode it
        // stays off however many times the switch is clicked.
        let on = on && !self.review_mode;
        self.gallery.auto = on;
        self.gallery.auto_printed = 0;
        if on {
            // Re-prime the watcher: the next look only notes what is already there. While the
            // watcher was off and the gallery off screen the folder was not walked, so a
            // picture dropped in meanwhile must count as pre-existing, never as an arrival
            // the watcher may print (the anti-reprint rule the first look always honoured).
            self.gallery.watch.reset();
        }
        if !on {
            self.gallery.queue.clear();
        }
        self.persist(|s| s.auto_print = on);
        // The switch and its "Watching" line live in the drawer, which only redraws when dirty.
        self.touch();
    }

    /// How many pictures get a thumbnail. Decoding hundreds of big JPEGs into GPU textures is
    /// expensive, so the saved value is capped (the folder itself still keeps 500 names).
    pub fn set_gallery_limit(&mut self, n: usize) {
        let n = n.min(settings::MAX_GALLERY_LIMIT);
        self.gallery_limit = n;
        self.gallery.limit = n;
        self.persist(|s| s.gallery_limit = n);
        // A bigger limit means more pictures need a thumbnail; a smaller one drops the rest on
        // the next rescan.
        self.make_thumbs();
        self.touch();
    }

    /// Group thumbnails by day and month, or put them all in one "Newest" list.
    pub fn set_group_by_date(&mut self, on: bool) {
        self.group_by_date = on;
        self.gallery.group_by_date = on;
        self.persist(|s| s.group_by_date = on);
        self.touch();
    }

    /// A thumbnail was clicked: show that picture, ready to print.
    pub fn pick_from_gallery(&mut self, path: PathBuf) {
        self.mode = Mode::Image;
        self.gallery.selected = Some(path.clone());
        self.choose_picture(path);
    }

    /// Pictures dropped on the window are shown in the Image tab, ready to print: a drop never
    /// prints by itself. Only the watched folder (with "Print new pictures automatically") does.
    pub fn drop_files(&mut self, files: &[PathBuf]) {
        let pictures: Vec<PathBuf> = files.iter().filter(|f| gallery::is_image(f)).cloned().collect();
        if pictures.is_empty() {
            self.error = Some("That is not a picture I can print (png, jpg, bmp, gif or webp).".into());
            return;
        }
        let count = pictures.len();
        self.pick_from_gallery(pictures[0].clone());
        self.status = if count == 1 {
            "Ready: press Print (Ctrl+P) when it looks right.".into()
        } else {
            format!("{count} pictures dropped; showing the first. Press Print (Ctrl+P) when it looks right.")
        };
    }

    // ---- dragging a gallery picture onto the printer

    /// A press on a thumbnail starts a gesture: a short one is a click, a long one a drag.
    pub fn drag_start(&mut self, path: PathBuf) {
        self.drag = Some(ThumbDrag { path, theme: None, travel: 0.0 });
    }

    /// A press on a theme tile: a click picks the theme, a pull toward the printer prints with it.
    pub fn theme_drag_start(&mut self, theme: Theme) {
        self.drag = Some(ThumbDrag { path: PathBuf::new(), theme: Some(theme), travel: 0.0 });
    }

    pub fn drag_move(&mut self, dx: f32, dy: f32) {
        if let Some(d) = &mut self.drag {
            d.travel = dx.hypot(dy);
        }
    }

    /// The thumbnail was let go. A click picks the picture; a drag released over the preview
    /// (where the printer is) shows it there, ready to print; anywhere else, or cancelled, it does
    /// nothing. Dropping never prints by itself.
    pub fn drag_end(&mut self, cancelled: bool) {
        let Some(d) = self.drag.take() else { return };
        let over = std::mem::take(&mut self.over_stage);
        self.pointer = None;
        if cancelled {
            return;
        }
        if let Some(theme) = d.theme {
            if d.travel < DRAG_MIN {
                self.set_theme(theme);
            } else if over {
                // Let go over the printer: your text, dressed in that theme, prints now.
                self.mode = Mode::Text;
                self.set_theme(theme);
                self.refresh();
                self.print();
            }
            return;
        }
        if d.travel < DRAG_MIN || over {
            self.pick_from_gallery(d.path);
            if over {
                self.status = "Ready: press Print (Ctrl+P) when it looks right.".into();
            }
        }
    }

    /// Draw a small picture of every vendored pictogram, once. It goes through the same RGBA path
    /// as the theme thumbnails, so a snapshot (headless) waits for the decode and shows the icons
    /// on its first frame. Called from [`App::make_theme_thumbs`], which runs at startup and on the
    /// first live frames.
    pub fn make_icon_thumbs(&mut self) {
        if !self.icon_thumbs.is_empty() {
            return;
        }
        let Some(cache) = &self.images else { return };
        for &(name, _) in render::svg::ICONS {
            let Ok(bitmap) = render::svg::icon_bitmap(name, 48) else { continue };
            let (w, h, rgba) = render::icon_rgba(&bitmap);
            let image = cache.rgba(w, h, rgba);
            if rune::is_headless() {
                let _ = image.wait();
            }
            self.icon_thumbs.insert(name, image);
        }
    }

    /// Shrink a theme thumbnail to fit the gallery tile at twice its drawn size, never
    /// upscaling: the tile box is 92×118 pt (`ui/library.rs`), so 192×236 px covers it at
    /// hidpi and on the 80 pt drag ghost. `thumb_rgba` halves the 384-wide ticket to 192 px
    /// across but keeps the ticket's full height, so a long sample kept hundreds of surplus
    /// rows — rows its tile could never show, since `pixels_fit(Fit)` height-limits a tall
    /// ticket to a sliver. Fitting the box (aspect preserved) cuts those to exactly the
    /// resolution the tile samples. A thumbnail already inside the box is returned untouched,
    /// byte for byte.
    ///
    /// The shrink averages in linear light with an area-weighted box filter, mirroring Rune's
    /// mip `downsample` (its odd-size path): premultiplied linear-light sums over each
    /// destination pixel's source rect, weights = overlap areas, then back to sRGB bytes
    /// capped by the quantized alpha. That is the averaging the tile used to sample from a
    /// mip; averaging raw sRGB bytes instead would render mixed paper/ink areas far darker
    /// (a 50% mix is sRGB 188 in linear light, 128 as a byte average).
    ///
    /// What this saves is the decoded mip chain the retained `Image` handle carries (Rune
    /// builds the whole chain from this buffer, ~1.33x the top level) plus the buffer itself.
    /// It does not shrink the atlas: atlas pages are fixed 1024×1024 allocations, and
    /// `place()` already selected a ~drawn-size mip before this fit (a few dozen by a few
    /// hundred pixels for a tall thumb at tile size), so atlas CPU/GPU memory is essentially
    /// unchanged either way.
    fn fit_thumb_rgba(w: u32, h: u32, rgba: Vec<u8>) -> (u32, u32, Vec<u8>) {
        const MAX_W: u32 = 192;
        const MAX_H: u32 = 236;
        if w <= MAX_W && h <= MAX_H {
            return (w, h, rgba);
        }
        // sRGB byte -> linear light table, the standard piecewise transfer Rune's mip chain
        // uses (`srgb_decode`), so no powf runs per pixel.
        let decode: [f32; 256] = std::array::from_fn(|i| {
            let c = i as f32 / 255.0;
            if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        });
        // Premultiplied linear value -> sRGB byte, capped by the quantized alpha, nearest
        // byte (`srgb_encode` then round): the inverse of the decode table above.
        let encode = |v: f32, a: u8| -> u8 {
            let v = v.clamp(0.0, a as f32 / 255.0);
            let s = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
            (s.clamp(0.0, 1.0) * 255.0).round() as u8
        };
        let scale = (MAX_W as f32 / w as f32).min(MAX_H as f32 / h as f32);
        let (nw, nh) = (
            ((w as f32 * scale).round() as u32).clamp(1, MAX_W),
            ((h as f32 * scale).round() as u32).clamp(1, MAX_H),
        );
        let mut out = Vec::with_capacity(nw as usize * nh as usize * 4);
        for dy in 0..nh {
            let (y0, y1) = (dy as f32 * h as f32 / nh as f32, (dy + 1) as f32 * h as f32 / nh as f32);
            for dx in 0..nw {
                let (x0, x1) = (dx as f32 * w as f32 / nw as f32, (dx + 1) as f32 * w as f32 / nw as f32);
                let mut sum = [0.0f32; 4];
                for sy in y0.floor() as u32..(y1.ceil() as u32).min(h) {
                    let wy = ((sy + 1) as f32).min(y1) - (sy as f32).max(y0);
                    for sx in x0.floor() as u32..(x1.ceil() as u32).min(w) {
                        let wx = ((sx + 1) as f32).min(x1) - (sx as f32).max(x0);
                        let weight = wx * wy;
                        let i = ((sy * w + sx) * 4) as usize;
                        let a = rgba[i + 3] as f32 / 255.0;
                        for c in 0..3 {
                            sum[c] += decode[rgba[i + c] as usize] * a * weight;
                        }
                        sum[3] += a * weight;
                    }
                }
                let avg = sum.map(|v| v / ((x1 - x0) * (y1 - y0)));
                let a = (avg[3].clamp(0.0, 1.0) * 255.0).round() as u8;
                out.extend([encode(avg[0], a), encode(avg[1], a), encode(avg[2], a), a]);
            }
        }
        (nw, nh, out)
    }

    /// Draw the next theme that has no small picture yet (all of them when `all`). True while
    /// some are still missing.
    pub fn make_theme_thumbs(&mut self, all: bool) -> bool {
        self.make_icon_thumbs();
        let Some(cache) = &self.images else { return false };
        for theme in Theme::all() {
            if self.theme_thumbs.contains_key(&theme) || self.theme_bad.contains(&theme) {
                continue;
            }
            let opts = TextOpts { px: 56.0, align: render::Align::Center, ..TextOpts::default() };
            let Ok(bitmap) = render::themed(theme, theme.sample(), &render::Fields::new(), opts) else {
                self.theme_bad.insert(theme);
                continue;
            };
            let (w, h, rgba) = render::thumb_rgba(&bitmap);
            let (w, h, rgba) = Self::fit_thumb_rgba(w, h, rgba);
            let image = cache.rgba(w, h, rgba);
            if rune::is_headless() {
                let _ = image.wait();
            }
            self.theme_thumbs.insert(theme, image);
            if !all {
                break;
            }
        }
        self.thumbs_missing()
    }

    fn thumbs_missing(&self) -> bool {
        Theme::all().iter().any(|t| !self.theme_thumbs.contains_key(t) && !self.theme_bad.contains(t))
    }

    /// Called every frame: the gallery's small pictures appear one by one, so the window opens at
    /// once. Returns when to draw the next.
    pub fn tick_theme_thumbs(&mut self) -> Option<std::time::Duration> {
        if !self.thumbs_missing() {
            return None;
        }
        let more = self.make_theme_thumbs(false);
        // No `touch()`: the new thumbnail only needs a view rebuild, not a full ticket re-render.
        more.then_some(std::time::Duration::from_millis(30))
    }

    /// Read the themes folder again: new files appear, deleted ones go, edited ones change. The
    /// picked theme stays picked if it is still there.
    pub fn reload_themes(&mut self) {
        let Some(dir) = render::custom::dir() else { return };
        let _ = std::fs::create_dir_all(&dir);
        let picked = self.theme.id();
        let was_custom = matches!(self.theme, Theme::Custom(_));
        self.theme_sig = render::custom::signature(&dir);
        self.theme_report = render::custom::load_dir(&dir);
        self.theme_thumbs.retain(|t, _| !matches!(t, Theme::Custom(_)));
        self.theme_bad.retain(|t| !matches!(t, Theme::Custom(_)));
        if matches!(self.drag.as_ref().and_then(|d| d.theme), Some(Theme::Custom(_))) {
            self.drag = None;
        }
        if was_custom {
            let back = Theme::from_id(picked).unwrap_or(Theme::Plain);
            self.theme = back;
            if back == Theme::Plain {
                // Automatic (this runs from the folder watcher): redraw without stamping user
                // activity, like the automatic label-theme picks on connect.
                self.set_theme_stamped(Theme::Plain, false);
            }
        }
        // The folder watcher (and startup) drive this: automatic, so redraw without stamping
        // activity. The manual Reload button goes through here too and likewise redraws
        // without restarting the idle clock.
        self.touch_auto();
    }

    /// Show the themes folder in the file manager.
    pub fn open_themes_folder(&mut self) {
        let Some(dir) = render::custom::dir() else { return };
        let _ = std::fs::create_dir_all(&dir);
        if let Err(e) = crate::update::open_folder(&dir) {
            self.error = Some(format!("Could not open {}: {e}", dir.display()));
            self.touch();
        }
    }

    /// Called every frame: once in a while, look at the themes folder and reload it if a file was
    /// added, removed or changed. Returns when to look again.
    pub fn tick_custom_themes(&mut self, now: Instant) -> Option<std::time::Duration> {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(2);
        let dir = render::custom::dir()?;
        if self.theme_checked.is_some_and(|at| now.duration_since(at) < EVERY) {
            return Some(EVERY);
        }
        self.theme_checked = Some(now);
        if render::custom::signature(&dir) != self.theme_sig {
            self.reload_themes();
        }
        Some(EVERY)
    }

    /// Whether the picture gallery is on screen right now (Image tab, drawer open,
    /// window active) - the same test `tick_gallery` has always used, computed fresh
    /// so direct callers of `make_thumbs` are judged on the state they are called in,
    /// not on what the last tick saw.
    fn gallery_on_screen(&self) -> bool {
        self.window_active && self.mode == Mode::Image && self.drawer_open
    }

    /// Queue thumbnails for every shown picture that has none yet, and move any
    /// already-finished decodes into place. Raster decoding itself happens on the
    /// gallery's background workers (Gallery::queue_thumbnail): opening a gallery of
    /// 240 large pictures must not freeze this thread for the sum of every decode.
    /// Until a result lands the tile simply has no picture, like a still-decoding
    /// Rune image before - never a full-size cache.file decode for a raster.
    ///
    /// A gallery that is not on screen retains no thumbnails (#399): the tick
    /// releases them on the way out (see `tick_gallery`), and nothing may queue new
    /// decodes for it while it is away, from here or any other caller. Coming back
    /// on screen rebuilds them through this same background path.
    fn make_thumbs(&mut self) {
        if !self.gallery_on_screen() || self.images.is_none() {
            return;
        }
        let paths: Vec<PathBuf> = self.gallery.shown().map(|e| e.path.clone()).collect();
        for path in paths {
            if !self.gallery.thumbs.contains_key(&path) {
                // False only if the workers could not spawn: the picture stays
                // thumb-less and the next call retries queueing it.
                let _ = self.gallery.queue_thumbnail(path);
            }
        }
        self.drain_gallery_thumbs();
        if rune::is_headless() {
            // A snapshot draws one frame: give the workers a bounded chance to finish
            // (a snapshot process may wait; a real window never does).
            let deadline = Instant::now() + Duration::from_secs(30);
            while self.gallery.has_pending_thumbs() && Instant::now() < deadline {
                self.drain_gallery_thumbs();
                if self.gallery.has_pending_thumbs() {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            self.drain_gallery_thumbs();
        }
    }

    /// Move every finished background thumbnail into gallery.thumbs, building the
    /// retained Rune image from the small RGBA (cache.rgba dedupes by content, so
    /// identical pictures share one image and a changed file gets a new thumb once
    /// its old entry is gone). A None result - SVG content, corrupt, unsupported -
    /// keeps the old Rune file path, placeholder behavior included; that path is
    /// only ever taken for pictures the raster helper already refused. Returns how
    /// many thumbnails landed. Without an image cache nothing is drained, so
    /// results stay buffered (and pending) until one exists.
    fn drain_gallery_thumbs(&mut self) -> usize {
        if self.images.is_none() {
            return 0;
        }
        let results = self.gallery.drain_thumbs();
        let mut inserted = 0;
        for (path, thumb) in results {
            let image = {
                let Some(cache) = &self.images else { break };
                match thumb {
                    Some((w, h, rgba)) => cache.rgba(w, h, rgba),
                    None => cache.file(&path, 108.0, 2.0),
                }
            };
            if rune::is_headless() {
                let _ = image.wait();
            }
            self.gallery.thumbs.entry(path).or_insert(image);
            inserted += 1;
        }
        inserted
    }

    /// Print the next waiting picture when the printer is free.
    fn drain_gallery_queue(&mut self) {
        // A label printer speaks a protocol this app does not know: never drain the gallery queue
        // onto one, picked or remembered by name. The pictures keep waiting for a Pocket.
        if self.on_a_label_printer() {
            return;
        }
        if !matches!(self.link, Link::Online(_)) || self.printing.is_busy() {
            return;
        }
        let Some(path) = self.gallery.queue.pop_front() else { return };
        match render::load_picture(&path) {
            Ok(src) => {
                let bitmap = render::picture(&src, self.pic_opts);
                self.status = format!("Printing {}", src.name);
                self.source = Some(src);
                self.gallery.selected = Some(path);
                self.gallery.auto_printed += 1;
                self.mode = Mode::Image;
                self.error = None;
                // Automatic (the watched folder queued this print; see `tick_gallery`): redraw
                // without stamping user activity. The job's own progress/completion stamps.
                self.touch_auto();
                self.send_bitmap(&bitmap, clamp_copies(self.copies), protocol::TEAR_OFF_DOTS, self.space_after);
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Called every frame: look at the gallery folder when there is a reason to, queue what
    /// arrived, print what is waiting. Returns when to look again.
    ///
    /// Looking is recursive and used to happen every `SCAN_EVERY` whatever the user was doing.
    /// Now the folder is walked only while the watcher is on (`gallery.auto`: it must notice
    /// arrivals, sub-folders included, wherever the user is) or while the gallery is on screen
    /// (Image tab, drawer open, window active). Off screen with the watcher off there is
    /// nothing to do: no walk, and `None` comes back so `poll` asks for no wake-up either —
    /// the folder is looked at again the moment the gallery comes back on screen (the
    /// `gallery_visible` edge below forces that look, however the user got there: tab, rail
    /// tile or drawer caret, direct flag writes included) or the folder path changes
    /// (`set_gallery_dir` forces its own first look). Rescans are metadata only — thumbnails
    /// are built for missing pictures only (`make_thumbs`), never redone for unchanged ones.
    /// Thumbnail decodes run on the gallery workers, never on this tick: finished
    /// results are drained at the top, and while any decode is pending the tick asks
    /// for a short 50 ms wake so results land promptly even when nothing else moves.
    ///
    /// Retention (#399): while the gallery is not on screen it holds no thumbnails.
    /// Every tick that finds it hidden releases them (`Gallery::release_thumbs`:
    /// retained handles, pending set and worker channels all go, in-flight results
    /// are discarded by generation) and nothing queues a decode from here — the
    /// watcher still walks the folder and queues arrivals to print, it just never
    /// decodes a picture nobody can see. The release runs on every hidden tick, not
    /// only on the leaving edge, so thumbnails made without a tick ever seeing the
    /// gallery visible are dropped too; once released it is a no-op. Coming back is
    /// the `gallery_visible` false-to-true edge: it forces the look above and also
    /// rebuilds thumbnails even when the folder did not change while away (a rescan
    /// then reports no change, and the released thumbs would otherwise stay missing).
    pub fn tick_gallery(&mut self, now: Instant) -> Option<std::time::Duration> {
        let visible = self.gallery_on_screen();
        if !visible {
            self.gallery.release_thumbs();
        }
        if self.gallery.dir.is_none() && self.gallery.queue.is_empty() {
            self.gallery_visible = visible;
            return None;
        }
        if visible && self.drain_gallery_thumbs() > 0 {
            self.touch_auto();
        }
        let watching = self.gallery.auto;
        let returned = visible && !self.gallery_visible;
        if returned {
            self.gallery.request_rescan();
        }
        self.gallery_visible = visible;
        if watching || visible {
            let (changed, arrived) = self.gallery.rescan(now);
            if changed {
                // A folder change is automatic (see `touch_auto`): redraw, never restart the
                // foreground idle clock behind a window nobody is touching.
                self.touch_auto();
            }
            if visible && (changed || returned) {
                self.make_thumbs();
            }
            if watching && !arrived.is_empty() {
                if let Some(name) = arrived.last().and_then(|p| p.file_name()) {
                    self.status = format!("New picture: {}", name.to_string_lossy());
                }
                self.gallery.queue.extend(arrived);
            }
        }
        self.drain_gallery_queue();
        if self.gallery.has_pending_thumbs() {
            // Workers are still decoding: wake soon to drain their results.
            Some(Duration::from_millis(50))
        } else if watching || visible || !self.gallery.queue.is_empty() {
            Some(gallery::SCAN_EVERY)
        } else {
            None
        }
    }

    /// How hot the flames at the paper slot are, 0 to 1: rising with the job, dying down after it,
    /// and full blast for the Konami code.
    pub fn flame(&self) -> f32 {
        if !self.fx_on {
            return 0.0;
        }
        let dying = |since: f64, dur: f64, peak: f32| ((1.0 - (self.clock - since) / dur).clamp(0.0, 1.0) as f32) * peak;
        let mut hot = 0.0f32;
        if self.printing.is_busy() {
            hot = 0.3 + 0.7 * self.printing.progress();
        } else if let Some(d) = self.printing.done_at() {
            hot = dying(d, 0.9, 0.6);
        }
        if let Some(until) = self.fire_until {
            hot = hot.max(dying(until - 0.6, 0.6, 1.0).max(if self.clock < until - 0.6 { 1.0 } else { 0.0 }));
        }
        hot
    }

    /// How much smoke drifts off the paper slot, 0 to 1: a light haze while printing, and once the
    /// job is done the flames give way to smoke that thickens for a second and then clears over a
    /// few more.
    pub fn smoke(&self) -> f32 {
        if !self.fx_on {
            return 0.0;
        }
        let mut smoke: f32 = if self.printing.is_busy() { 0.25 } else { 0.0 };
        if let Some(done) = self.printing.done_at() {
            let t = (self.clock - done) as f32;
            let after = match t {
                t if t < 0.0 => 0.0,
                t if t < 1.0 => t,
                t => (1.0 - (t - 1.0) / 5.0).max(0.0),
            };
            smoke = smoke.max(after);
        }
        smoke
    }

    /// How soon the view must update again on its own, read from what is moving right now: the
    /// tiers are in `frame_step`. `None` when nothing moves, so the window rests until the next
    /// timed event (which `main` schedules) and the laptop stays quiet.
    pub fn tick_interval(&self) -> Option<Duration> {
        // The line under the wordmark comes up out of the slot every minute. That is the app's own
        // face, not an effect: it rises with the effects off too.
        let rising = self.tagline_reveal() < 1.0;
        // The hand is on something: a picture being pulled to the printer, the ghost's face, or
        // the lean a drag left behind and that is still falling back. An unseen lean is read as
        // `tick_ghost_swing` reads it, so it cannot keep the window awake for nothing.
        let swinging = self.ghost_swing != 0.0 && !self.preview_turned() && !self.over_stage;
        let dragging = self.drag.is_some() || self.ghost_drag.is_some() || swinging;
        if !self.fx_on {
            // Off, only the line and the hand move: the ghost does not bob, the flames are out.
            return frame_step(rising, false, false, dragging, false, self.fx_paused);
        }
        // Flames fading, smoke clearing, an error shaking, "Boo!": they all follow the clock.
        let quick = self.flame() > 0.0
            || self.smoke() > 0.0
            || self.error_at.is_some_and(|t| self.clock - t < 0.9)
            || self.boo_until.is_some_and(|t| self.clock < t);
        // A line being typed out needs smooth frames; once it is done, the window can rest.
        let typing = self.composed.is_err() && self.ghost_line_shown().1;
        // The aurora is drawn whenever effects are on (`fx::ambient` in the window), ticket or
        // not, preview or composed error — and the compositor excludes it from `live`, so this
        // slow ambient tick carries it (and the ghost's bob beside a ticket) at `FRAME_FLOAT`
        // even with no preview picture. Gating on `preview` froze that state instead.
        let floating = self.fx_on;
        frame_step(rising, quick, typing, dragging, floating, self.fx_paused)
    }

    /// The Konami code was completed: flames, a shockwave and a ghost.
    pub fn egg_fire(&mut self) {
        // Found by typing: that is activity, so the ambient pause must not freeze the flames.
        self.note_activity();
        self.fire_until = Some(self.clock + 4.0);
        self.press_at = Some(self.clock);
        self.boo_until = Some(self.clock + 4.0);
        self.status = "↑↑↓↓←→←→BA. You found it.".into();
    }

    /// Five taps on the logo make the ghost say boo.
    pub fn logo_tap(&mut self) {
        self.logo_taps += 1;
        if self.logo_taps >= 5 {
            self.logo_taps = 0;
            self.boo_until = Some(self.clock + 3.0);
        }
    }

    /// Fill the text box with something silly to print.
    pub fn surprise_me(&mut self) {
        let seed = self.next_seed();
        let s = voice::surprise(seed);
        self.text = TextEdit::new(s.text);
        self.text_opts.font = if s.mono { FontChoice::Mono } else { FontChoice::Sans };
        self.text_opts.px = if s.mono { 22.0 } else { 32.0 };
        self.mode = Mode::Text;
        self.touch();
    }

    /// How the ghost feels, from the printer's state.
    pub fn ghost_mood(&self) -> voice::Mood {
        match self.link {
            Link::Online(_) => voice::Mood::Happy,
            Link::Connecting => voice::Mood::Curious,
            Link::Offline => voice::Mood::Asleep,
        }
    }

    /// A tap on the ghost's bubble: it says something else, and the new line types itself out.
    /// It also sends it drifting: a tap is attention, and the ghost answers by moving.
    pub fn ghost_poke(&mut self) {
        self.ghost_taps += 1;
        self.ghost_said_at = Some(self.clock);
        self.ghost_move();
    }

    /// A press on the ghost's face: remember where its column stood (`from`, in stage points), so
    /// the moves that follow add the pointer's travel to it instead of jumping under the hand. The
    /// next drift is put off, so it does not slip away mid-drag.
    pub fn ghost_grab(&mut self, from: (f32, f32)) {
        self.ghost_drag = Some(from);
        self.ghost_moved_at = self.clock;
        self.touch();
    }

    /// The hand moves: the ghost's column goes to `at` in the stage's points from its top-left.
    /// Ignored when nothing grabbed it. The sideways step since the last place sets the lean, so
    /// the column trails behind the hand instead of being pinned to it.
    pub fn ghost_drag_to(&mut self, at: (f32, f32)) {
        let Some(from) = self.ghost_drag else {
            return;
        };
        // The drag reports the travel since the press, so the step is the gap between this place
        // and the last one. Before the first move the column still stood at `from`.
        let was = self.ghost_at.map_or(from.0, |p| p.0);
        self.ghost_swing = swing_for(at.0 - was);
        self.ghost_swing_at = self.clock as f32;
        self.ghost_at = Some(at);
        self.ghost_moved_at = self.clock;
        self.touch();
    }

    /// Let go: the ghost stays where it was put until the next drift, and keeps the lean the last
    /// move gave it so `tick_ghost_swing` can fade it from there rather than snap it upright.
    pub fn ghost_release(&mut self) {
        if self.ghost_drag.take().is_some() {
            self.ghost_swing_at = self.clock as f32;
            self.touch();
        }
    }

    /// The next spot round the ticket, and the clock noted so the next drift waits its turn. The
    /// drift also takes the ghost back from a place the user dragged it to.
    pub fn ghost_move(&mut self) {
        self.ghost_spot = (self.ghost_spot + 1) % GHOST_SPOTS;
        self.ghost_moved_at = self.clock;
        self.ghost_at = None;
    }

    /// Stamp the ghost bob's own clock (`ghost_clock_t`, Perf 317d review): the app-clock span
    /// since the last stamp, accumulated only while effects are on and unpaused. A frozen stamp
    /// (effects off or paused), or the first live stamp after a wake — the epoch moved, or the
    /// last stamp was frozen — steps zero and rebases, so the span slept through never leaks in
    /// and the bob resumes its phase instead of teleporting to wherever the raw clock has got
    /// to. The bob in `ui::ghost` reads `ghost_clock_t`, never the raw clock.
    fn stamp_ghost_clock(&mut self, clock: f64) {
        let frozen = !self.fx_on || self.fx_paused;
        let woke = self.ghost_clock_epoch != self.fx_wake_epoch;
        match self.ghost_clock_seen {
            Some(seen) => {
                if !frozen && !woke && !self.ghost_clock_frozen {
                    self.ghost_clock_t += (clock - seen).max(0.0);
                }
                // Only ever move the note forward: a clock that goes back steps nothing.
                self.ghost_clock_seen = Some(seen.max(clock));
            }
            None => self.ghost_clock_seen = Some(clock),
        }
        self.ghost_clock_frozen = frozen;
        self.ghost_clock_epoch = self.fx_wake_epoch;
    }

    /// The ghost drifts to another spot every `GHOST_MOVE` seconds, while effects are on. Off, it
    /// stays where it is and the clock is kept up to date, so turning effects on does not make it
    /// jump elsewhere at once. True when the spot just changed.
    pub fn tick_ghost(&mut self, clock: f64) -> bool {
        self.stamp_ghost_clock(clock);
        if !self.fx_on || self.fx_paused {
            // Paused (Perf 317d): keep the drift clock noted like effects-off, so waking does
            // not make the ghost jump to another spot for the time it was frozen.
            self.ghost_moved_at = clock;
            return false;
        }
        if clock - self.ghost_moved_at < GHOST_MOVE {
            return false;
        }
        self.ghost_move();
        true
    }

    /// Fade the lean the drag gave the ghost's column, from `ghost_swing_at` to `clock`. The face
    /// is the pivot in the view, so the bubble sways above a face that stays on its spot. It answers
    /// the hand, so it fades with effects off too. `Some` asks for another frame while it moves;
    /// `None` once it has settled, so the poll loop stops waking the window for it.
    pub fn tick_ghost_swing(&mut self, clock: f64) -> Option<std::time::Duration> {
        if self.ghost_swing == 0.0 {
            return None;
        }
        // The ghost is not drawn with a turned ticket, nor while a picture is held over the stage:
        // let the lean wait rather than spin frames for something nobody can see.
        if self.preview_turned() || self.over_stage {
            return None;
        }
        let dt = (clock - self.ghost_swing_at as f64).max(0.0);
        self.ghost_swing *= (-(dt / GHOST_SWING_FALL)).exp() as f32;
        // Only ever move the note forward: a clock that goes back must not speed the fade up.
        self.ghost_swing_at = self.ghost_swing_at.max(clock as f32);
        if self.ghost_swing.abs() <= GHOST_SWING_SETTLED {
            self.ghost_swing = 0.0;
            return None;
        }
        // The same tier as a drag: this lean is the drag's own answer to the hand.
        Some(FRAME_DRAG)
    }

    /// Change tab. A tab that really changes gets one line saying what it is for: the ghost types
    /// it out, then goes back to its usual lines after `GHOST_HINT`. Pressing the lit tab again
    /// changes nothing, so the hint is not started over.
    pub fn switch_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.mode = mode;
            self.active_popover = None;
            self.mode_at = self.clock as f32;
            self.ghost_said_at = Some(self.clock);
        }
        self.touch();
    }

    /// The ghost's line when there is nothing to print (and its Easter-egg lines). It changes by
    /// itself every quarter of an hour, and at every tap.
    pub fn ghost_line(&self) -> &'static str {
        if self.boo_until.is_some_and(|t| self.clock < t) {
            return "Boo!";
        }
        if self.clock - (self.mode_at as f64) < GHOST_HINT {
            return voice::mode_hint(self.mode);
        }
        let turn = (self.clock / GHOST_TURN) as u64;
        voice::ghost(self.mode, self.ghost_mood(), voice::mix(self.seed ^ turn, self.ghost_taps))
    }

    /// The ghost's line as far as it has printed out, and whether the cursor is still running.
    pub fn ghost_line_shown(&self) -> (String, bool) {
        let line = self.ghost_line();
        let turn_start = (self.clock / GHOST_TURN).floor() * GHOST_TURN;
        // A tap starts typing at once; a new turn starts typing at the turn's edge. The first
        // line of the session is simply there, like the paper it sits on.
        let start = match self.ghost_said_at {
            Some(t) if t >= turn_start => t,
            _ => turn_start,
        };
        if self.ghost_said_at.is_none() && turn_start == 0.0 || !self.fx_on {
            return (line.to_string(), false);
        }
        reveal(line, self.clock - start)
    }

    /// The dry line under the wordmark: a new one each minute.
    pub fn tagline(&self) -> &'static str {
        let turn = (self.clock / TAGLINE_TURN) as u64;
        voice::tagline(voice::mix(self.seed ^ 0x7a6_11e, turn))
    }

    /// How far the line under the wordmark has come up out of the slot, 0 to 1: at the minute's
    /// edge it is still inside the printer, and a moment later it sits there whole until the next.
    pub fn tagline_reveal(&self) -> f32 {
        ((self.clock % TAGLINE_TURN) / TAGLINE_RISE).clamp(0.0, 1.0) as f32
    }

    /// Note the minute the tagline is on. True when it just changed.
    pub fn tick_tagline(&mut self, clock: f64) -> bool {
        let turn = (clock / TAGLINE_TURN) as u64;
        let changed = turn != self.tagline_turn;
        self.tagline_turn = turn;
        changed
    }
}

/// The lean a sideways travel of `travel_x` points earns: the column trails behind the hand, so a
/// move to the right leans it left. Clamped, so a flick cannot tip it over.
pub fn swing_for(travel_x: f32) -> f32 {
    (-travel_x * GHOST_SWING_PER_POINT).clamp(-GHOST_SWING_MAX, GHOST_SWING_MAX)
}

/// Whether the ambient effects (the ghost's bob, the aurora) should pause (Perf 317d): at once
/// when the window has lost focus, or after `FX_IDLE_PAUSE` seconds with no input in the
/// foreground — but never while a print is in flight or a hand is dragging something, because
/// those must wake at once and a print must never have its feedback frozen. Pure, so every arm
/// can be tested without a window; `refresh_ambient_pause` feeds it the live inputs.
pub fn ambient_pause_due(focused: bool, idle_secs: f64, printing_busy: bool, dragging: bool) -> bool {
    if printing_busy || dragging {
        return false;
    }
    if !focused {
        return true;
    }
    idle_secs >= FX_IDLE_PAUSE
}

/// The gap the app asks for between two frames of its own clock, from what is moving. Pure, so
/// every tier can be read and tested without a window. `None` when nothing moves: the window is
/// then woken only by real events, which is what keeps the laptop quiet (Perf 317d): a drag
/// keeps the hand's own rate, the tagline rising, a line typing out, flames, smoke, a shake and
/// a "Boo!" keep 60 a second, the aurora alone (and the ghost merely bobbing beside its
/// ticket) drops to the ambient tier, and a paused window asks for nothing.
pub fn frame_step(rising: bool, quick: bool, typing: bool, dragging: bool, floating: bool, paused: bool) -> Option<Duration> {
    if dragging {
        // The hand is on it: nothing may lag behind the pointer. A drag is also a wake, so it
        // outranks a pause the caller has not refreshed away yet.
        Some(FRAME_DRAG)
    } else if paused {
        // At rest, unfocused or idle: no bob tick at all. The window is woken by the focus,
        // input, print and drag events that lift the pause, never by its own timer.
        None
    } else if rising || quick || typing {
        Some(FRAME_MOVE)
    } else if floating {
        Some(FRAME_FLOAT)
    } else {
        None
    }
}

/// The start of `text` after `elapsed` seconds of printing, and whether the cursor still runs.
/// The cursor is kept one fraction of a second past the last character so the final frame lands.
fn reveal(text: &str, elapsed: f64) -> (String, bool) {
    let total = text.chars().count();
    let shown = ((elapsed.max(0.0) * TYPE_CPS) as usize).min(total);
    let typing = shown < total || elapsed < total as f64 / TYPE_CPS + 0.12;
    (text.chars().take(shown).collect(), typing)
}

#[cfg(test)]
mod feed_tests {
    use super::*;

    fn online_app() -> (App, tokio::sync::mpsc::UnboundedReceiver<Cmd>) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { link: Link::Online("Mini Pocket Printer_BLE".into()), cmd: Some(tx), ..App::default() };
        app.error = None;
        (app, rx)
    }

    #[test]
    fn feed_pushes_the_tear_off_line_only_when_online_idle_and_pocket() {
        // Online and idle: one feed job, byte-for-byte the command the printer takes.
        let (mut app, mut rx) = online_app();
        assert!(app.feed(protocol::TEAR_OFF_DOTS), "an online idle pocket printer takes a feed");
        let Ok(Cmd::Print(job)) = rx.try_recv() else { panic!("a feed job was sent") };
        assert_eq!(job, protocol::feed_only(protocol::TEAR_OFF_DOTS), "the feed reuses protocol::feed_only");
        assert_eq!(app.status, "Printing…");

        // Offline: refused, nothing sent.
        let (mut app, mut rx) = online_app();
        app.link = Link::Offline;
        assert!(!app.feed(protocol::TEAR_OFF_DOTS), "offline refuses to feed");
        assert!(rx.try_recv().is_err(), "offline sends nothing");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("not connected")), "the reason names the link: {:?}", app.error);

        // Busy: refused, nothing sent.
        let (mut app, mut rx) = online_app();
        app.printing = Printing::Sending;
        assert!(!app.feed(protocol::TEAR_OFF_DOTS), "a busy printer refuses to feed");
        assert!(rx.try_recv().is_err(), "busy sends nothing");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("busy")), "the reason names the busy state: {:?}", app.error);

        // Label printer: its protocol has no feed line.
        let (mut app, mut rx) = online_app();
        app.preferred_kind = Some(protocol::Kind::Label);
        assert!(!app.feed(protocol::TEAR_OFF_DOTS), "a label printer refuses the pocket feed");
        assert!(rx.try_recv().is_err(), "label sends nothing");
        assert_eq!(app.error.as_deref(), Some(voice::label_unprintable()));

        // Review mode: no radio, refused before anything is composed or sent.
        let (mut app, mut rx) = online_app();
        app.review_mode = true;
        assert!(!app.feed(protocol::TEAR_OFF_DOTS), "review mode refuses to feed");
        assert!(rx.try_recv().is_err(), "review mode sends nothing");
        assert_eq!(app.status, REVIEW_STATUS);
    }
}

#[cfg(test)]
mod tests;
