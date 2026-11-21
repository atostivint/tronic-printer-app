//! Application state and what happens to it.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use rune::{Image, ImageCache, KeyEvent, TextEdit};
use tokio::sync::mpsc::UnboundedSender;

use crate::ble::{Cmd, DeviceInfo, Event, PrinterInfo};
use crate::egg::Konami;
use crate::gallery::{self, Gallery};
use crate::ipc::IpcMsg;
use crate::jobs::{clamp_copies, MAX_CM};
use crate::protocol::{self, Bitmap, Density};
use crate::render::{self, Align, CodeOpts, FontChoice, PictureOpts, Source, TextOpts, Theme};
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
    /// Connect to the chosen printer by itself, and try again whenever that link drops. It never
    /// picks a printer on its own: without a choice there is nothing to connect to.
    pub auto_connect: bool,
    /// The user pressed Disconnect: stay off until they press Connect.
    pub user_disconnected: bool,
    pub last_attempt: Option<Instant>,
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
    /// The image settings "More" fold, closed by default.
    pub image_more_open: bool,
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
    pub code_opts: CodeOpts,
    pub term: Term,
    pub gallery: Gallery,
    /// How many gallery thumbnails to make, kept between runs (`gallery_limit`).
    pub gallery_limit: usize,
    /// Whether the gallery groups by day and month, kept between runs (`group_by_date`).
    pub group_by_date: bool,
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
}

impl Default for App {
    fn default() -> Self {
        // The gallery's two settings live here as well as in `settings.txt`, so a snapshot (which
        // skips the normal settings load in `main`) still gets the same starting gallery.
        let saved = settings::load();
        let gallery_limit = saved.gallery_limit;
        let group_by_date = saved.group_by_date;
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
            ghost_drag: None,
            ghost_at: None,
            ghost_swing: 0.0,
            ghost_swing_at: 0.0,
            tagline_turn: 0,
            pointer_at: None,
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
            status: "Not connected".into(),
            error: None,
            printing: Printing::Idle,
            mode: Mode::Text,
            drawer_open: false,
            printers_open: false,
            image_more_open: false,
            right_open: Some(RightSection::Theme),
            drawer_space: DrawerSpace::default(),
            density: 1,
            copies: 1,
            space_after: 0,
            text: TextEdit::new(""),
            text_opts: TextOpts::default(),
            theme: Theme::Plain,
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
            preset_file: None,
            source: None,
            prepared: None,
            label_prepared: None,
            pic_opts: PictureOpts::default(),
            code_text: TextEdit::new(""),
            code_opts: CodeOpts::default(),
            term: Term::default(),
            gallery: Gallery { limit: gallery_limit, group_by_date, ..Gallery::default() },
            gallery_limit,
            group_by_date,
            drag: None,
            pointer: None,
            over_stage: false,
            dirty: true,
            composed: Err("nothing to print".into()),
            preview: None,
            preview_cropped: false,
            preview_crop: 0,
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
/// The gap for everything else that moves: 60 frames a second. The ghost's bob is 4 points over
/// three seconds, so at 30 its own steps still read as jumps; at 60 it reads as floating.
const FRAME_MOVE: Duration = Duration::from_millis(16);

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
    /// Ask for the preview to be rebuilt before the next frame.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// Open the drawer, or close it. The `touch` is the whole point: `poll` only rebuilds the view
    /// when the app is dirty, so a control that flips the flag alone does nothing on screen.
    pub fn toggle_drawer(&mut self) {
        self.drawer_open = !self.drawer_open;
        self.touch();
    }

    /// Open or close the printers panel folded under the scene, and ask for the redraw.
    pub fn toggle_printers(&mut self) {
        self.printers_open = !self.printers_open;
        self.touch();
    }

    /// Open or close the image settings "More" fold, and ask for the redraw.
    pub fn toggle_image_more(&mut self) {
        self.image_more_open = !self.image_more_open;
        self.touch();
    }

    /// Open or close one section of the right drawer: opening another closes the current one.
    pub fn toggle_right(&mut self, section: RightSection) {
        self.right_open = if self.right_open == Some(section) { None } else { Some(section) };
        self.touch();
    }
    /// Put the drawer away (Escape, and the "×" in its header), and ask for the redraw.
    pub fn close_drawer(&mut self) {
        self.drawer_open = false;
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
        out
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
        self.touch();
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

    /// True when the printer we would print to cannot take a 384-dot job: either the user picked a
    /// Label printer, or the link is on one (a name remembered from an older version).
    pub(crate) fn on_a_label_printer(&self) -> bool {
        self.preferred_kind == Some(protocol::Kind::Label)
            || matches!(&self.link, Link::Online(name) if protocol::kind_of(name) == Some(protocol::Kind::Label))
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

    pub fn connect(&mut self) {
        // No pick yet: the worker would fall back to the strongest Pocket printer, which is the
        // "Automatic" this app no longer has. Say what to do instead, and send nothing.
        let Some(preferred) = self.preferred.clone() else {
            self.link = Link::Offline;
            self.status = "Choose a printer".into();
            self.touch();
            return;
        };
        self.error = None;
        self.user_disconnected = false;
        self.last_attempt = Some(Instant::now());
        self.status = voice::connecting(self.next_seed()).into();
        // Only show "Connecting…" when the command actually reached a worker. A refused send
        // (notably in `--review`, where there is no worker) would otherwise leave the pill stuck.
        if self.send(Cmd::Connect(Some(preferred))) {
            self.link = Link::Connecting;
        } else {
            self.link = Link::Offline;
        }
    }

    pub fn disconnect(&mut self) {
        self.user_disconnected = true;
        self.send(Cmd::Disconnect);
    }

    /// Ask the printer again for its battery and status.
    pub fn refresh_info(&mut self) {
        self.send(Cmd::Refresh);
    }

    /// Scan for printers without touching the current link.
    pub fn scan_printers(&mut self) {
        self.status = "Looking for printers…".into();
        // The scan flag is ours, but only a worker can clear it (on Discovered/Error). If the send
        // is refused there is no worker to do that, so don't leave "Scanning…" up forever.
        self.scanning = self.send(Cmd::Scan);
        self.touch();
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
            protocol::Kind::Label => self.pick_label_theme(),
            // Going back to a pocket printer: its head is 384 dots wide and would draw a 112-dot
            // label theme as a sliver in the left corner. Back to a plain ticket.
            protocol::Kind::Pocket => self.drop_label_theme(),
        }
        self.connect();
    }

    /// The label printer's paper is a 14 × 30 mm tag: a pocket theme has nothing to draw on it, so
    /// `compose` would leave a blank label under the user's eyes. Reach for a label theme, but
    /// never take away one the user already chose.
    fn pick_label_theme(&mut self) {
        if self.theme.target() == render::Target::Label {
            return;
        }
        self.set_theme(Theme::LabelAddress);
        self.touch();
    }

    /// The other way round: on a 384-dot pocket head a label theme is a sliver. Leave it for
    /// Plain, which keeps whatever the user typed, but never take away a pocket theme already
    /// chosen (this runs on every connect to a pocket printer).
    fn drop_label_theme(&mut self) {
        if self.theme.target() != render::Target::Label {
            return;
        }
        self.set_theme(Theme::Plain);
        self.touch();
    }

    /// The first thing the app does without a chosen printer: open the drawer on the Printer
    /// space and look for devices. With auto-connect on (the default) the first scan then goes
    /// and the worker picks the printer it finds.
    pub fn startup_chooser(&mut self) {
        self.drawer_open = true;
        self.drawer_space = DrawerSpace::Printer;
        self.scan_printers();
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

    /// Called every frame: connect to the chosen printer by itself, and try again after a miss.
    /// Returns when to look again. With nothing chosen it still goes looking: a fresh install has
    /// no memory, so the first scan is sent and the worker picks the printer it finds.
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
        if self.preferred.is_none() {
            // Fresh install, nothing remembered and the user did not press Disconnect: hand the
            // choice to the worker, which picks the first printer its scan finds. The advertised
            // name is a hint, not a requirement — it varies ("Mini Pocket Printer_BLE", "Tronic", …).
            self.error = None;
            self.last_attempt = Some(Instant::now());
            self.link = Link::Connecting;
            self.status = voice::connecting(self.next_seed()).into();
            self.send(Cmd::Connect(None));
            // The scan takes a while; look again once it has had time to end.
            return Some(RETRY);
        }
        match self.last_attempt {
            Some(t) if now.duration_since(t) < RETRY => Some(RETRY - now.duration_since(t)),
            _ => {
                self.connect();
                // The scan takes a while; look again once it has had time to end.
                Some(RETRY)
            }
        }
    }

    pub fn density_level(&self) -> Density {
        [Density::Light, Density::Medium, Density::Dark][self.density.min(2)]
    }

    /// Ctrl+P (Cmd+P on a Mac) is the Print button, wherever the focus is.
    pub fn is_print_shortcut(e: &KeyEvent) -> bool {
        let p = e.is_command('p') || matches!(&e.key, rune::Key::Command(k) if k.eq_ignore_ascii_case(&'p'));
        p && !e.mods.shift && !e.mods.alt
    }

    /// The shortcut as the button shows it.
    pub fn print_shortcut_label() -> &'static str {
        if cfg!(target_os = "macos") { "⌘P" } else { "Ctrl+P" }
    }

    /// A key the app owns whatever has the focus: true when it was one (and has been dealt with).
    pub fn key_shortcut(&mut self, e: &KeyEvent) -> bool {
        if App::is_print_shortcut(e) {
            self.print();
            return true;
        }
        // Escape puts the drawer away, wherever the focus is: the stage gets the window back.
        if matches!(e.key, rune::Key::Escape) && self.drawer_open {
            self.close_drawer();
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
                self.touch();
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

    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Status(s) => self.status = s,
            Event::Discovered(list) => {
                self.scanning = false;
                self.set_discovered(list);
                self.touch();
            }
            Event::Connected(name, rssi) => {
                let kind = protocol::kind_of(&name);
                self.status = match rssi {
                    Some(r) => format!("Connected to {name} ({r} dBm)"),
                    None => format!("Connected to {name}"),
                };
                self.rssi = rssi;
                self.link = Link::Online(name);
                // Arriving on a label printer with a pocket theme would show a blank tag: take one
                // of its own, unless the user already picked one (or the pick said Label already).
                if kind == Some(protocol::Kind::Label) {
                    self.pick_label_theme();
                } else if kind == Some(protocol::Kind::Pocket) {
                    // And back on the pocket head a label theme would print 112 dots on 384.
                    self.drop_label_theme();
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
                // A job in flight dies with the link; a finished one keeps its effects.
                if self.printing.is_busy() {
                    self.printing = Printing::Failed { at: self.clock };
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
            }
            Event::PrintDone => {
                self.printing = Printing::Done { at: self.clock };
                self.status = voice::done(self.next_seed()).into();
            }
            Event::Error(e) => {
                self.scanning = false;
                // Only a print that was running ends here: an error while idle belongs to the link
                // (a scan that found nothing) and must not leave the Print button locked.
                if self.printing.is_busy() {
                    self.printing = Printing::Failed { at: self.clock };
                }
                if self.link == Link::Connecting {
                    self.link = Link::Offline;
                    self.last_attempt = Some(Instant::now());
                }
                self.error_at = Some(self.clock);
                self.error = Some(e);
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

    pub fn set_auto_print(&mut self, on: bool) {
        // The watched folder is the one path that prints without a Print press. In review mode it
        // stays off however many times the switch is clicked.
        let on = on && !self.review_mode;
        self.gallery.auto = on;
        self.gallery.auto_printed = 0;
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
                self.set_theme(Theme::Plain);
            }
        }
        self.dirty = true;
        self.touch();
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

    fn make_thumbs(&mut self) {
        let Some(cache) = &self.images else { return };
        let paths: Vec<PathBuf> = self.gallery.shown().map(|e| e.path.clone()).collect();
        for path in paths {
            let image = self.gallery.thumbs.entry(path.clone()).or_insert_with(|| cache.file(&path, 108.0, 2.0));
            if rune::is_headless() {
                // A snapshot draws one frame: let the thumbnails finish decoding first.
                let _ = image.wait();
            }
        }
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
                self.touch();
                self.send_bitmap(&bitmap, clamp_copies(self.copies), protocol::TEAR_OFF_DOTS, self.space_after);
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Called every frame: look at the gallery folder, queue what arrived, print what is waiting.
    /// Returns when to look again.
    pub fn tick_gallery(&mut self, now: Instant) -> Option<std::time::Duration> {
        if self.gallery.dir.is_none() && self.gallery.queue.is_empty() {
            return None;
        }
        let (changed, arrived) = self.gallery.rescan(now);
        if changed {
            self.make_thumbs();
            self.touch();
        }
        if self.gallery.auto && !arrived.is_empty() {
            if let Some(name) = arrived.last().and_then(|p| p.file_name()) {
                self.status = format!("New picture: {}", name.to_string_lossy());
            }
            self.gallery.queue.extend(arrived);
        }
        self.drain_gallery_queue();
        Some(gallery::SCAN_EVERY)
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
            return frame_step(rising, false, false, dragging, false);
        }
        // Flames fading, smoke clearing, an error shaking, "Boo!": they all follow the clock.
        let quick = self.flame() > 0.0
            || self.smoke() > 0.0
            || self.error_at.is_some_and(|t| self.clock - t < 0.9)
            || self.boo_until.is_some_and(|t| self.clock < t);
        // A line being typed out needs smooth frames; once it is done, the window can rest.
        let typing = self.composed.is_err() && self.ghost_line_shown().1;
        let floating = ghost_bobs(self.fx_on, self.preview.is_some());
        frame_step(rising, quick, typing, dragging, floating)
    }

    /// The Konami code was completed: flames, a shockwave and a ghost.
    pub fn egg_fire(&mut self) {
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

    /// The ghost drifts to another spot every `GHOST_MOVE` seconds, while effects are on. Off, it
    /// stays where it is and the clock is kept up to date, so turning effects on does not make it
    /// jump elsewhere at once. True when the spot just changed.
    pub fn tick_ghost(&mut self, clock: f64) -> bool {
        if !self.fx_on {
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

/// Whether the ghost bobs beside its ticket. That bob is an effect, so it needs the switch on as
/// well as a ticket to bob beside: with the effects off the ghost hangs still there, and the
/// window has nothing to draw for it.
fn ghost_bobs(fx_on: bool, ticket: bool) -> bool {
    fx_on && ticket
}

/// The gap the app asks for between two frames of its own clock, from what is moving. Pure, so
/// every tier can be read and tested without a window. `None` when nothing moves: the window is
/// then woken only by real events, which is what keeps the laptop quiet.
pub fn frame_step(rising: bool, quick: bool, typing: bool, dragging: bool, floating: bool) -> Option<Duration> {
    if dragging {
        // The hand is on it: nothing may lag behind the pointer.
        Some(FRAME_DRAG)
    } else if rising || quick || typing || floating {
        // The tagline coming up, a line typed out, flames, smoke, an error shaking, a "Boo!", and
        // the ghost bobbing beside its ticket.
        Some(FRAME_MOVE)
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
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static PRESET_TEST_FILE: AtomicUsize = AtomicUsize::new(0);

    /// A preset file of our own, so a test never writes into the user's config folder.
    fn preset_app() -> (App, PathBuf) {
        let n = PRESET_TEST_FILE.fetch_add(1, Ordering::Relaxed);
        let file = std::env::temp_dir().join(format!("tronic-preset-app-test-{}-{}.txt", std::process::id(), n));
        let mut app = App { preset_file: Some(file.clone()), ..App::default() };
        app.presets.clear();
        (app, file)
    }

    #[test]
    fn a_saved_plain_ticket_is_reproduced_byte_for_byte_after_everything_changes() {
        let (mut app, file) = preset_app();
        app.text = TextEdit::new("deux lignes\nle héros");
        app.text_opts.px = 24.0;
        app.text_opts.font = FontChoice::Mono;
        app.text_opts.align = Align::Center;
        app.text_opts.invert = true;
        app.density = 2;
        app.copies = 3;
        app.space_after = 7;
        app.add_icon("star-fill");
        app.refresh();
        let before = app.composed.clone().expect("a Plain ticket");
        app.save_preset("jour");
        assert!(app.error.is_none());
        assert_eq!(app.presets().len(), 1);
        assert_eq!(app.presets()[0].name, "jour");

        app.text = TextEdit::new("autre chose");
        app.text_opts.px = 32.0;
        app.text_opts.font = FontChoice::Sans;
        app.text_opts.align = Align::Left;
        app.text_opts.invert = false;
        app.density = 0;
        app.copies = 1;
        app.space_after = 0;
        app.placements.clear();
        app.mode = Mode::Codes;
        app.refresh();
        assert_ne!(app.composed.clone().ok(), Some(before.clone()), "the state really moved on");

        app.apply_preset("jour");
        assert!(app.error.is_none());
        assert_eq!(app.composed.clone().expect("the preset ticket"), before, "the composed bitmap is identical");
        assert_eq!((app.density, app.copies, app.space_after), (2, 3, 7));
        assert_eq!((app.theme, app.mode), (Theme::Plain, Mode::Text));
        assert_eq!(app.placements.len(), 1);
        assert_eq!(app.placements[0].name, "star-fill");
        assert_eq!(app.text_opts.px, 24.0);
        assert_eq!(app.text_opts.font, FontChoice::Mono);
        assert_eq!(app.text_opts.align, Align::Center);
        assert!(app.text_opts.invert);

        // The saved name is on disk, so a new run can find it again.
        let reloaded = App { preset_file: Some(file.clone()), presets: settings::load_presets_from(&file), ..App::default() };
        assert_eq!(reloaded.presets().len(), 1, "the preset survives a restart");
        assert_eq!(reloaded.presets()[0].name, "jour");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_saved_themed_ticket_with_a_placement_is_reproduced_byte_for_byte() {
        let (mut app, file) = preset_app();
        app.set_theme(Theme::Receipt);
        *app.edit_for("store") = TextEdit::new("LE SHOP DES RÊVES");
        *app.edit_for("address") = TextEdit::new("12, rue du Café");
        app.add_icon("heart-fill");
        app.move_icon(0, 140, 90);
        app.refresh();
        let before = app.composed.clone().expect("a Receipt ticket with an icon");
        app.save_preset("recu");

        app.set_theme(Theme::Diner);
        app.placements.clear();
        app.refresh();
        assert_ne!(app.composed.clone().ok(), Some(before.clone()), "a different theme draws a different ticket");

        app.apply_preset("recu");
        assert_eq!(app.composed.clone().expect("the preset ticket"), before, "theme, fields and icon all came back");
        assert_eq!(app.theme, Theme::Receipt);
        assert_eq!(app.theme_edits.get("store").unwrap().display().0, "LE SHOP DES RÊVES");
        assert_eq!(app.theme_edits.get("address").unwrap().display().0, "12, rue du Café");
        assert_eq!(app.placements.len(), 1);
        assert_eq!((app.placements[0].name.as_str(), app.placements[0].x, app.placements[0].y), ("heart-fill", 164, 114));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn two_presets_keep_their_own_theme_and_body() {
        let (mut app, file) = preset_app();
        app.text = TextEdit::new("premier ticket");
        app.save_preset("un");
        app.set_theme(Theme::Receipt);
        *app.edit_for("store") = TextEdit::new("MAGASIN");
        app.save_preset("deux");
        assert_eq!(app.presets().len(), 2);

        app.apply_preset("un");
        assert_eq!((app.theme, app.text.display().0), (Theme::Plain, "premier ticket".to_string()));
        app.apply_preset("deux");
        assert_eq!(app.theme, Theme::Receipt);
        assert_eq!(app.text.display().0, Theme::Receipt.sample());
        assert_eq!(app.theme_edits.get("store").unwrap().display().0, "MAGASIN");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn deleting_a_preset_removes_only_that_name() {
        let (mut app, file) = preset_app();
        app.save_preset("un");
        app.save_preset("deux");
        app.delete_preset("un");
        assert!(app.error.is_none());
        assert_eq!(app.presets().len(), 1);
        assert_eq!(app.presets()[0].name, "deux");
        let on_disk = settings::load_presets_from(&file);
        assert_eq!(on_disk.len(), 1, "the deletion was written out");
        assert_eq!(on_disk[0].name, "deux");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn bad_preset_names_are_reported_and_never_panic() {
        let (mut app, file) = preset_app();
        app.save_preset("   ");
        assert!(app.error.is_some(), "an empty name is refused");
        assert!(app.presets().is_empty());
        app.save_preset("a name with a\nnewline");
        assert!(app.error.is_some());
        assert!(app.presets().is_empty());
        app.save_preset("un");
        app.error = None;
        app.apply_preset("missing");
        assert!(app.error.is_some(), "an unknown name is refused");
        assert_eq!(app.presets().len(), 1, "and nothing was removed");
        app.error = None;
        app.delete_preset("missing");
        assert!(app.error.is_some());
        assert_eq!(app.presets().len(), 1);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn an_empty_text_cannot_be_printed_even_when_connected() {
        let mut app = App { link: Link::Online("p".into()), ..App::default() };
        app.refresh();
        assert!(!app.can_print());
        app.text = TextEdit::new("hello");
        app.refresh();
        assert!(app.can_print());
    }

    #[test]
    fn an_empty_plain_ticket_is_a_blank_sheet_with_a_body_to_write_in() {
        let mut app = App::default();
        assert_eq!((app.mode, app.theme), (Mode::Text, Theme::Plain), "the startup state");
        let sheet = app.compose().expect("a blank sheet, not an error");
        assert!(sheet.height > render::TEETH, "the paper stands out of the slot");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap().height, sheet.height, "the stage shows it");
        let body = app.regions.iter().find(|r| r.key == "body").expect("the sheet says where to write");
        assert_eq!((body.x0, body.x1), (0, protocol::WIDTH_DOTS), "the full width is writable");
        assert_eq!((body.y0, body.y1), (0, sheet.height), "and the whole sheet is");
        // Clicking the sheet starts the text box; one character brings the real rendering back.
        app.edit_region("body");
        assert_eq!(app.editing.as_deref(), Some("body"));
        assert!(app.text.focused);
        app.text = TextEdit::new("A");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap().height, render::text("A", app.text_opts).unwrap().height);
    }

    /// Count dots that turned black inside a pictogram-sized box: how we tell where an icon landed.
    fn added_ink(before: &Bitmap, after: &Bitmap, x: i32, y: i32) -> usize {
        let (x, y) = (x as usize, y as usize);
        let mut n = 0;
        for row in y..y + ICON_DOTS as usize {
            for col in x..x + ICON_DOTS as usize {
                if after.get(col, row) && !before.get(col, row) {
                    n += 1;
                }
            }
        }
        n
    }

    /// A Plain ticket tall enough for two 40-dot boxes at y = 24.
    fn tall_plain_app() -> App {
        let mut app = App::default();
        app.text = TextEdit::new("one\ntwo\nthree\nfour\nfive\nsix\nseven\neight");
        app
    }

    #[test]
    fn a_short_plain_ticket_still_receives_a_clamped_icon() {
        let mut app = App::default();
        app.text = TextEdit::new("hi");
        let bare = app.compose().expect("a one-line Plain ticket");
        assert!(bare.height < ICON_DEFAULT_Y as usize + ICON_DOTS as usize, "one line is shorter than the old skip threshold");
        app.add_icon("star-fill");
        let with = app.compose().expect("the icon composes on a short ticket");
        assert_eq!(with.height, bare.height, "clamping never adds a row");

        let x = ICON_DEFAULT_X.clamp(0, bare.width.saturating_sub(ICON_DOTS as usize) as i32);
        let y = ICON_DEFAULT_Y.min(bare.height.saturating_sub(ICON_DOTS as usize) as i32);
        assert!(y < ICON_DEFAULT_Y, "the box slid down onto the short paper instead of being dropped");
        assert!(added_ink(&bare, &with, x, y) > 0, "star ink landed at the clamped spot");
        assert!((x as usize + ICON_DOTS as usize) <= with.width, "the box stays on the paper horizontally");
        assert!((y as usize + ICON_DOTS as usize) <= with.height, "and vertically");

        // A body that is barely non-empty still keeps the icon on the paper.
        app.placements.clear();
        app.text = TextEdit::new("A");
        let bare_short = app.compose().unwrap();
        app.add_icon("star-fill");
        let with_short = app.compose().unwrap();
        let y_short = ICON_DEFAULT_Y.min(bare_short.height.saturating_sub(ICON_DOTS as usize) as i32);
        assert!(added_ink(&bare_short, &with_short, x, y_short) > 0, "still drawn on an even shorter body");
        assert!((y_short as usize + ICON_DOTS as usize) <= with_short.height, "box still on paper");
    }

    #[test]
    fn several_placements_are_all_drawn_over_a_pocket_ticket() {
        let mut app = tall_plain_app();
        let bare = app.compose().expect("a Plain ticket");
        assert!(bare.height >= ICON_DEFAULT_Y as usize + ICON_DOTS as usize, "the test paper is tall enough");
        app.add_icon("star-fill");
        app.add_icon("heart-fill");
        assert_eq!(app.placements.len(), 2, "there is no cap on how many may be pinned");
        app.move_icon(1, 176, 0); // 24 -> 200, well inside the 384-dot paper
        let with = app.compose().unwrap();
        assert_eq!(with.height, bare.height, "placements overwrite dots; they never add a row");
        assert!(added_ink(&bare, &with, ICON_DEFAULT_X, ICON_DEFAULT_Y) > 0, "the first icon is drawn");
        assert!(added_ink(&bare, &with, 200, ICON_DEFAULT_Y) > 0, "the second icon is drawn too");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap(), &with, "the preview and the print carry both");
    }

    #[test]
    fn removing_one_placement_leaves_the_other_in_place() {
        let mut app = tall_plain_app();
        let bare = app.compose().unwrap();
        app.add_icon("star-fill");
        app.add_icon("heart-fill");
        app.move_icon(1, 176, 0);
        app.dirty = false;
        app.remove_icon(0);
        assert_eq!(app.placements.len(), 1);
        assert_eq!(app.placements[0].name, "heart-fill");
        assert!(app.dirty, "removing asks for a redraw");
        let with = app.compose().unwrap();
        assert_eq!(added_ink(&bare, &with, ICON_DEFAULT_X, ICON_DEFAULT_Y), 0, "the removed icon is gone");
        assert!(added_ink(&bare, &with, 200, ICON_DEFAULT_Y) > 0, "the other one stays");
    }

    #[test]
    fn removing_icons_keeps_the_highlight_on_a_survivor_and_clears_it_at_the_end() {
        let mut app = tall_plain_app();
        app.add_icon("star-fill");
        app.add_icon("heart-fill");
        assert_eq!(app.icon, "heart-fill");
        app.remove_icon(0);
        assert_eq!(app.icon, "heart-fill", "the survivor stays highlighted");
        app.remove_icon(0);
        assert!(app.icon.is_empty(), "nothing left to highlight");
    }

    #[test]
    fn moving_a_placement_moves_its_ink_and_clamps_to_the_paper() {
        let mut app = tall_plain_app();
        let bare = app.compose().unwrap();
        app.add_icon("star-fill");
        let start = app.compose().unwrap();
        assert!(added_ink(&bare, &start, ICON_DEFAULT_X, ICON_DEFAULT_Y) > 0);
        app.dirty = false;
        app.move_icon(0, 100, 0);
        let moved = app.compose().unwrap();
        assert_eq!(added_ink(&bare, &moved, ICON_DEFAULT_X, ICON_DEFAULT_Y), 0, "the old spot is clean again");
        assert!(added_ink(&bare, &moved, ICON_DEFAULT_X + 100, ICON_DEFAULT_Y) > 0, "the ink moved with it");
        assert!(app.dirty, "moving asks for a redraw");
        app.move_icon(0, 10_000, 0);
        assert_eq!(app.placements[0].x, protocol::WIDTH_DOTS as i32 - ICON_DOTS as i32, "x stops at the right edge");
        app.move_icon(0, -10_000, 0);
        assert_eq!(app.placements[0].x, 0, "x stops at the left edge");
        app.move_icon(0, 0, -10_000);
        assert_eq!(app.placements[0].y, 0, "y never goes above the paper");
    }

    #[test]
    fn a_drag_uses_absolute_pointer_travel_so_the_icon_stays_under_the_cursor() {
        let mut app = tall_plain_app();
        app.add_icon("star-fill");
        assert_eq!((app.placements[0].x, app.placements[0].y), (ICON_DEFAULT_X, ICON_DEFAULT_Y));
        app.dirty = false;
        app.begin_icon_drag(0, 0.0, 0.0);
        // Rune reports total travel since the press, so these frames repeat the whole 10/20/30
        // points. An incremental move would land at 24 + 10 + 20 + 30 = 84.
        for travel in [10.0_f32, 20.0, 30.0] {
            app.drag_icon_to(travel, travel, 1.0);
        }
        assert_eq!((app.placements[0].x, app.placements[0].y), (54, 54));
        assert!(app.dirty, "a move asks for a redraw");
        // The same travel again changes nothing: no fresh offset is added on each frame.
        app.drag_icon_to(30.0, 30.0, 1.0);
        assert_eq!((app.placements[0].x, app.placements[0].y), (54, 54));
        // Letting go ends the drag: later travel reports cannot move the icon or touch the app.
        app.end_icon_drag();
        app.dirty = false;
        app.drag_icon_to(100.0, 100.0, 1.0);
        assert_eq!((app.placements[0].x, app.placements[0].y), (54, 54));
        assert!(!app.dirty, "and nothing after the release touches the app");
    }

    #[test]
    fn an_icon_drag_turns_pointer_points_into_paper_dots_at_the_stage_fit() {
        let mut app = tall_plain_app();
        app.add_icon("star-fill");
        let fit = 0.87_f32;
        app.begin_icon_drag(0, 0.0, 0.0);
        for travel in [10.0_f32, 20.0, 30.0] {
            app.drag_icon_to(travel, 0.0, fit);
        }
        // 30 / 0.87 = 34.48..., so the box sits at 24 + 34, not 24 + 30.
        assert_eq!(app.placements[0].x, ICON_DEFAULT_X + (30.0_f32 / fit) as i32);
        assert_eq!(app.placements[0].x, 58);
        app.drag_icon_to(30.0, 0.0, fit);
        assert_eq!(app.placements[0].x, 58, "a repeated travel is still absolute");
        // A press that reports travel already under way subtracts it, so the icon does not jump.
        app.end_icon_drag();
        app.begin_icon_drag(0, 10.0, 0.0);
        app.drag_icon_to(20.0, 0.0, 1.0);
        assert_eq!(app.placements[0].x, 68, "only the travel since the press counts");
        // Clamped the same way as a programmatic move.
        app.drag_icon_to(10_000.0, -10_000.0, 1.0);
        assert_eq!(app.placements[0].x, protocol::WIDTH_DOTS as i32 - ICON_DOTS as i32);
        assert_eq!(app.placements[0].y, 0);
    }

    #[test]
    fn an_unknown_or_empty_name_adds_no_placement() {
        let mut app = tall_plain_app();
        let bare = app.compose().unwrap();
        app.dirty = false;
        app.add_icon("not-an-icon");
        app.add_icon("");
        assert!(app.placements.is_empty(), "only vendored names are pinned");
        assert!(app.icon.is_empty(), "and the chip stays empty");
        assert!(!app.dirty, "nothing changed, so there is nothing to redraw");
        assert_eq!(app.compose().unwrap(), bare, "the ticket is byte-for-byte the same");
    }

    #[test]
    fn a_label_ticket_never_receives_a_placement() {
        let mut app = tall_plain_app();
        app.preferred_kind = Some(protocol::Kind::Label);
        let label = app.compose().unwrap();
        app.add_icon("star-fill");
        assert_eq!(app.placements.len(), 1, "the state keeps the pick");
        assert_eq!(app.compose().unwrap(), label, "but the label has no pictogram");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap(), &label, "and neither does the preview");
    }

    #[test]
    fn a_themed_pocket_ticket_gets_the_placement_once_and_no_slot_is_fed() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.text = TextEdit::new("hello");
        let bare = app.compose().unwrap();
        app.add_icon("heart-fill");
        let with = app.compose().unwrap();
        assert!(bare.height >= ICON_DEFAULT_Y as usize + ICON_DOTS as usize, "the receipt is tall enough");
        assert_eq!(with.height, bare.height, "no free row is stacked under the frame");
        assert!(added_ink(&bare, &with, ICON_DEFAULT_X, ICON_DEFAULT_Y) > 0, "the pinned icon is drawn over the theme");
        assert!(!app.theme_fields().contains_key("_icon.receipt"), "the app no longer feeds the slot");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap(), &with, "the preview matches the print");
    }

    #[test]
    fn theme_fields_carry_no_icon_slot_keys() {
        for theme in [Theme::Receipt, Theme::Coupon, Theme::Fridge] {
            let mut app = App::default();
            app.set_theme(theme);
            app.add_icon("heart-fill");
            let fields = app.theme_fields();
            assert!(
                fields.keys().all(|k| !k.starts_with("_icon")),
                "{:?} leaked an _icon key: {:?}",
                theme,
                fields.keys().filter(|k| k.starts_with("_icon")).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn placements_only_reach_pocket_text_tickets() {
        let mut app = App::default();
        app.add_icon("star-fill");
        let blank = app.compose().expect("a blank sheet");
        app.placements.clear();
        assert_eq!(app.compose().unwrap(), blank, "the blank sheet has no pictogram");

        app.add_icon("star-fill");
        app.code_text = TextEdit::new("https://example.com");
        app.mode = Mode::Codes;
        let code = app.compose().unwrap();
        app.placements.clear();
        assert_eq!(app.compose().unwrap(), code, "Codes has no pictogram");

        app.mode = Mode::Image;
        let image = app.compose().unwrap();
        app.add_icon("star-fill");
        assert_eq!(app.compose().unwrap(), image, "Image has no pictogram");
    }

    #[test]
    fn the_blank_plain_sheet_is_still_refused_at_print_time() {
        let (mut app, mut rx) = online_app();
        app.refresh();
        assert!(app.composed.is_ok(), "the blank sheet sits on the stage");
        app.print();
        assert_eq!(app.error.as_deref(), Some("nothing to print"));
        assert_eq!(app.printing, Printing::Idle);
        assert!(rx.try_recv().is_err(), "nothing was sent to the printer");
    }

    #[test]
    fn switching_mode_changes_what_is_composed() {
        let mut app = App::default();
        app.code_text = TextEdit::new("abc");
        app.mode = Mode::Codes;
        assert!(app.compose().is_ok());
        app.mode = Mode::Image;
        let sheet = app.compose().expect("no picture chosen: a blank sheet, not an error");
        assert!(sheet.height > render::TEETH, "the paper still stands out of the slot");
    }

    #[test]
    fn an_empty_code_is_a_blank_sheet_with_a_place_to_type_it() {
        let mut app = App { mode: Mode::Codes, ..App::default() };
        let sheet = app.compose().expect("a blank sheet, not an error");
        assert!(sheet.height > render::TEETH, "the paper stands out of the slot");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap().height, sheet.height, "the stage shows it");
        let code = app.regions.iter().find(|r| r.key == "_code").expect("the sheet says where the code goes");
        assert_eq!((code.x0, code.x1), (0, protocol::WIDTH_DOTS), "the full width is the code box");
        assert_eq!((code.y0, code.y1), (0, sheet.height), "and the whole sheet is");
        // Clicking the sheet starts the code box; the first character turns it into the real code.
        app.edit_region("_code");
        assert_eq!(app.editing.as_deref(), Some("_code"));
        assert!(app.code_text.focused);
        app.code_text = TextEdit::new("A");
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap().height, render::code("A", app.code_opts).unwrap().height);
        assert_eq!(app.editing.as_deref(), Some("_code"), "the box stays up while the code is typed");
    }

    #[test]
    fn no_picture_is_a_blank_sheet_with_nothing_to_type_on() {
        let mut app = App { mode: Mode::Image, ..App::default() };
        let sheet = app.compose().expect("a blank sheet, not an error");
        assert!(sheet.height > render::TEETH, "the paper stands out of the slot");
        app.refresh();
        assert!(app.composed.is_ok(), "the stage shows it");
        assert!(app.regions.is_empty(), "the picture comes from the panel, not the paper");
    }

    #[test]
    fn an_empty_terminal_is_a_blank_sheet_with_nothing_to_type_on() {
        let mut app = App { mode: Mode::Terminal, ..App::default() };
        let sheet = app.compose().expect("a blank sheet, not an error");
        assert!(sheet.height > render::TEETH, "the paper stands out of the slot");
        app.refresh();
        assert!(app.composed.is_ok(), "the stage shows it");
        assert!(app.regions.is_empty(), "the lines arrive from the pipe, not the paper");
    }

    #[test]
    fn the_space_after_is_blank_rows_at_the_bottom_and_nothing_at_zero() {
        let content = render::text("hello", TextOpts::default()).unwrap();
        println!("a ticket is {} rows high; with 10 mm of blank paper below it, {} rows", content.height, with_space_after(content.clone(), 10).height);
        assert_eq!(with_space_after(content.clone(), 0), content, "0 mm changes nothing");
        let spaced = with_space_after(content.clone(), 10);
        assert_eq!(spaced.height, content.height + 10 * render::DOTS_PER_MM, "10 mm of paper below");
        assert_eq!(&spaced.data[..content.data.len()], &content.data[..], "the print itself is untouched");
        assert!(spaced.data[content.data.len()..].iter().all(|b| *b == 0), "and the rows below it are blank");
        let capped = with_space_after(content.clone(), 200);
        assert_eq!(capped.height, content.height + render::MAX_SPACE_MM as usize * render::DOTS_PER_MM, "more than the cap is cut to the cap");
    }

    #[test]
    fn the_saved_cap_on_the_blank_paper_is_the_printers_cap() {
        assert_eq!(settings::MAX_SPACE_MM, render::MAX_SPACE_MM, "the settings file cannot ask for more paper than the renderer");
    }

    #[test]
    fn text_and_codes_get_the_blank_paper_below_through_the_preview() {
        let composed = |space: u8, mode: Mode, body: &str| {
            let mut app = App { space_after: space, mode, ..App::default() };
            match mode {
                Mode::Text => app.text = TextEdit::new(body),
                Mode::Codes => app.code_text = TextEdit::new(body),
                _ => {}
            }
            app.refresh();
            app.composed.as_ref().expect("a ticket, not an error").clone()
        };
        for (mode, body) in [(Mode::Text, "hello"), (Mode::Codes, "https://example.com")] {
            let bare = composed(0, mode, body);
            let spaced = composed(10, mode, body);
            assert_eq!(spaced.height, bare.height + 10 * render::DOTS_PER_MM, "{mode:?}: 10 mm of blank paper below");
            let pad = 10 * render::DOTS_PER_MM * protocol::WIDTH_BYTES;
            assert_eq!(&spaced.data[..bare.data.len()], &bare.data[..], "{mode:?}: nothing else moves");
            assert!(spaced.data[bare.data.len()..].iter().all(|b| *b == 0), "{mode:?}: the rows below are blank paper");
            assert_eq!(spaced.data.len() - bare.data.len(), pad, "{mode:?}: and all of it is there");
        }
    }

    #[test]
    fn a_blank_sheet_is_never_padded() {
        for mode in [Mode::Text, Mode::Image, Mode::Codes, Mode::Terminal] {
            let mut app = App { space_after: 20, mode, ..App::default() };
            app.refresh();
            let sheet = app.compose().expect("a blank sheet, not an error");
            assert_eq!(app.composed.as_ref().unwrap().height, sheet.height, "{mode:?}: no job, no blank paper after it");
        }
    }

    #[test]
    fn the_blank_paper_below_a_print_is_sent_too() {
        let sent = |space: u8| {
            let (mut app, mut rx) = online_app();
            app.space_after = space;
            app.text = TextEdit::new("hello");
            app.refresh();
            app.print();
            let Ok(Cmd::Print(packets)) = rx.try_recv() else { panic!("a print") };
            packets.iter().map(Vec::len).sum::<usize>()
        };
        let bare = sent(0);
        let spaced = sent(10);
        assert!(spaced >= bare + 10 * render::DOTS_PER_MM * protocol::WIDTH_BYTES, "the blank rows reach the printer: {bare} then {spaced} bytes");
    }

    #[test]
    fn the_blank_sheets_of_the_other_tabs_are_still_refused_at_print_time() {
        for mode in [Mode::Image, Mode::Codes, Mode::Terminal] {
            let (mut app, mut rx) = online_app();
            app.mode = mode;
            app.refresh();
            assert!(app.composed.is_ok(), "{mode:?}: the sheet sits on the stage");
            assert!(!app.can_print(), "{mode:?}: the button is off");
            app.print();
            assert!(app.error.is_some(), "{mode:?}: the press says why");
            assert_eq!(app.printing, Printing::Idle, "{mode:?}: a refused print leaves the lifecycle alone");
            assert!(rx.try_recv().is_err(), "{mode:?}: nothing was sent to the printer");
        }
    }

    fn online_app() -> (App, tokio::sync::mpsc::UnboundedReceiver<Cmd>) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        (App { cmd: Some(tx), link: Link::Online("p".into()), ..App::default() }, rx)
    }

    #[test]
    fn review_mode_refuses_every_command_at_the_send_gate() {
        let (mut app, mut rx) = online_app();
        app.review_mode = true;
        for cmd in [Cmd::Connect(None), Cmd::Disconnect, Cmd::Refresh, Cmd::Scan, Cmd::Print(vec![])] {
            assert!(!app.send(cmd), "the review gate refuses every command");
        }
        assert!(rx.try_recv().is_err(), "not one command reached the worker");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("Review mode")), "{:?}", app.error);
        assert_eq!(app.status, REVIEW_STATUS);
    }

    #[test]
    fn a_refused_scan_or_connect_does_not_leave_a_stuck_pill_in_review_mode() {
        let (mut app, mut rx) = online_app();
        app.review_mode = true;
        app.preferred = Some("p".into());

        app.scan_printers();
        assert!(!app.scanning, "no worker will clear the flag, so never raise it");
        assert!(rx.try_recv().is_err(), "the scan never reached a worker");

        app.connect();
        assert_ne!(app.link, Link::Connecting, "a refused Connect must not read Connecting…");
        assert_eq!(app.link, Link::Offline);
        assert!(rx.try_recv().is_err(), "the connect never reached a worker");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("Review mode")));
    }

    #[test]
    fn review_mode_silences_every_printing_entry_point() {
        let (mut app, mut rx, dir) = gallery_app("review", true, true);
        app.review_mode = true;
        app.preferred = Some("p".into());
        app.text = TextEdit::new("hello");
        app.refresh();
        let bitmap = app.composed.clone().expect("a real ticket: without the gate this would print");
        app.term.push("a line to print", Instant::now());
        write_png(&dir.join("new.png"));
        app.gallery.queue.push_back(dir.join("new.png"));

        app.print();
        assert!(app.press_at.is_none(), "even the button's press is not recorded");
        app.send_bitmap(&bitmap, 1, protocol::TEAR_OFF_DOTS, 0);
        app.flush_terminal(protocol::TEAR_OFF_DOTS);
        app.drain_gallery_queue();
        app.connect();
        app.scan_printers();
        app.refresh_info();
        app.disconnect();

        assert!(rx.try_recv().is_err(), "no Connect, Disconnect, Refresh, Scan or Print reached the worker");
        assert_eq!(app.printing, Printing::Idle, "no job was ever handed over");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normal_mode_still_sends_a_print_job() {
        let (mut app, mut rx) = online_app();
        assert!(!app.review_mode, "the gate is off in a normal run");
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "a normal click still prints");
        assert_eq!(app.printing, Printing::Sending);
    }

    #[test]
    fn review_mode_skips_the_persistence_closure() {
        let (mut app, _rx) = online_app();
        app.review_mode = true;
        let mut persisted = false;
        app.persist(|_| persisted = true);
        assert!(!persisted, "review mode never runs the write closure");

        app.review_mode = false;
        app.persist(|_| persisted = true);
        assert!(persisted, "a normal run still persists");
    }

    #[test]
    fn review_mode_changes_settings_in_memory_without_arming_the_watcher() {
        let _settings_guard = settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (mut app, _rx) = online_app();
        app.review_mode = true;
        let palette = app.palette;
        let fx = app.fx_on;
        let next = *crate::style::PaletteId::ALL.iter().find(|p| **p != palette).unwrap();
        app.set_palette(next);
        app.set_effects(!fx);
        app.set_auto_print(true);

        assert_ne!(app.palette, palette, "the palette still changes on screen");
        assert_ne!(app.fx_on, fx, "effects still change on screen");
        assert!(app.dirty, "the window is still repainted");
        assert!(!app.gallery.auto, "clicking auto-print never arms the watched folder in review mode");
    }

    #[test]
    fn review_banner_is_reaffirmed_but_keeps_a_later_real_error() {
        let (mut app, _rx) = online_app();
        app.review_mode = true;
        app.error = None;
        reaffirm_and_check(&mut app, Some(REVIEW_STATUS), "the banner is named at startup");

        // A bubble press clears `error` and can scramble `status`; poll reaffirms both.
        app.error = None;
        app.status = "something else".into();
        reaffirm_and_check(&mut app, Some(REVIEW_STATUS), "a cleared banner comes back");

        // A genuine error written afterwards must not be replaced by the mode line.
        app.error = Some("a real problem".into());
        reaffirm_and_check(&mut app, Some("a real problem"), "a later genuine error survives");

        app.review_mode = false;
        app.error = None;
        app.reaffirm_review_banner();
        assert!(app.error.is_none(), "a normal run leaves errors alone");
    }

    fn reaffirm_and_check(app: &mut App, expected: Option<&str>, why: &str) {
        app.reaffirm_review_banner();
        assert_eq!(app.error.as_deref(), expected, "{why}");
        assert_eq!(app.status, REVIEW_STATUS, "the footer still names the mode");
    }

    #[test]
    fn the_first_scan_tries_one_printer_even_with_none_remembered() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        let t0 = Instant::now();
        // Nothing remembered: the first scan still goes and asks the worker to pick.
        assert!(app.tick_connection(t0).is_some(), "a fresh install with nothing remembered goes looking");
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(None))), "the worker is sent to choose the first printer it finds");
        app.connect();
        assert_eq!(app.link, Link::Offline, "connect() without a pick sends nothing either");
        assert_eq!(app.status, "Choose a printer");
        assert!(rx.try_recv().is_err(), "connect() without a pick sends nothing either");
    }

    #[test]
    fn the_startup_chooser_opens_the_printer_space() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        app.startup_chooser();
        assert!(app.drawer_open, "the drawer opens by itself");
        assert_eq!(app.drawer_space, DrawerSpace::Printer, "on the printer list, not the themes");
        assert!(app.scanning, "and a scan is under way");
        assert!(matches!(rx.try_recv(), Ok(Cmd::Scan)), "the scan reaches the worker");
        assert!(app.preferred.is_none());
        assert_eq!(app.link, Link::Offline, "opening the chooser connects nothing");
    }

    #[test]
    fn the_app_connects_to_the_chosen_printer_and_retries_after_a_miss() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), preferred: Some("Mini Pocket Printer_BLE".into()), preferred_kind: Some(protocol::Kind::Pocket), ..App::default() };
        let t0 = Instant::now();
        assert!(app.tick_connection(t0).is_some());
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "Mini Pocket Printer_BLE"),
            "the chosen printer, never another");
        assert_eq!(app.link, Link::Connecting);
        assert!(app.tick_connection(t0).is_none(), "no second scan while one runs");

        app.apply(Event::Error("Printer not found".into()));
        assert_eq!(app.link, Link::Offline);
        assert!(app.tick_connection(Instant::now()).is_some());
        assert!(rx.try_recv().is_err(), "too soon to retry");
        let later = Instant::now() + std::time::Duration::from_secs(13);
        app.tick_connection(later);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "Mini Pocket Printer_BLE"),
            "retries after a pause, on the same device");
    }

    #[test]
    fn pressing_disconnect_stops_the_automatic_connection_until_connect_is_pressed() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App {
            cmd: Some(tx),
            preferred: Some("Mini Pocket Printer_BLE".into()),
            preferred_kind: Some(protocol::Kind::Pocket),
            link: Link::Online("Mini Pocket Printer_BLE".into()),
            ..App::default()
        };
        app.disconnect();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Disconnect)));
        app.apply(Event::Disconnected);
        let later = Instant::now() + std::time::Duration::from_secs(60);
        assert!(app.tick_connection(later).is_none());
        assert!(rx.try_recv().is_err(), "the user wanted it off");
        app.connect();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "Mini Pocket Printer_BLE"));
    }

    #[test]
    fn preferring_a_label_printer_remembers_it_and_refuses_a_pocket_theme() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.prefer("ML Printer_BLE", protocol::Kind::Label);
        assert_eq!(app.preferred.as_deref(), Some("ML Printer_BLE"));
        assert_eq!(app.preferred_kind, Some(protocol::Kind::Label));
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "ML Printer_BLE"),
            "the pick is what the worker connects to");
        // A pocket theme put back on a label head is refused: that head prints pictures, or its
        // own label themes. (The pick itself brings a label theme; see the connect test below.)
        app.set_theme(Theme::Receipt);
        app.link = Link::Online("ML Printer_BLE".into());
        app.print();
        assert_eq!(app.error.as_deref(), Some(voice::label_pictures_only()));
        assert_eq!(app.printing, Printing::Idle, "a refused print leaves the lifecycle alone");
        assert!(rx.try_recv().is_err(), "a label printer gets no job");
    }

    #[test]
    fn connecting_to_a_label_printer_picks_a_label_theme() {
        // A plain app starts on a pocket theme, which that head can only draw as a blank tag.
        let mut app = App::default();
        assert_eq!((app.theme, app.theme.target()), (Theme::Plain, render::Target::Pocket));
        app.apply(Event::Connected("ML Printer_BLE".into(), None));
        assert_eq!(app.theme, Theme::LabelAddress, "the label printer gets a theme its tag can hold");
        app.refresh();
        assert!(app.composed.is_ok(), "{:?}", app.composed.as_ref().err());
        assert!(app.can_print(), "a label theme is a job that head can print");
        assert!(!app.shows_blank_sheet(), "the stage shows the ticket, not an empty tag");

        // An explicit pick does the same, before the link is even up; a pocket pick changes nothing.
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut picked = App { cmd: Some(tx), ..App::default() };
        picked.prefer("ML Printer_BLE", protocol::Kind::Label);
        assert_eq!(picked.theme, Theme::LabelAddress);
        picked.prefer("Mini Pocket Printer_BLE", protocol::Kind::Pocket);
        assert_eq!(picked.theme, Theme::Plain, "a pocket pick drops the label theme: see the going-back test");
    }

    #[test]
    fn a_chosen_label_theme_is_kept_on_connect() {
        let mut app = App::default();
        app.set_theme(Theme::LabelGift);
        app.apply(Event::Connected("ML Printer_BLE".into(), None));
        assert_eq!(app.theme, Theme::LabelGift, "a label theme the user chose is never swapped");

        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut picked = App { cmd: Some(tx), ..App::default() };
        picked.set_theme(Theme::LabelName);
        picked.prefer("ML Printer_BLE", protocol::Kind::Label);
        assert_eq!(picked.theme, Theme::LabelName, "the explicit pick keeps it too");
    }

    #[test]
    fn going_back_to_a_pocket_printer_leaves_the_label_theme() {
        // A label theme on a 384-dot head: `compose` would draw the 112-dot tag in a corner and
        // the rest of the ticket would be white. The link is what tells the app the head changed.
        let mut app = App::default();
        app.set_theme(Theme::LabelGift);
        app.apply(Event::Connected("ML Printer_BLE".into(), None));
        assert_eq!(app.theme, Theme::LabelGift, "still the label theme on its own printer");

        app.apply(Event::Connected("Mini Pocket Printer_BLE".into(), Some(-50)));
        assert_eq!(app.theme.target(), render::Target::Pocket, "the label theme gives way");
        assert_eq!(app.theme, Theme::Plain, "a plain pocket ticket, keeping what was typed");
        app.text = TextEdit::new("hello");
        app.refresh();
        assert_eq!(app.composed.as_ref().map(|b| b.width), Ok(protocol::WIDTH_DOTS), "a 384-dot ticket again");
        assert!(app.can_print(), "and a pocket head can print it");

        // The explicit pick does the same, before the link is even up.
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut picked = App { cmd: Some(tx), ..App::default() };
        picked.set_theme(Theme::LabelParcel);
        picked.prefer("ML Printer_BLE", protocol::Kind::Label);
        assert_eq!(picked.theme, Theme::LabelParcel, "a label pick keeps the label theme");
        picked.prefer("Mini Pocket Printer_BLE", protocol::Kind::Pocket);
        assert_eq!(picked.theme, Theme::Plain, "a pocket pick brings a pocket theme back");
    }

    #[test]
    fn a_label_theme_is_kept_within_the_label_printer() {
        // Reconnecting, a lost link, a repeat pick: as long as the head is the label printer, the
        // label theme stays. Only the kind of the device decides, never the number of connects.
        let mut app = App::default();
        app.set_theme(Theme::LabelPlant);
        app.apply(Event::Connected("ML Printer_BLE".into(), Some(-60)));
        app.apply(Event::Disconnected);
        app.apply(Event::Connected("ML Printer_BLE".into(), None));
        assert_eq!(app.theme, Theme::LabelPlant, "the tag survives a reconnect");

        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut picked = App { cmd: Some(tx), ..App::default() };
        picked.set_theme(Theme::LabelParcel);
        picked.prefer("ML Printer_BLE", protocol::Kind::Label);
        picked.prefer("ML Printer_BLE", protocol::Kind::Label);
        assert_eq!(picked.theme, Theme::LabelParcel, "a repeat pick of the same head changes nothing");
        picked.apply(Event::Connected("ML Printer_BLE".into(), None));
        assert_eq!(picked.theme, Theme::LabelParcel, "and the connect after it keeps it too");
        assert_eq!(picked.theme.target(), render::Target::Label);
    }

    #[test]
    fn a_picked_label_printer_cannot_print_a_text_ticket() {
        let (mut app, _rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.preferred_kind = Some(protocol::Kind::Label);
        assert!(!app.can_print(), "a text ticket cannot print on a label printer");
        app.mode = Mode::Image;
        app.source = Some(render::Source::from_image(
            "t",
            image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([90, 90, 90, 255]))),
        ));
        app.refresh();
        assert!(app.can_print(), "a picture can print on a label printer");
        app.preferred_kind = None;
        assert!(app.can_print(), "a pocket printer can print it too");
    }

    #[test]
    fn preferring_a_pocket_printer_does_not_block_a_print() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.prefer("Mini Pocket Printer_BLE", protocol::Kind::Pocket);
        assert_eq!(app.preferred.as_deref(), Some("Mini Pocket Printer_BLE"));
        assert_eq!(app.preferred_kind, Some(protocol::Kind::Pocket));
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "Mini Pocket Printer_BLE"));
        app.link = Link::Online("Mini Pocket Printer_BLE".into());
        app.print();
        assert!(app.error.is_none(), "{:?}", app.error);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "a pocket printer gets the job");
    }

    #[test]
    fn a_printer_that_disappears_leaves_the_link_off() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App {
            cmd: Some(tx),
            preferred: Some("ML Printer_BLE".into()),
            preferred_kind: Some(protocol::Kind::Label),
            link: Link::Online("ML Printer_BLE".into()),
            ..App::default()
        };
        app.apply(Event::Disconnected);
        assert_eq!(app.link, Link::Offline);
        assert_eq!(app.preferred.as_deref(), Some("ML Printer_BLE"), "the pick is kept, never swapped for another printer");
        // It tries that device again, never the strongest Pocket of a scan.
        let later = Instant::now() + std::time::Duration::from_secs(13);
        app.tick_connection(later);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Connect(Some(id))) if id == "ML Printer_BLE"));
    }

    #[test]
    fn device_info_and_signal_are_kept_and_cleared_with_the_link() {
        let mut app = App::default();
        app.apply(Event::Connected("Mini Pocket Printer_BLE".into(), Some(-51)));
        assert_eq!(app.status, "Connected to Mini Pocket Printer_BLE (-51 dBm)");
        app.apply(Event::Info(DeviceInfo { model: Some("A2Y".into()), battery: Some(98), ..DeviceInfo::default() }));
        assert_eq!((app.battery, app.info.model.as_deref()), (Some(98), Some("A2Y")));
        app.apply(Event::Disconnected);
        assert_eq!((app.battery, app.info.model.as_deref(), app.rssi), (None, None, None));
    }

    #[test]
    fn a_one_shot_print_from_the_command_line_is_sent_and_answered() {
        let (mut app, mut rx) = online_app();
        let (reply, mut answer) = tokio::sync::oneshot::channel();
        app.handle_ipc(IpcMsg::Once { text: "\x1b[32mhello\x1b[0m\n".into(), force: false, reply }, Instant::now());
        assert!(answer.try_recv().unwrap().starts_with("OK"));
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
    }

    #[test]
    fn a_one_shot_print_is_refused_when_offline_busy_or_huge() {
        let ask = |app: &mut App, text: &str, force: bool| {
            let (reply, mut answer) = tokio::sync::oneshot::channel();
            app.handle_ipc(IpcMsg::Once { text: text.into(), force, reply }, Instant::now());
            answer.try_recv().unwrap()
        };
        let mut offline = App::default();
        assert!(ask(&mut offline, "x", false).contains("not connected"));
        let (mut busy, _rx) = online_app();
        busy.printing = Printing::Sending;
        assert!(ask(&mut busy, "x", false).contains("busy"));
        let (mut app, _rx) = online_app();
        let long = "line\n".repeat(400);
        assert!(ask(&mut app, &long, false).contains("--force"));
        assert!(ask(&mut app, &long, true).starts_with("OK"));
    }

    #[test]
    fn the_oneshot_refuses_a_label_printer() {
        let (mut app, mut rx) = online_app();
        app.preferred_kind = Some(protocol::Kind::Label);
        let reply = app.print_once("hi", false);
        assert!(reply.starts_with("ERR"), "{reply}");
        assert!(reply.contains(voice::label_unprintable()), "{reply}");
        assert!(rx.try_recv().is_err(), "nothing was sent to the printer");
    }

    #[test]
    fn a_print_is_refused_while_offline_and_nothing_is_queued() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), ..App::default() };
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert_eq!(app.printing, Printing::Idle, "a refused print leaves the lifecycle alone");
        assert!(rx.try_recv().is_err(), "offline: no job reaches the worker");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("not connected")), "{:?}", app.error);
    }

    #[test]
    fn an_empty_ticket_is_refused_at_print_time_but_a_blank_form_still_prints() {
        let (mut app, mut rx) = online_app();
        app.set_theme(Theme::Receipt);
        app.text = TextEdit::new("");
        app.refresh();
        assert!(app.composed.is_ok(), "an emptied text box keeps the ticket on screen");
        app.print();
        assert_eq!(app.error.as_deref(), Some("nothing to print"));
        assert_eq!(app.printing, Printing::Idle, "a refused print leaves the lifecycle alone");
        assert!(rx.try_recv().is_err(), "an empty ticket sends no job");

        // A silly form prints blank: it is meant to be filled in by hand.
        let (mut form, mut rx) = online_app();
        form.set_theme(Theme::Complaint);
        form.text = TextEdit::new("");
        form.refresh();
        assert!(form.composed.is_ok());
        form.print();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "a blank form prints");
        assert!(form.error.is_none(), "{:?}", form.error);
    }

    #[test]
    fn a_second_print_is_refused_while_one_is_sending_or_running() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert_eq!(app.printing, Printing::Sending);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "the first job went out");
        app.print();
        assert_eq!(app.printing, Printing::Sending, "the refused press changed nothing");
        assert!(rx.try_recv().is_err(), "no second job queued");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("busy")), "{:?}", app.error);

        app.apply(Event::Progress(0.4));
        assert_eq!(app.printing, Printing::Running { progress: 0.4 });
        app.error = None;
        app.print();
        assert!(rx.try_recv().is_err(), "still running: nothing queued either");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("busy")));

        // The Terminal tab's Print goes through the same guard.
        app.mode = Mode::Terminal;
        app.term.push("line", Instant::now());
        app.error = None;
        app.print();
        assert!(rx.try_recv().is_err(), "a terminal print waits for the running job");
        assert!(app.error.as_deref().is_some_and(|e| e.contains("busy")));
    }

    #[test]
    fn a_print_walks_from_sending_to_running_to_done_with_the_clock_stamp() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert_eq!(app.printing, Printing::Sending);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
        assert!(app.printing.is_busy());
        app.apply(Event::Progress(0.25));
        assert_eq!(app.printing, Printing::Running { progress: 0.25 });
        assert_eq!(app.printing.progress(), 0.25);
        app.clock = 9.5;
        app.apply(Event::PrintDone);
        assert_eq!(app.printing, Printing::Done { at: 9.5 });
        assert_eq!(app.printing.done_at(), Some(9.5));
        assert!(!app.printing.is_busy(), "the printer is free again");
    }

    #[test]
    fn a_print_that_fails_ends_in_failed() {
        let (mut app, _rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        app.clock = 4.0;
        app.apply(Event::Error("paper jam".into()));
        assert_eq!(app.printing, Printing::Failed { at: 4.0 });
        assert!(!app.printing.is_busy() && app.printing.done_at().is_none());
        // An error with no job running (a scan that found nothing) belongs to the link.
        app.printing = Printing::Idle;
        app.apply(Event::Error("Printer not found".into()));
        assert_eq!(app.printing, Printing::Idle, "and leaves the Print button available");
    }

    #[test]
    fn a_failed_print_does_not_block_the_next_one_once_online() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
        app.apply(Event::Error("paper jam".into()));
        assert!(matches!(app.printing, Printing::Failed { .. }));
        assert!(app.can_print(), "a failure does not disable the button");
        app.print();
        assert_eq!(app.printing, Printing::Sending, "the next job goes out");
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
    }

    #[test]
    fn a_link_that_drops_mid_print_starts_idle_again_when_it_comes_back() {
        let (mut app, _rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        app.apply(Event::Disconnected);
        assert!(matches!(app.printing, Printing::Failed { .. }), "the job died with the link");
        app.apply(Event::Connected("p".into(), None));
        assert_eq!(app.printing, Printing::Idle, "a fresh link is a fresh start");
        assert!(app.can_print());
        // A finished job keeps its stamp: the effects still die down after it.
        app.printing = Printing::Done { at: 3.0 };
        app.apply(Event::Connected("p".into(), None));
        assert_eq!(app.printing, Printing::Done { at: 3.0 });
    }

    #[test]
    fn a_print_cannot_start_while_one_is_sending_or_running() {
        let (mut app, mut rx) = online_app();
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert_eq!(app.printing, Printing::Sending);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
        assert!(!app.can_print(), "sending: the button is off");
        app.apply(Event::Progress(0.3));
        assert!(!app.can_print(), "running: still off");
        app.print();
        assert!(rx.try_recv().is_err(), "and nothing is queued behind the running job");
    }

    #[test]
    fn the_live_terminal_refuses_a_label_printer() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.term.push("x", Instant::now());
        app.flush_terminal(protocol::TEAR_OFF_DOTS);
        assert_eq!(app.error.as_deref(), Some(voice::label_unprintable()));
        assert!(rx.try_recv().is_err(), "nothing was sent to the printer");
    }

    #[test]
    fn a_link_on_a_label_printer_refuses_a_text_ticket_at_print_time() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.text = TextEdit::new("hello");
        app.refresh();
        assert!(!app.can_print(), "a text ticket cannot print on a label printer");
        app.print();
        assert_eq!(app.error.as_deref(), Some(voice::label_pictures_only()));
        assert_eq!(app.printing, Printing::Idle, "a refused print leaves the lifecycle alone");
        assert!(rx.try_recv().is_err(), "a label printer gets no job");
    }

    #[test]
    fn a_text_tab_on_a_label_printer_shows_a_blank_label() {
        let (mut app, _rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        // A theme with text in its box: had `refresh` gone through the pocket render, the stage
        // would hold a 384-dot ticket instead of the label.
        app.set_theme(Theme::Receipt);
        app.mode = Mode::Text;
        app.refresh();
        let sheet = app.composed.as_ref().expect("the label sits on the stage");
        assert_eq!((sheet.width, sheet.height), (render::LABEL_WIDTH, render::LABEL_HEIGHT), "the pocket theme must not reach a label printer");
        assert!(app.shows_blank_sheet(), "the blank label is no job: it leaves no paper after it");
        assert!(app.regions.is_empty(), "a label has nothing to write on: {:#?}", app.regions);
    }

    #[test]
    fn a_blank_label_gets_no_full_width_write_box() {
        let (mut app, _rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        // Plain with an empty box is the case that used to push a 384-dot `body` region onto the
        // stage: on a label printer the sheet is 112 dots wide, and `compose` ignores that text.
        app.theme = Theme::Plain;
        app.text = TextEdit::new("");
        app.mode = Mode::Text;
        app.refresh();
        assert_eq!(app.composed.as_ref().map(|b| (b.width, b.height)), Ok((render::LABEL_WIDTH, render::LABEL_HEIGHT)), "still the blank label");
        assert!(!app.regions.iter().any(|r| r.x1 == protocol::WIDTH_DOTS), "no 384-dot write box on a 112-dot label: {:#?}", app.regions);
        assert!(app.regions.is_empty(), "and nothing else is writable there: {:#?}", app.regions);
    }

    #[test]
    fn a_label_theme_prints_from_the_text_tab() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.set_theme(Theme::LabelAddress);
        // A tag is drawn from its fields; the text box is not on it, so an emptied box is no
        // reason to refuse the job.
        app.text = TextEdit::new("");
        app.edit_for("to").replace_text("Alex Dupont");
        app.refresh();
        {
            let label = app.composed.as_ref().expect("the tag sits on the stage");
            assert_eq!((label.width, label.height), (render::LABEL_WIDTH, render::LABEL_HEIGHT), "the label theme draws the 112-dot tag");
            assert!(label.data.iter().any(|b| *b != 0), "the tag carries its fields");
            assert!(!app.shows_blank_sheet(), "a label theme is a job, not the blank label");
            assert!(app.can_print(), "a label theme can print on the label printer");
        }
        app.print();
        assert!(app.error.is_none(), "{:?}", app.error);
        let Ok(Cmd::Print(job)) = rx.try_recv() else { panic!("a label print") };
        assert_eq!(job, protocol::label_job(app.composed.as_ref().unwrap(), app.density_level()));
        assert!(rx.try_recv().is_err(), "one label only");
    }

    #[test]
    fn a_pocket_theme_still_refused_on_a_label_printer() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.set_theme(Theme::Receipt);
        app.refresh();
        assert_eq!(app.composed.as_ref().map(|b| (b.width, b.height)), Ok((render::LABEL_WIDTH, render::LABEL_HEIGHT)), "a pocket theme is no label");
        assert!(!app.can_print(), "a pocket theme cannot print on a label printer");
        app.print();
        assert_eq!(app.error.as_deref(), Some(voice::label_pictures_only()));
        assert_eq!(app.printing, Printing::Idle, "a refused print leaves the lifecycle alone");
        assert!(rx.try_recv().is_err(), "a label printer gets no job");
    }

    #[test]
    fn the_label_printer_refusal_cuts_the_terminal_debt() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        let t0 = Instant::now();
        app.term.push("building the thing…", t0);
        assert!(app.term.due(t0 + term::IDLE), "the buffer owes a batch before the refusal");
        app.flush_terminal(protocol::TEAR_OFF_DOTS);
        assert_eq!(app.error.as_deref(), Some(voice::label_unprintable()));
        assert_eq!(app.term.unprinted(), 0, "the refused buffer no longer owes");
        assert!(!app.term.due(t0 + term::IDLE), "the tick must not ask for the same batch again");
        assert!(app.tick_terminal(t0 + term::IDLE).is_none(), "no further flush is scheduled");
        assert!(rx.try_recv().is_err(), "nothing was sent to the printer");
    }

    #[test]
    fn the_feed_only_tick_on_a_label_printer_sends_nothing_and_cuts_the_debt() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.term.owes_feed = true;
        assert!(app.tick_terminal(Instant::now()).is_none(), "the feed-only tick asks for nothing on a label printer");
        assert!(!app.term.owes_feed, "the feed debt is cut on a label printer");
        assert!(rx.try_recv().is_err(), "no feed job was sent to the label printer");
    }

    #[test]
    fn a_gallery_picture_is_not_printed_on_a_label_printer() {
        let (mut app, mut rx, dir) = gallery_app("label", true, true);
        app.link = Link::Online("ML Printer_BLE".into());
        let t0 = Instant::now();
        app.tick_gallery(t0);
        write_png(&dir.join("new.png"));
        app.tick_gallery(t0 + gallery::SCAN_EVERY);
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 2);
        assert!(rx.try_recv().is_err(), "a label printer gets no gallery job");
        assert_eq!(app.gallery.queue.len(), 1, "the queue is left alone on a label printer");
        assert_eq!(app.gallery.auto_printed, 0, "a label printer is never auto-printed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_label_printer_prints_a_picture_as_one_label() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.mode = Mode::Image;
        app.source = Some(render::Source::from_image(
            "t",
            image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([90, 90, 90, 255]))),
        ));
        app.refresh();
        app.print();
        assert!(app.error.is_none(), "{:?}", app.error);
        let Ok(Cmd::Print(job)) = rx.try_recv() else { panic!("a label print") };
        assert_eq!(job, protocol::label_job(app.composed.as_ref().unwrap(), app.density_level()));
        assert!(rx.try_recv().is_err(), "one label only");
    }

    #[test]
    fn a_label_printer_refuses_a_text_ticket() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.text = TextEdit::new("hello");
        app.refresh();
        app.print();
        assert_eq!(app.error.as_deref(), Some(voice::label_pictures_only()));
        assert_eq!(app.printing, Printing::Idle);
        assert!(rx.try_recv().is_err(), "nothing was sent");
    }

    #[test]
    fn a_label_print_ignores_the_copies_setting() {
        let (mut app, mut rx) = online_app();
        app.link = Link::Online("ML Printer_BLE".into());
        app.mode = Mode::Image;
        app.copies = 4;
        app.source = Some(render::Source::from_image(
            "t",
            image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([90, 90, 90, 255]))),
        ));
        app.refresh();
        app.print();
        let Ok(Cmd::Print(job)) = rx.try_recv() else { panic!("a label print") };
        assert_eq!(job, protocol::label_job(app.composed.as_ref().unwrap(), app.density_level()));
        assert!(rx.try_recv().is_err(), "copies ignored: one label");
    }

    #[test]
    fn a_pocket_printer_still_prints_with_the_pocket_job() {
        let (mut app, mut rx) = online_app();
        app.mode = Mode::Image;
        app.source = Some(render::Source::from_image(
            "t",
            image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([90, 90, 90, 255]))),
        ));
        app.refresh();
        app.print();
        let Ok(Cmd::Print(job)) = rx.try_recv() else { panic!("a pocket print") };
        let bitmap = app.composed.as_ref().unwrap();
        let spaced = with_space_after(bitmap.trimmed(protocol::EDGE_DOTS), app.space_after);
        assert_eq!(job, protocol::job_with_feed(&spaced, app.density_level(), protocol::TEAR_OFF_DOTS));
    }

    #[test]
    fn live_lines_print_after_a_pause_and_only_once() {
        let (mut app, mut rx) = online_app();
        let t0 = Instant::now();
        app.handle_ipc(IpcMsg::Live(true), t0);
        app.handle_ipc(IpcMsg::Line("building…".into()), t0);
        assert!(app.tick_terminal(t0).is_some(), "too early: asks to be called again");
        assert!(rx.try_recv().is_err());
        app.tick_terminal(t0 + term::IDLE);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
        app.printing = Printing::Idle;
        assert!(app.tick_terminal(t0 + term::IDLE * 2).is_none());
        assert!(rx.try_recv().is_err(), "nothing new, nothing printed");
    }

    fn feed_dots(job: &[Vec<u8>]) -> Option<u8> {
        job.iter().find(|c| c.len() == 3 && c[..2] == [0x1B, 0x4A]).map(|c| c[2])
    }

    #[test]
    fn live_batches_join_up_and_the_paper_advances_once_when_the_stream_ends() {
        let (mut app, mut rx) = online_app();
        let t0 = Instant::now();
        app.handle_ipc(IpcMsg::Live(true), t0);
        app.handle_ipc(IpcMsg::Line("one".into()), t0);
        app.tick_terminal(t0 + term::IDLE);
        let Ok(Cmd::Print(first)) = rx.try_recv() else { panic!("no batch") };
        assert_eq!(feed_dots(&first), None, "no white gap between batches");
        app.printing = Printing::Idle;

        app.handle_ipc(IpcMsg::Line("two".into()), t0 + term::IDLE);
        app.tick_terminal(t0 + term::IDLE * 3);
        let Ok(Cmd::Print(second)) = rx.try_recv() else { panic!("no second batch") };
        assert_eq!(feed_dots(&second), None);
        app.printing = Printing::Idle;

        app.handle_ipc(IpcMsg::Live(false), t0 + term::IDLE * 3);
        app.tick_terminal(t0 + term::IDLE * 4);
        let Ok(Cmd::Print(end)) = rx.try_recv() else { panic!("no closing feed") };
        assert_eq!(feed_dots(&end), Some(protocol::TEAR_OFF_DOTS), "one tear-off at the end");
        app.printing = Printing::Idle;
        app.tick_terminal(t0 + term::IDLE * 5);
        assert!(rx.try_recv().is_err(), "and only one");
    }

    #[test]
    fn live_terminal_opts_have_no_vertical_margin() {
        let app = App::default();
        assert_eq!(app.terminal_opts_tight().margin_y, 0.0, "a live batch must join the previous one");
        // Only the margin differs: the size and the monospace breaking stay put.
        assert_eq!(app.terminal_opts_tight(), TextOpts { margin_y: 0.0, ..app.terminal_opts() });
    }

    #[test]
    fn one_shot_terminal_opts_keep_their_margin() {
        let app = App::default();
        assert_eq!(app.terminal_opts().margin_y, 2.0, "a lone buffer gets its tear-off space");
    }

    #[test]
    fn a_tight_batch_stacks_its_lines_without_extra_blank_rows() {
        let app = App::default();
        let tall = render::text("WWWW\nWWWW\nWWWW", app.terminal_opts_tight()).unwrap();
        let one = render::text("WWWW", app.terminal_opts_tight()).unwrap();
        assert_eq!(tall.height, 3 * one.height, "no blank rows between lines or around the batch");
        // The regular opts of the same batch pay exactly the margin dots top and bottom.
        assert_eq!(
            render::text("WWWW\nWWWW\nWWWW", app.terminal_opts()).unwrap().height,
            tall.height + 4
        );
    }

    #[test]
    fn the_window_title_tells_what_the_printer_is_doing() {
        let mut app = App::default();
        assert_eq!(app.window_title(), "Tronic Printer");
        app.link = Link::Connecting;
        assert_eq!(app.window_title(), "Tronic Printer · Connecting…");
        app.link = Link::Online("p".into());
        app.battery = Some(87);
        assert_eq!(app.window_title(), "Tronic Printer · Connected · 87%");
        app.printing = Printing::Running { progress: 0.426 };
        assert_eq!(app.window_title(), "Tronic Printer · Printing 43%");
    }

    #[test]
    fn the_flames_rise_with_the_job_die_down_after_it_and_stay_out_when_effects_are_off() {
        let mut app = App { fx_on: true, printing: Printing::Running { progress: 0.5 }, ..App::default() };
        assert!((app.flame() - 0.65).abs() < 1e-6);
        app.printing = Printing::Done { at: 10.0 };
        app.clock = 10.0;
        assert!(app.flame() > 0.5, "just after the job the flames are still up");
        app.clock = 11.0;
        assert_eq!(app.flame(), 0.0, "and a second later they are out");
        app.fx_on = false;
        app.printing = Printing::Sending;
        assert_eq!(app.flame(), 0.0, "no effects, no flames");
    }

    #[test]
    fn the_konami_flames_burn_then_fade_and_keep_the_view_ticking() {
        let mut app = App { fx_on: true, clock: 5.0, ..App::default() };
        app.egg_fire();
        assert_eq!(app.flame(), 1.0);
        assert_eq!(app.tick_interval(), Some(FRAME_MOVE), "flames follow the clock");
        app.clock = 5.0 + 3.7;
        assert!(app.flame() > 0.0 && app.flame() < 1.0, "fading out");
        app.clock = 5.0 + 4.5;
        assert_eq!(app.flame(), 0.0);
        assert!(app.boo_until.is_some_and(|t| app.clock > t));
    }

    #[test]
    fn each_thing_that_moves_gets_its_own_frame_rate_and_a_still_window_gets_none() {
        assert_eq!(frame_step(false, false, false, true, false), Some(FRAME_DRAG), "a hand on something: 120 a second");
        assert_eq!(frame_step(false, false, false, true, true), Some(FRAME_DRAG), "a drag outranks the bob beside it");
        assert_eq!(frame_step(true, false, false, false, false), Some(FRAME_MOVE), "the tagline coming up: 60");
        assert_eq!(frame_step(false, true, false, false, false), Some(FRAME_MOVE), "flames, smoke, a shake: 60");
        assert_eq!(frame_step(false, false, true, false, false), Some(FRAME_MOVE), "a line typing itself out: 60");
        assert_eq!(frame_step(false, false, false, false, true), Some(FRAME_MOVE), "the ghost bobbing beside a ticket: 60");
        assert_eq!(frame_step(false, false, false, false, false), None, "nothing moving: the window rests");
    }

    #[test]
    fn with_effects_off_the_line_still_rises_and_the_swing_still_settles_but_the_ghost_hangs_still() {
        let mut app = App { fx_on: false, ..App::default() };
        app.clock = 0.0;
        assert_eq!(app.tick_interval(), Some(FRAME_MOVE), "the line under the wordmark comes up anyway");
        app.clock = TAGLINE_RISE;
        assert_eq!(app.tick_interval(), None, "once it is out, nothing moves and the window sleeps");
        // A hand on the ghost is answered with the effects off too: the lean is a gesture, not a
        // decoration. It is also the only thing besides the line that wakes the window here.
        app.ghost_grab((100.0, 100.0));
        app.ghost_drag_to((160.0, 100.0));
        assert_eq!(app.tick_interval(), Some(FRAME_DRAG), "held by the hand: 120 a second");
        app.ghost_release();
        assert_eq!(app.tick_interval(), Some(FRAME_DRAG), "and the lean it left is still falling back");
        assert_eq!(app.tick_ghost_swing(10.0), None, "with the clock running on, it has settled");
        assert_eq!(app.tick_interval(), None, "settled: the window rests again");
        // The bob is an effect: off, the same ticket gets a ghost that hangs still, and no frames.
        assert!(ghost_bobs(true, true), "effects on beside a ticket: it floats");
        assert!(!ghost_bobs(app.fx_on, true), "effects off: no bob, so nothing to draw");
        assert_eq!(frame_step(false, false, false, false, ghost_bobs(app.fx_on, true)), None);
    }

    #[test]
    fn the_ghost_ticks_only_with_effects_on_and_says_boo_after_five_logo_taps() {
        let mut app = App::default();
        // Past the tagline's rise: the line coming up is the only thing that moves with FX off.
        app.clock = TAGLINE_RISE;
        assert_eq!(app.tick_interval(), None, "effects off: the view never ticks on its own");
        app.fx_on = true;
        app.refresh();
        assert!(app.composed.is_ok(), "the blank sheet keeps the paper on the stage");
        assert_eq!(app.tick_interval(), None, "no preview picture without a window: nothing floats on its own");
        app.clock = 3.0;
        for _ in 0..4 {
            app.logo_tap();
        }
        assert_ne!(app.ghost_line(), "Boo!");
        app.logo_tap();
        assert_eq!(app.ghost_line(), "Boo!");
        app.clock = 7.0;
        assert_ne!(app.ghost_line(), "Boo!", "and the boo wears off");
    }

    #[test]
    fn the_ghost_drifts_round_the_ticket_only_with_effects_on_and_jumps_at_a_tap() {
        let mut app = App::default();
        assert_eq!(app.ghost_spot, 0, "it starts to the right of the ticket");
        assert!(!app.tick_ghost(10.0) && !app.tick_ghost(30.0), "effects off: it stays put");
        assert_eq!(app.ghost_spot, 0);
        app.fx_on = true;
        app.clock = 31.0;
        assert!(!app.tick_ghost(31.0), "the clock was noted while effects were off: nothing is overdue");
        app.clock = GHOST_MOVE + 31.0;
        assert!(app.tick_ghost(app.clock), "about every half minute it drifts");
        assert_eq!(app.ghost_spot, 1);
        app.clock += 1.0;
        app.ghost_poke();
        assert_eq!(app.ghost_spot, 2, "a tap sends it elsewhere at once");
        assert!(!app.tick_ghost(app.clock + 1.0), "and the drift waits its turn again");
        app.clock = app.ghost_moved_at + GHOST_MOVE;
        assert!(app.tick_ghost(app.clock));
        assert_eq!(app.ghost_spot, 3);
        app.clock = app.ghost_moved_at + GHOST_MOVE;
        assert!(app.tick_ghost(app.clock));
        assert_eq!(app.ghost_spot, 0, "and round again");
    }

    #[test]
    fn a_sideways_drag_leans_the_ghost_behind_the_hand_but_never_past_its_limit() {
        assert_eq!(swing_for(0.0), 0.0, "a hand that does not move it does not lean it");
        assert!(swing_for(20.0) < 0.0, "moving right trails the column left, behind the hand");
        assert!(swing_for(-20.0) > 0.0, "moving left trails it right");
        assert!(swing_for(3.0).abs() < swing_for(10.0).abs(), "a slow drag leans it less than a flick");
        assert_eq!(swing_for(10_000.0), -GHOST_SWING_MAX, "a flick stops at the limit");
        assert_eq!(swing_for(-10_000.0), GHOST_SWING_MAX);
    }

    #[test]
    fn the_lean_the_hand_gave_the_ghost_fades_away_after_it_lets_go() {
        let mut app = App { clock: 10.0, ..App::default() };
        app.ghost_grab((100.0, 100.0));
        app.ghost_drag_to((160.0, 100.0));
        assert_eq!(app.ghost_swing, -GHOST_SWING_MAX, "the quick step leans it hard, trailing left");
        assert_eq!(app.ghost_swing_at, 10.0, "the clock is noted when it was driven");
        app.ghost_release();
        assert_eq!(app.ghost_swing, -GHOST_SWING_MAX, "letting go keeps the lean rather than snapping");
        assert_eq!(app.tick_ghost_swing(10.0), Some(FRAME_DRAG), "it asks for the next frame, at the hand's own rate");
        assert_eq!(app.ghost_swing, -GHOST_SWING_MAX, "no time has passed, so it is no bigger and no smaller");
        assert_eq!(app.tick_ghost_swing(9.0), Some(FRAME_DRAG), "a clock that goes back does not grow it either");
        assert_eq!(app.ghost_swing, -GHOST_SWING_MAX);
        assert!(app.tick_ghost_swing(10.5).is_some(), "half a second on, it is still swaying");
        assert!(app.ghost_swing.abs() < GHOST_SWING_MAX && app.ghost_swing < 0.0, "and smaller, still trailing");
        assert_eq!(app.tick_ghost_swing(11.2), None, "a second later it has settled");
        assert_eq!((app.ghost_swing, app.tick_ghost_swing(12.0)), (0.0, None), "and stays still");
    }

    #[test]
    fn the_ghost_follows_the_hand_and_stays_where_it_is_let_go() {
        let mut app = App { fx_on: true, ..App::default() };
        app.dirty = false;
        assert_eq!((app.ghost_drag, app.ghost_at), (None, None), "it starts on its own spots");
        // A hand on the face does not move the ghost until the pointer moves, but the view is told.
        app.ghost_grab((24.0, 150.0));
        assert_eq!(app.ghost_drag, Some((24.0, 150.0)), "the place it stood at the press is kept");
        assert!(app.dirty, "grabbing it rebuilds the view");
        app.dirty = false;
        app.ghost_drag_to((300.0, 120.0));
        assert_eq!(app.ghost_at, Some((300.0, 120.0)), "the column follows the hand");
        assert!(app.dirty, "moving it rebuilds the view");
        app.dirty = false;
        app.ghost_release();
        assert_eq!(app.ghost_drag, None, "the hand is off");
        assert_eq!(app.ghost_at, Some((300.0, 120.0)), "letting go keeps it where it was put");
        assert!(app.dirty, "letting go rebuilds the view");
        app.dirty = false;
        // A hand that never grabbed it cannot move it.
        app.ghost_drag_to((10.0, 10.0));
        assert_eq!(app.ghost_at, Some((300.0, 120.0)), "nothing moves the ghost but a drag");
        assert!(!app.dirty);
        // The next automatic drift takes it back to its round, so a spot is never lost for good.
        app.clock = app.ghost_moved_at + GHOST_MOVE;
        assert!(app.tick_ghost(app.clock));
        assert_eq!(app.ghost_at, None, "the drift wins again");
    }

    #[test]
    fn the_tagline_rises_each_minute_and_the_ghost_line_prints_out_each_quarter_hour() {
        let mut app = App { fx_on: true, ..App::default() };
        assert_eq!(app.tagline_reveal(), 0.0, "at the minute's edge the line is still inside the printer");
        app.clock = TAGLINE_RISE + 0.05;
        assert_eq!(app.tagline_reveal(), 1.0, "a moment later it is out");
        app.clock = TAGLINE_TURN - 0.5;
        assert_eq!(app.tagline_reveal(), 1.0, "and it stays out for the rest of the minute");
        let first = app.tagline();
        app.clock = TAGLINE_TURN + 0.1;
        assert_ne!(app.tagline(), first, "the next minute brings another line");
        assert!(app.tagline_reveal() < 1.0, "which comes up from below in its turn");
        assert!(app.tick_tagline(app.clock) && !app.tick_tagline(app.clock), "the turn is noticed once");
        // The rise is the app's own face, not an effect: it keeps the window ticking with FX off,
        // then lets it rest until the next minute.
        app.fx_on = false;
        app.clock = 0.0;
        assert_eq!(app.tick_interval(), Some(FRAME_MOVE), "the line coming up keeps the window moving");
        app.clock = TAGLINE_RISE;
        assert_eq!(app.tick_interval(), None, "once it is out, the window rests");
        app.clock = TAGLINE_TURN + 0.2;
        assert_eq!(app.tick_interval(), Some(FRAME_MOVE), "and rises again the next minute");

        let mut ghost = App { fx_on: true, ..App::default() };
        ghost.refresh();
        assert!(!ghost.ghost_line_shown().1, "the first ghost line sits still");
        ghost.clock = GHOST_TURN + 0.2;
        assert!(ghost.ghost_line_shown().1, "a new ghost line prints itself out");
        ghost.clock = GHOST_TURN + 5.0;
        assert!(!ghost.ghost_line_shown().1, "then it stays there for fifteen minutes");
        ghost.ghost_poke();
        assert!(ghost.ghost_line_shown().1, "a tap starts another line at once");
    }

    #[test]
    fn a_new_tab_makes_the_ghost_explain_it() {
        let mut app = App { clock: 40.0, ..App::default() };
        let hints: std::collections::HashSet<&str> = Mode::ALL.iter().map(|m| voice::mode_hint(*m)).collect();
        assert!(!hints.contains(app.ghost_line()), "no switch yet: the window opens on a usual line");
        app.dirty = false;
        app.switch_mode(Mode::Terminal);
        assert_eq!(app.mode, Mode::Terminal);
        assert_eq!(app.ghost_line(), voice::mode_hint(Mode::Terminal), "the new tab says what it is for");
        assert_eq!(app.ghost_said_at, Some(40.0), "and the hint types out from the switch");
        assert!(app.dirty, "switching rebuilds the view");
    }

    #[test]
    fn the_hint_gives_way_to_the_tab_s_usual_lines_after_twelve_seconds() {
        let mut app = App { clock: 5.0, ..App::default() };
        app.switch_mode(Mode::Image);
        assert_eq!(app.ghost_line(), voice::mode_hint(Mode::Image));
        app.clock = 5.0 + GHOST_HINT - 1.0;
        assert_eq!(app.ghost_line(), voice::mode_hint(Mode::Image), "still explaining");
        app.clock = 5.0 + GHOST_HINT;
        let mood = app.ghost_mood();
        let pool: std::collections::HashSet<&str> = (0..120).map(|seed| voice::ghost(Mode::Image, mood, seed)).collect();
        assert!(pool.contains(app.ghost_line()), "now one of the Image tab's own lines");
    }

    #[test]
    fn pressing_the_tab_you_are_on_changes_nothing() {
        let mut app = App { clock: 30.0, ..App::default() };
        app.switch_mode(Mode::Codes);
        app.clock = 33.0;
        let (at, said) = (app.mode_at, app.ghost_said_at);
        app.switch_mode(Mode::Codes);
        assert_eq!(app.mode, Mode::Codes, "the mode stays");
        assert_eq!((app.mode_at, app.ghost_said_at), (at, said), "and the hint is not started over");
    }

    #[test]
    fn a_typed_line_keeps_its_last_frame() {
        let (shown, typing) = reveal("abc", 0.0);
        assert_eq!(shown, "");
        assert!(typing, "the cursor runs before the first character");
        let done = 3.0 / TYPE_CPS;
        let (shown, typing) = reveal("abc", done);
        assert_eq!(shown, "abc");
        assert!(typing, "one last frame shows the whole line with its cursor");
        assert!(!reveal("abc", done + 0.2).1, "then the cursor stops and the window can rest");
    }

    #[test]
    fn picking_a_theme_fills_an_empty_box_resets_the_form_and_changes_the_ticket() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        assert!(app.text.display().0.contains("Coffee"), "an empty box gets the example");
        let plain_h = render::text(&app.text.display().0, app.text_opts).unwrap().height;
        assert!(app.compose().unwrap().height > plain_h + 200);
        app.set_theme(Theme::Diner);
        assert_eq!(app.text.display().0, Theme::Diner.sample(), "an untouched example follows the theme");
        app.set_theme(Theme::Receipt);
        app.edit_for("store").replace_text("MY SHOP");
        assert_eq!(app.theme_fields().get("store").map(String::as_str), Some("MY SHOP"));
        app.text = TextEdit::new("Mine 1.00");
        app.set_theme(Theme::Diner);
        // The new rule: each theme shows its own example (or saved body), not text from another theme.
        assert_eq!(app.text.display().0, Theme::Diner.sample(), "a fresh theme shows its own sample");
        assert_eq!(app.theme_fields().get("place").map(String::as_str), Some(""), "the form starts empty");
        app.set_theme(Theme::Plain);
        // Plain always starts empty; "Mine 1.00" does not ride along.
        assert!(app.text.display().0.is_empty(), "Plain's body is blank");
    }

    #[test]
    fn a_theme_tile_clicked_picks_the_theme_and_pulled_onto_the_printer_prints_with_it() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), link: Link::Online("p".into()), ..App::default() };
        app.theme_drag_start(Theme::Fortune);
        app.drag_end(false);
        assert_eq!(app.theme, Theme::Fortune, "a click picks it");
        assert!(rx.try_recv().is_err(), "and prints nothing");
        app.theme_drag_start(Theme::Receipt);
        app.drag_move(80.0, 0.0);
        app.over_stage = true;
        app.drag_end(false);
        assert_eq!(app.theme, Theme::Receipt);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))), "let go over the printer, it prints");
        app.printing = Printing::Idle;
        app.theme_drag_start(Theme::Diner);
        app.drag_move(80.0, 0.0);
        app.drag_end(false);
        assert_eq!(app.theme, Theme::Receipt, "let go anywhere else, nothing happens");
    }

    #[test]
    fn without_an_image_cache_there_are_no_gallery_pictures_and_no_ticking() {
        let mut app = App::default();
        assert!(app.tick_theme_thumbs().is_none());
        assert!(app.theme_thumbs.is_empty());
        assert!(app.icon_thumbs.is_empty(), "and no pictogram pictures either");
    }

    #[test]
    fn every_vendored_pictogram_gets_a_thumbnail() {
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        let mut app = App { images: Some(ImageCache::new(waker)), ..App::default() };
        assert!(app.icon_thumbs.is_empty());
        app.make_icon_thumbs();
        assert_eq!(app.icon_thumbs.len(), render::svg::ICONS.len(), "one picture per vendored icon");
        for &(name, _) in render::svg::ICONS {
            assert!(app.icon_thumbs.contains_key(name), "{name} has a picture");
        }
        // Built once: a second call leaves the map alone.
        let before = app.icon_thumbs.len();
        app.make_icon_thumbs();
        assert_eq!(app.icon_thumbs.len(), before);
    }

    #[test]
    fn setting_then_clearing_the_icon_leaves_it_empty_and_touches_the_app() {
        let mut app = App::default();
        assert!(app.icon.is_empty());
        app.set_icon("heart-fill");
        assert_eq!(app.icon, "heart-fill");
        app.dirty = false;
        app.set_icon("");
        assert!(app.icon.is_empty(), "the pictogram was removed");
        assert!(app.dirty, "changing it asks for a redraw");
    }

    #[test]
    fn a_silly_form_can_be_shuffled_blanked_and_lose_its_closing_line() {
        let mut app = App::default();
        app.set_theme(Theme::Complaint);
        let first = app.compose().unwrap();
        app.shuffle_form();
        let shuffled = app.compose().unwrap();
        assert_ne!(shuffled, first, "other wording after a shuffle");
        app.closing_line = false;
        assert!(app.compose().unwrap().height < shuffled.height, "no closing line");
        app.blank_form();
        assert!(app.text.display().0.is_empty() && app.compose().is_ok(), "a blank sheet still prints");
        app.set_theme(Theme::Diner);
        assert_eq!(app.form_shuffle, 0);
    }

    #[test]
    fn writing_on_the_preview_edits_the_form_and_never_changes_what_is_printed() {
        let mut app = App::default();
        app.set_theme(Theme::Complaint);
        app.refresh();
        assert!(app.regions.iter().any(|r| r.key == "name"), "the form says where it can be written on");
        let clean = app.composed.clone().unwrap();
        app.edit_region("name");
        app.edit_for("name").replace_text("Alex");
        app.edit_for("name").focused = true;
        app.refresh();
        assert_eq!(app.editing.as_deref(), Some("name"));
        assert_ne!(app.composed.clone().unwrap(), clean, "the typed name is in the ticket");
        let with_name = app.composed.clone().unwrap();
        app.edit_region("body");
        assert!(!app.edit_for("name").focused && app.text.focused, "focus moves with the region");
        app.refresh();
        assert_eq!(app.composed.clone().unwrap(), with_name, "what prints is the real ticket, not the one with a blank part");
        app.stop_editing();
        assert!(app.editing.is_none() && !app.text.focused);
        app.set_theme(Theme::Receipt);
        app.refresh();
        assert!(!app.regions.is_empty() && app.editing.is_none());
    }

    #[test]
    fn writing_freezes_the_ticket_height_until_the_box_closes() {
        let mut app = App::default();
        app.set_theme(Theme::Complaint);
        app.text = TextEdit::new("A short complaint.");
        app.refresh();
        let before = app.ticket_height();
        assert!(before > render::TEETH as f32, "the preview has a ticket to lay out");
        app.edit_region("body");
        assert_eq!(app.edit_room, Some(before), "the box freezes the layout at the ticket it opened on");
        // A much longer message draws a taller ticket: the preview must not follow it while the
        // box is open, or the printer and the sheet's window would move on every keystroke.
        app.text = TextEdit::new("A long complaint, line after line.\n".repeat(20));
        app.refresh();
        assert_eq!(app.editing.as_deref(), Some("body"), "the box stays open");
        assert_eq!(app.ticket_height(), before, "the layout keeps the height it opened at");
        app.stop_editing();
        assert_eq!(app.edit_room, None, "closing the box drops the frozen height");
        app.refresh();
        assert!(app.ticket_height() > before, "the layout follows the grown ticket again");
    }

    #[test]
    fn another_theme_does_not_keep_a_frozen_height() {
        let mut app = App::default();
        app.set_theme(Theme::Complaint);
        app.refresh();
        app.edit_region("body");
        assert!(app.edit_room.is_some());
        app.set_theme(Theme::Receipt);
        assert!(app.edit_room.is_none() && app.editing.is_none(), "a new theme starts a new layout");
    }

    #[test]
    fn every_part_of_every_theme_can_be_written_on_in_the_preview_or_in_the_bar() {
        for theme in Theme::all() {
            // The label themes draw their fields only, never the text box: a tag has room for a
            // few short lines, so `body` is nowhere on the paper. Skip them here; what they print
            // with is checked by `a_label_theme_prints_from_the_text_tab`.
            if theme.target() == render::Target::Label {
                continue;
            }
            let mut app = App::default();
            app.set_theme(theme);
            app.text = TextEdit::new("First text");
            app.refresh();
            let before = app.composed.clone().unwrap_or_else(|e| panic!("{}: {e}", theme.id()));
            let mut keys: Vec<&str> = vec!["body"];
            keys.extend(theme.fields().iter().map(|f| f.key));
            let unmapped = app.unmapped();
            for key in &keys {
                // A part is written on where it is drawn, or, when the theme cannot say where, in the bar.
                let on_paper = app.regions.iter().any(|r| r.key == *key);
                assert!(on_paper || unmapped.iter().any(|(k, _)| k == key), "{}: {key} has nowhere to be written", theme.id());
                assert!(!(on_paper && unmapped.iter().any(|(k, _)| k == key)), "{}: {key} is in both", theme.id());
                app.edit_region(key);
                assert_eq!(app.editing.as_deref(), Some(*key), "{}", theme.id());
                app.refresh();
                assert_eq!(app.editing.as_deref(), Some(*key), "{}: a refresh keeps the editing open", theme.id());
            }
            app.region_edit_mut("body").replace_text("Second text, a little longer");
            assert_eq!(app.text.display().0, "Second text, a little longer", "{}", theme.id());
            for f in theme.fields() {
                let want: *const TextEdit = app.theme_edits.get(f.key).unwrap_or_else(|| panic!("{}: no box for {}", theme.id(), f.key));
                let got: *const TextEdit = app.region_edit_mut(f.key);
                assert!(std::ptr::eq(want, got), "{}: field {} reaches its own box", theme.id(), f.key);
            }
            app.refresh();
            assert_ne!(app.composed.clone().unwrap(), before, "{}: what is typed changes the ticket", theme.id());
            app.stop_editing();
            assert!(app.editing.is_none(), "{}", theme.id());
        }
    }

    #[test]
    fn writing_on_the_preview_goes_with_the_text_tab_and_the_theme() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.refresh();
        assert!(app.regions.iter().any(|r| r.key == "store"), "a receipt says where its store name is");
        app.edit_region("store");
        app.mode = Mode::Codes;
        app.refresh();
        assert!(app.editing.is_none(), "leaving the Text tab ends the writing");
        assert!(!app.regions.iter().any(|r| r.key == "store"), "and drops the form's parts");
        assert!(app.regions.iter().all(|r| r.key == "_code"), "the blank Codes sheet has its own box");
        app.mode = Mode::Text;
        app.edit_region("body");
        app.set_theme(Theme::Fortune);
        assert!(app.editing.is_none(), "so does another theme");
    }

    #[test]
    fn each_field_keeps_its_own_value_when_another_is_written_next() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.edit_for("store").replace_text("MY SHOP");
        app.edit_for("address").replace_text("12 Rue du Pain");
        app.refresh();
        app.edit_for("date").replace_text("yesterday");
        let fields = app.theme_fields();
        assert_eq!(fields.get("store").map(String::as_str), Some("MY SHOP"));
        assert_eq!(fields.get("address").map(String::as_str), Some("12 Rue du Pain"));
        assert_eq!(fields.get("date").map(String::as_str), Some("yesterday"));
    }

    #[test]
    fn a_theme_swap_under_the_form_does_not_move_a_value_into_another_key() {
        // `reload_themes` puts another theme under the form without `set_theme` (it assigns
        // `self.theme` when a custom theme was edited or removed). Boxes are keyed, so the store
        // name cannot land in the first box of whatever theme comes back.
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.edit_for("store").replace_text("MY SHOP");
        app.theme = Theme::Diner;
        let fields = app.theme_fields();
        assert_eq!(fields.get("place").map(String::as_str), Some(""), "the new form starts empty");
        assert_eq!(fields.get("table").map(String::as_str), Some(""));
        assert!(!fields.values().any(|v| v == "MY SHOP"), "the value is in no field of the new theme");
        let kept = app.theme_edits.get("store").map(|e| e.display().0.clone()).unwrap_or_default();
        assert_eq!(kept, "MY SHOP", "it stayed on its own key");
        // The old key is not part of the new theme: asking for it starts nothing.
        app.edit_region("store");
        assert!(app.editing.is_none(), "a key the theme no longer has cannot be written on");
        assert!(!app.text.focused, "and it does not take over the text box");
    }

    #[test]
    fn a_new_theme_starts_with_empty_boxes() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.edit_for("store").replace_text("MY SHOP");
        app.edit_for("date").replace_text("yesterday");
        app.set_theme(Theme::Receipt);
        for f in Theme::Receipt.fields() {
            assert_eq!(app.theme_fields().get(f.key).map(String::as_str), Some(""), "{} starts empty", f.key);
        }
        assert!(app.theme_edits.values().all(|e| e.display().0.is_empty()), "no box keeps an old value");
    }

    #[test]
    fn a_part_the_theme_no_longer_has_does_not_write_into_the_body() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.refresh();
        app.text.replace_text("keep me");
        assert!(!app.regions.iter().any(|r| r.key == "gone"), "not on the paper");
        assert!(!app.unmapped().iter().any(|(k, _)| *k == "gone"), "not in the bar either");
        app.edit_region("gone");
        assert!(app.editing.is_none(), "a key no theme has starts no writing");
        assert!(!app.text.focused && app.text.display().0 == "keep me", "and leaves the body box alone");
    }

    #[test]
    fn an_unchanged_ticket_keeps_its_picture_and_an_idle_window_asks_for_no_redraw() {
        let mut app = App::default();
        // Past the tagline's rise: an idle window then asks for nothing.
        app.clock = TAGLINE_RISE;
        app.set_theme(Theme::Receipt);
        app.refresh();
        let first = app.shown.clone();
        assert!(first.is_some());
        app.touch();
        app.refresh();
        assert_eq!(app.shown, first);
        assert_eq!(app.tick_interval(), None);
    }

    /// `cargo test --release refresh_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn refresh_cost() {
        for theme in [Theme::Plain, Theme::Receipt, Theme::Complaint, Theme::Parchment] {
            let mut app = App::default();
            app.set_theme(theme);
            app.refresh();
            let t = std::time::Instant::now();
            for i in 0..20 {
                app.text = TextEdit::new(format!("Line {i} of the text
and another one"));
                app.refresh();
            }
            println!("{}: {:.1} ms per refresh", theme.id(), t.elapsed().as_secs_f64() * 1000.0 / 20.0);
        }
    }

    #[test]
    fn ctrl_or_cmd_p_is_the_print_button() {
        use rune::{Key, Mods};
        let chord = |c: char, mods: Mods| KeyEvent { key: Key::Command(c), mods };
        let cmd = Mods { cmd: true, ..Mods::default() };
        assert!(App::is_print_shortcut(&chord('p', cmd)));
        assert!(App::is_print_shortcut(&chord('P', cmd)), "either case");
        assert!(!App::is_print_shortcut(&chord('p', Mods { cmd: true, shift: true, ..Mods::default() })), "Shift+Ctrl+P is not Print");
        assert!(!App::is_print_shortcut(&chord('o', cmd)));
        assert!(!App::is_print_shortcut(&KeyEvent { key: Key::Text("p".into()), mods: Mods::default() }), "typing p prints nothing");
        // It does what the button does: offline, the same refusal and no crash.
        let mut app = App::default();
        app.text = TextEdit::new("hello");
        app.refresh();
        assert!(app.key_shortcut(&chord('p', cmd)));
        assert!(app.press_at.is_some(), "the button's own press happened");
        assert!(!app.key_shortcut(&chord('x', cmd)));
    }

    #[test]
    fn drawer_fx_and_escape_controls_all_ask_for_a_redraw() {
        // `poll` rebuilds the view only when `dirty` is set, so a drawer control that just flips
        // the flag is a dead button: opening it changed nothing on screen.
        let mut app = App::default();
        app.dirty = false;
        app.toggle_drawer();
        assert!(app.drawer_open);
        assert!(app.dirty, "opening the drawer must mark the app dirty");
        app.dirty = false;
        app.toggle_drawer();
        assert!(!app.drawer_open);
        assert!(app.dirty, "closing it from the button must mark the app dirty too");

        app.toggle_drawer();
        assert!(app.drawer_open);
        app.dirty = false;
        let esc = KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() };
        assert!(app.key_shortcut(&esc), "Escape is the app's");
        assert!(!app.drawer_open);
        assert!(app.dirty, "Escape must mark the app dirty");

        // The FX switch in the top bar had the same dead-control shape.
        app.dirty = false;
        let fx = app.fx_on;
        app.set_effects_quiet(!fx);
        assert_eq!(app.fx_on, !fx);
        assert!(app.dirty, "flipping FX must mark the app dirty");
    }

    #[test]
    fn the_printers_fold_is_closed_by_default_and_toggles() {
        let mut app = App::default();
        assert!(!app.printers_open, "the printers fold starts closed");
        app.toggle_printers();
        assert!(app.printers_open, "toggle_printers opens it");
        assert!(app.dirty, "toggling the printers fold must mark the app dirty");
        app.dirty = false;
        app.toggle_printers();
        assert!(!app.printers_open, "toggle_printers closes it");
        assert!(app.dirty, "closing it must mark the app dirty too");
    }

    #[test]
    fn the_image_more_fold_is_closed_by_default_and_toggles() {
        let mut app = App::default();
        assert!(!app.image_more_open, "image_more_open starts false");
        app.toggle_image_more();
        assert!(app.image_more_open, "toggle_image_more opens it");
        assert!(app.dirty, "toggling image_more_open must mark the app dirty");
        app.dirty = false;
        app.toggle_image_more();
        assert!(!app.image_more_open, "toggle_image_more closes it");
        assert!(app.dirty, "closing it must mark the app dirty too");
    }

    #[test]
    fn the_right_drawer_defaults_to_theme_and_toggles_one_section_at_a_time() {
        let mut app = App::default();
        assert_eq!(app.right_open, Some(RightSection::Theme), "theme section starts open");

        app.dirty = false;
        app.toggle_right(RightSection::Print);
        assert_eq!(app.right_open, Some(RightSection::Print), "toggle selects Print");
        assert!(app.dirty, "toggling asks for a redraw");

        let mut app = App::default();
        app.right_open = Some(RightSection::Print);
        app.dirty = false;
        app.toggle_right(RightSection::Print);
        assert_eq!(app.right_open, None, "toggling the same section closes it");
        assert!(app.dirty, "closing asks for a redraw");
    }

    #[test]
    fn surprise_me_fills_the_text_box_and_picks_a_fitting_font() {
        let mut app = App::default();
        for _ in 0..24 {
            app.surprise_me();
            assert!(!app.text.display().0.trim().is_empty());
            assert_eq!(app.mode, Mode::Text);
        }
    }

    #[test]
    fn finishing_a_print_and_an_error_stamp_the_clock_for_the_effects() {
        let mut app = App { clock: 12.5, printing: Printing::Running { progress: 0.5 }, ..App::default() };
        app.apply(Event::PrintDone);
        assert_eq!(app.printing.done_at(), Some(12.5));
        app.apply(Event::Error("connection failed".into()));
        assert_eq!(app.error_at, Some(12.5));
        app.clock = 20.0;
        app.print();
        assert_eq!(app.press_at, Some(20.0));
    }

    fn write_png(path: &std::path::Path) {
        image::RgbaImage::from_pixel(24, 16, image::Rgba([20, 20, 20, 255])).save(path).unwrap();
    }

    /// PNG bytes in memory, the shape a clipboard paste hands us.
    fn png_bytes(image: &image::DynamicImage) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn gallery_settings_are_saved_and_reach_the_gallery() {
        let _settings_guard = settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(gallery::DEFAULT_LIMIT, settings::DEFAULT_GALLERY_LIMIT, "the two defaults agree");
        assert_eq!(gallery::MAX_LIMIT, settings::MAX_GALLERY_LIMIT, "the two ceilings agree");

        let original = settings::load();
        let mut app = App::default();
        assert_eq!(app.gallery_limit, original.gallery_limit, "loaded from settings");
        assert_eq!(app.group_by_date, original.group_by_date);
        assert_eq!(app.gallery.limit, original.gallery_limit, "and pushed into the gallery");
        assert_eq!(app.gallery.group_by_date, original.group_by_date);

        app.set_gallery_limit(120);
        assert_eq!(app.gallery_limit, 120);
        assert_eq!(app.gallery.limit, 120);
        assert_eq!(settings::load().gallery_limit, 120, "persisted");

        app.set_gallery_limit(10_000);
        assert_eq!(app.gallery.limit, settings::MAX_GALLERY_LIMIT, "the ceiling is respected");
        assert_eq!(settings::load().gallery_limit, settings::MAX_GALLERY_LIMIT);

        app.set_group_by_date(false);
        assert!(!app.group_by_date);
        assert!(!app.gallery.group_by_date);
        assert!(!settings::load().group_by_date, "persisted");

        settings::save(&original);
    }

    fn gallery_app(tag: &str, auto: bool, online: bool) -> (App, tokio::sync::mpsc::UnboundedReceiver<Cmd>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("tronic-app-gallery-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), link: if online { Link::Online("p".into()) } else { Link::Offline }, ..App::default() };
        app.gallery.set_dir(dir.clone());
        app.gallery.auto = auto;
        (app, rx, dir)
    }

    #[test]
    fn a_picture_dropped_in_the_watched_folder_prints_by_itself_once_it_has_settled() {
        let (mut app, mut rx, dir) = gallery_app("auto", true, true);
        write_png(&dir.join("old.png"));
        let t0 = Instant::now();
        app.tick_gallery(t0);
        write_png(&dir.join("new.png"));
        app.tick_gallery(t0 + gallery::SCAN_EVERY);
        assert!(rx.try_recv().is_err(), "first sight: not printed yet, it may still be copying");
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 2);
        let Ok(Cmd::Print(job)) = rx.try_recv() else { panic!("the new picture was not printed") };
        assert!(job.len() > 4);
        assert_eq!(app.gallery.auto_printed, 1);
        assert_eq!(app.source.as_ref().map(|s| s.name.as_str()), Some("new.png"));
        assert_eq!(app.mode, Mode::Image);
        assert!(rx.try_recv().is_err(), "and the old one never printed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn arrivals_wait_for_a_free_connected_printer_and_never_print_with_the_watcher_off() {
        let (mut app, mut rx, dir) = gallery_app("wait", true, false);
        let t0 = Instant::now();
        app.tick_gallery(t0);
        write_png(&dir.join("a.png"));
        app.tick_gallery(t0 + gallery::SCAN_EVERY);
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 2);
        assert_eq!(app.gallery.queue.len(), 1, "queued while the printer is offline");
        assert!(rx.try_recv().is_err());
        app.link = Link::Online("p".into());
        app.printing = Printing::Sending;
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 3);
        assert!(rx.try_recv().is_err(), "and while it is busy");
        app.printing = Printing::Idle;
        app.tick_gallery(t0 + gallery::SCAN_EVERY * 4);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Print(_))));
        assert!(app.gallery.queue.is_empty());

        let (mut quiet, mut rx2, dir2) = gallery_app("quiet", false, true);
        quiet.tick_gallery(t0);
        write_png(&dir2.join("b.png"));
        quiet.tick_gallery(t0 + gallery::SCAN_EVERY);
        quiet.tick_gallery(t0 + gallery::SCAN_EVERY * 2);
        assert!(rx2.try_recv().is_err(), "the watcher is off: the folder is left alone");
        assert_eq!(quiet.gallery.entries.len(), 1, "but the gallery still lists it");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn switching_the_watcher_off_forgets_what_was_waiting() {
        let _settings_guard = settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (mut app, _rx, dir) = gallery_app("off", true, false);
        app.gallery.queue.push_back(dir.join("x.png"));
        app.gallery.auto_printed = 3;
        app.set_auto_print(false);
        assert!(app.gallery.queue.is_empty() && app.gallery.auto_printed == 0 && !app.gallery.auto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dropped_picture_is_shown_ready_to_print_never_printed_by_itself() {
        let (mut app, mut rx, dir) = gallery_app("drop", false, false);
        let pic = dir.join("dropped.png");
        write_png(&pic);
        app.drop_files(&[dir.join("notes.txt"), pic.clone()]);
        assert_eq!(app.mode, Mode::Image);
        assert_eq!(app.source.as_ref().map(|s| s.name.as_str()), Some("dropped.png"));
        assert!(rx.try_recv().is_err(), "a drop only shows the picture");

        app.drop_files(&[dir.join("only.txt")]);
        assert!(app.error.as_deref().is_some_and(|e| e.contains("not a picture")));

        app.link = Link::Online("p".into());
        app.drop_files(&[pic]);
        assert!(rx.try_recv().is_err(), "even connected, a drop waits for Print");
        assert_eq!(app.source.as_ref().map(|s| s.name.as_str()), Some("dropped.png"));
        assert!(app.status.contains("Print"), "the status says what to do next: {}", app.status);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flames_burn_while_printing_then_give_way_to_smoke_that_clears() {
        let mut app = App { fx_on: true, printing: Printing::Running { progress: 0.5 }, clock: 10.0, ..App::default() };
        assert!(app.flame() > 0.5 && app.smoke() > 0.0 && app.smoke() < 0.5, "printing: flames and a light haze");
        app.printing = Printing::Done { at: 10.0 };
        app.clock = 10.5;
        assert!(app.flame() > 0.0 && app.smoke() > 0.4, "just finished: the flames are dying and smoke is rising");
        app.clock = 12.0;
        assert_eq!(app.flame(), 0.0);
        assert!(app.smoke() > 0.7, "later: no flames, only smoke");
        app.clock = 15.5;
        assert!(app.smoke() > 0.0 && app.smoke() < 0.15, "the smoke is nearly gone");
        app.clock = 16.5;
        assert_eq!(app.smoke(), 0.0);
        app.composed = Ok(Bitmap::blank(5));
        assert_eq!(app.tick_interval(), None, "and the window rests again (with a ticket on the paper)");
        app.fx_on = false;
        app.clock = 11.5;
        assert_eq!(app.smoke(), 0.0, "no effects, no smoke");
    }

    #[test]
    fn moving_a_slider_does_not_rescale_the_picture_again() {
        let mut app = App::default();
        app.source = Some(render::Source::from_image("t", image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([90, 90, 90, 255])))));
        app.mode = Mode::Image;
        app.refresh();
        let first = app.prepared.as_ref().map(|(_, _, _, _, p)| p.identity());
        assert!(first.is_some());
        app.pic_opts.brightness = 0.4;
        app.pic_opts.contrast = -0.3;
        app.refresh();
        assert_eq!(app.prepared.as_ref().map(|(_, _, _, _, p)| p.identity()), first, "same scaled picture: only the tone changed");
        app.pic_opts.rotate = 1;
        app.refresh();
        assert_ne!(app.prepared.as_ref().map(|(_, _, _, _, p)| p.identity()), first, "a rotation needs a new one");
    }

    #[test]
    fn pasting_a_png_shows_it_on_the_image_tab_and_draws_a_picture() {
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([30, 60, 90, 255])));
        let png = png_bytes(&img);
        let mut app = App::default();
        app.paste_picture(&png);
        let source = app.source.as_ref().expect("the pasted picture is kept");
        assert_eq!(source.name, "Clipboard");
        assert_eq!(app.mode, Mode::Image);
        assert_eq!(app.error, None);
        let bitmap = app.compose().expect("a picture draws");
        assert_eq!(bitmap.width, protocol::WIDTH_DOTS);
        assert!(bitmap.height > 0);
    }

    #[test]
    fn a_bad_paste_reports_an_error_and_keeps_the_old_picture() {
        let old = render::Source::from_image("old", image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([255, 255, 255, 255]))));
        let id = old.id;
        let mut app = App { source: Some(old), ..App::default() };
        app.paste_picture(b"not a png at all");
        assert!(app.error.is_some(), "the failure is shown");
        assert_eq!(app.source.as_ref().map(|s| s.id), Some(id), "the earlier picture is untouched");
        assert_eq!(app.mode, Mode::Text, "and we stay on the same tab");
    }

    /// A white sheet dithers to no ink, so any ink in the bitmap comes from the pictogram.
    fn blank_picture() -> render::Source {
        render::Source::from_image("t", image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([255, 255, 255, 255]))))
    }

    #[test]
    fn a_pictogram_lands_on_a_pocket_picture_in_both_compose_and_refresh() {
        let mut plain = App { mode: Mode::Image, source: Some(blank_picture()), ..App::default() };
        let composed_plain = plain.compose().expect("a picture draws");
        plain.refresh();
        let refreshed_plain = plain.composed.clone().expect("a picture draws");
        let mut marked = App { mode: Mode::Image, source: Some(blank_picture()), ..App::default() };
        marked.add_icon("star-fill");
        assert_ne!(marked.compose().expect("a picture draws"), composed_plain, "compose carries the pictogram");
        marked.refresh();
        assert_ne!(marked.composed.expect("a picture draws"), refreshed_plain, "refresh and print carry it too");
    }

    #[test]
    fn a_label_picture_still_takes_no_pictogram() {
        let label = || App { mode: Mode::Image, preferred_kind: Some(protocol::Kind::Label), source: Some(blank_picture()), ..App::default() };
        let mut plain = label();
        let composed_plain = plain.compose().expect("a label draws");
        plain.refresh();
        let refreshed_plain = plain.composed.clone().expect("a label draws");
        let mut marked = label();
        marked.add_icon("star-fill");
        assert_eq!(marked.compose().expect("a label draws"), composed_plain, "compose ignores the pictogram");
        marked.refresh();
        assert_eq!(marked.composed.expect("a label draws"), refreshed_plain, "and so does refresh");
    }

    #[test]
    fn the_label_cache_keeps_the_scaled_picture_between_identical_crops() {
        // 300×120, left half black, right half white: moving the 30:14 window selects other pixels.
        let mut rgba = image::RgbaImage::from_pixel(300, 120, image::Rgba([255, 255, 255, 255]));
        for y in 0..120 {
            for x in 0..150 {
                rgba.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        let mut app = App::default();
        app.preferred_kind = Some(protocol::Kind::Label);
        app.mode = Mode::Image;
        app.pic_opts.crop = Some(render::Crop::centered(30.0 / 14.0));
        app.source = Some(render::Source::from_image("t", image::DynamicImage::ImageRgba8(rgba)));
        let cached = |app: &App| app.label_prepared.as_ref().map(|(_, _, _, _, _, p)| p.identity());
        let first = app.compose_image().expect("a label draws");
        let scaled = cached(&app);
        assert!(scaled.is_some(), "the scaled label is kept");
        let second = app.compose_image().expect("a label draws");
        assert_eq!(first, second, "the same crop gives the same label");
        assert_eq!(cached(&app), scaled, "and does not rescale again");
        // Brightness and contrast are cheap: they must not throw the scaled label away.
        app.pic_opts.brightness = 0.3;
        app.pic_opts.contrast = -0.2;
        app.compose_image().expect("a label draws");
        assert_eq!(cached(&app), scaled, "only the tone changed");
        // A moved window is another scale, and another part of the picture.
        app.pic_opts.crop = Some(render::Crop { aspect: 30.0 / 14.0, x: 0.1, y: 0.5 });
        let moved = app.compose_image().expect("a label draws");
        assert_ne!(cached(&app), scaled, "a moved window needs a new scale");
        assert_ne!(moved, first, "and selects other pixels");
    }

    #[test]
    fn a_short_press_on_a_thumbnail_picks_it_and_a_pull_onto_the_preview_shows_it() {
        let (mut app, mut rx, dir) = gallery_app("dnd", false, true);
        let pic = dir.join("dog.png");
        write_png(&pic);

        app.drag_start(pic.clone());
        app.drag_move(1.0, 2.0);
        app.drag_end(false);
        assert_eq!(app.gallery.selected.as_deref(), Some(pic.as_path()), "a click picks it");
        assert!(rx.try_recv().is_err(), "and does not print");

        app.drag_start(pic.clone());
        app.drag_move(120.0, 40.0);
        app.over_stage = false;
        app.drag_end(false);
        assert!(rx.try_recv().is_err(), "let go away from the printer: nothing happens");

        app.drag_start(pic.clone());
        app.drag_move(300.0, 10.0);
        app.over_stage = true;
        app.drag_end(true);
        assert!(rx.try_recv().is_err(), "a cancelled drag (Escape) prints nothing");

        app.drag_start(pic.clone());
        app.drag_move(300.0, 10.0);
        app.over_stage = true;
        app.drag_end(false);
        assert!(rx.try_recv().is_err(), "let go over the printer: it is shown, not printed");
        assert_eq!(app.source.as_ref().map(|s| s.name.as_str()), Some("dog.png"));
        assert!(app.status.contains("Print"), "the status says what to do next: {}", app.status);
        assert!(app.drag.is_none() && !app.over_stage && app.pointer.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn printing_repeats_the_job_for_each_copy() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App { cmd: Some(tx), link: Link::Online("p".into()), copies: 3, ..App::default() };
        app.text = TextEdit::new("hi");
        app.refresh();
        app.print();
        let Some(Cmd::Print(job)) = rx.try_recv().ok() else { panic!("no job sent") };
        let activations = job.iter().filter(|c| c.as_slice() == [0x10, 0xFF, 0xF1, 0x03]).count();
        assert_eq!(activations, 3);
        assert!(app.printing.is_busy());
    }

    #[test]
    fn cropped_preview_keeps_clickable_regions() {
        let mut app = App::default();
        app.text = TextEdit::new("line\n".repeat(400));
        app.refresh();
        println!("CROPTEST height={} cropped={} crop={} regions={}", app.composed.as_ref().unwrap().height, app.preview_cropped, app.preview_crop, app.regions.len());
        assert!(app.preview_cropped, "long ticket is cropped for the preview");
        assert!(!app.regions.is_empty(), "cropped tail still has in-place regions");
        for r in &app.regions {
            assert!(r.y1 <= 8000, "region outside the visible tail: {r:?}");
        }
    }

    #[test]
    fn scan_printers_sends_a_scan_without_dropping_the_link() {
        let (mut app, mut rx) = online_app();
        app.scan_printers();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Scan)), "a scan is asked for");
        assert!(rx.try_recv().is_err(), "nothing else is sent");
        assert!(matches!(app.link, Link::Online(_)), "the current link stays up");
        assert!(app.scanning, "a scan is running");
    }

    #[test]
    fn a_discovered_list_ends_the_scan() {
        let mut app = App { scanning: true, ..App::default() };
        app.apply(Event::Discovered(Vec::new()));
        assert!(!app.scanning, "the scan is over");
        app.scanning = true;
        app.apply(Event::Error("scan failed".into()));
        assert!(!app.scanning, "an error ends the scan too");
    }

    #[test]
    fn each_theme_keeps_its_own_body_and_nothing_rides_along() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.text.replace_text("Coffee 2.50\nCroissant 1.80");
        app.refresh();
        app.set_theme(Theme::Wanted);
        assert_eq!(
            app.text.display().0,
            Theme::Wanted.sample(),
            "Wanted shows its own example, not the receipt's list"
        );
        app.set_theme(Theme::Receipt);
        assert_eq!(
            app.text.display().0,
            "Coffee 2.50\nCroissant 1.80",
            "the receipt keeps what was written on it"
        );
        app.set_theme(Theme::Plain);
        assert_eq!(app.text.display().0, "", "Plain's body is its sample");
    }

    #[test]
    fn reset_writing_closes_the_box_clears_the_form_and_restores_the_sample() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.edit_for("store").replace_text("MY SHOP");
        app.text.replace_text("Coffee 2.50");
        app.edit_region("body");
        assert_eq!(app.editing.as_deref(), Some("body"), "a box is open");
        app.reset_writing();
        assert!(app.editing.is_none(), "the open box is closed");
        assert!(app.theme_edits.is_empty(), "every field's box is cleared");
        assert!(
            app.theme_bodies.get(Theme::Receipt.id()).is_none(),
            "nothing is left on this theme"
        );
        assert_eq!(
            app.text.display().0,
            Theme::Receipt.sample(),
            "the body is the theme's example again"
        );
        assert!(app.dirty, "the reset asks for a redraw");
    }

    /// Compose a Plain ticket with a fixed body and the given text settings. No printer is
    /// connected and `space_after` stays at zero, so `composed` is exactly the text bitmap — the
    /// same one the print path sends (see `refresh`, which reads it from the themed drawing).
    fn plain_ticket(body: &str, opts: TextOpts) -> Bitmap {
        let mut app = App::default();
        app.text = TextEdit::new(body);
        app.text_opts = opts;
        app.refresh();
        app.composed.expect("a Plain ticket composes")
    }

    #[test]
    fn text_options_change_the_composed_ticket() {
        const BODY: &str = "Hello, ticket!";
        let base = TextOpts::default(); // px 32, Sans, Left, invert false
        let baseline = plain_ticket(BODY, base);

        // px 32 -> 48 grows the glyphs, so the composed ticket is taller.
        let big = plain_ticket(BODY, TextOpts { px: 48.0, ..base });
        assert!(big.height > baseline.height, "px 48 makes the ticket taller than px 32 ({} > {})", big.height, baseline.height);

        // Sans -> Mono redraws the same words with different pixels.
        let mono = plain_ticket(BODY, TextOpts { font: FontChoice::Mono, ..base });
        assert_ne!(mono.data, baseline.data, "a different font draws a different bitmap");

        // invert swaps ink and paper: every used pixel is complemented, in both halves.
        let inverted = plain_ticket(BODY, TextOpts { invert: true, ..base });
        assert_eq!((inverted.width, inverted.height), (baseline.width, baseline.height));
        for y in 0..baseline.height {
            for x in 0..baseline.width {
                assert_eq!(inverted.get(x, y), !baseline.get(x, y), "invert swaps pixel ({x},{y})");
            }
        }
        let dark = |b: &Bitmap| b.data.iter().map(|byte| byte.count_ones() as usize).sum::<usize>();
        let dark_above_half = |b: &Bitmap| {
            let half = b.height / 2;
            (0..half).flat_map(|y| (0..b.width).map(move |x| (x, y))).filter(|&(x, y)| b.get(x, y)).count()
        };
        let dark_below_half = |b: &Bitmap| {
            let half = b.height / 2;
            (half..b.height).flat_map(|y| (0..b.width).map(move |x| (x, y))).filter(|&(x, y)| b.get(x, y)).count()
        };
        assert!(dark(&inverted) > dark(&baseline), "invert darkens the paper, not just the letters");
        assert!(dark_above_half(&inverted) > dark_above_half(&baseline), "the top half is no longer mostly paper");
        assert!(dark_below_half(&inverted) > dark_below_half(&baseline), "and the bottom half gains ink too");

        // Left -> Center -> Right slides the ink rightwards, measured by its horizontal centroid.
        let centroid = |b: &Bitmap| {
            let (mut sx, mut n) = (0u128, 0u128);
            for y in 0..b.height {
                for x in 0..b.width {
                    if b.get(x, y) {
                        sx += x as u128;
                        n += 1;
                    }
                }
            }
            sx as f64 / n as f64
        };
        let center = plain_ticket(BODY, TextOpts { align: render::Align::Center, ..base });
        let right = plain_ticket(BODY, TextOpts { align: render::Align::Right, ..base });
        assert!(centroid(&baseline) < centroid(&center), "Center is right of Left");
        assert!(centroid(&center) < centroid(&right), "Right is right of Center");
    }

    #[test]
    fn each_theme_draws_its_own_body() {
        const BODY: &str = "Coffee 2.50\nCroissant 1.80\nTotal 4.30";
        let mut app = App::default();
        let mut seen: Vec<(Theme, Bitmap)> = Vec::new();
        for theme in [Theme::Plain, Theme::Receipt, Theme::Fine, Theme::Fridge] {
            app.theme = theme;
            app.text = TextEdit::new(BODY);
            app.refresh();
            let drawn = app.composed.clone().expect("each theme composes");
            for (other, before) in &seen {
                assert_ne!(&drawn, before, "{theme:?} and {other:?} must not draw the same ticket");
            }
            seen.push((theme, drawn));
        }
        // Switching back reproduces the first ticket byte-for-byte: nothing written or drawn on
        // one theme travelled into another.
        app.theme = Theme::Plain;
        app.text = TextEdit::new(BODY);
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap(), &seen[0].1, "Plain again is bit-identical");
    }

    #[test]
    fn reset_writing_restores_the_sample() {
        const EDITED: &str = "Nothing like the sample 99.99";
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.refresh();
        let baseline = app.composed.clone().expect("Receipt's untouched sample composes");

        app.text = TextEdit::new(EDITED);
        app.edit_for("store").replace_text("AN ALTERED SHOP");
        app.refresh();
        assert_ne!(app.composed.as_ref().unwrap(), &baseline, "editing the body and a field changes the ticket");

        app.reset_writing();
        app.refresh();
        assert_eq!(app.composed.as_ref().unwrap(), &baseline, "reset returns to the sample byte-for-byte");
    }

    #[test]
    fn space_after_adds_blank_rows() {
        let mut app = App::default();
        app.text = TextEdit::new("A short ticket");
        app.refresh();
        let before = app.composed.clone().expect("a real Plain ticket");

        let mm = 3u8;
        let added = mm as usize * render::DOTS_PER_MM;
        assert!(added > 0, "the test asks for some blank paper");
        app.space_after = mm;
        app.refresh();
        let after = app.composed.clone().expect("the ticket with blank paper below");

        assert_eq!(after.height, before.height + added, "exactly mm × DOTS_PER_MM rows are added");
        assert_eq!(after.width, before.width, "the width does not change");
        assert_eq!(&after.data[..before.data.len()], before.data.as_slice(), "the original ticket rows are untouched");
        assert!(after.data[before.data.len()..].iter().all(|b| *b == 0), "the appended rows are blank");
    }

    #[test]
    fn theme_switch_does_not_leak_a_pictogram_placement() {
        // "A label ticket never receives a placement" is covered by its own test above.
        const BODY: &str = "A note for the fridge";
        let mut app = App::default();
        app.text = TextEdit::new(BODY);
        let plain_bare = app.compose().unwrap();
        app.add_icon("star-fill");
        let plain_with = app.compose().unwrap();
        assert!(added_ink(&plain_bare, &plain_with, ICON_DEFAULT_X, ICON_DEFAULT_Y) > 0, "icon drawn on Plain");

        // The placement lives on the app, not on the theme: it survives a switch to Fine.
        app.set_theme(Theme::Fine);
        app.text = TextEdit::new(BODY);
        app.refresh();
        let fine_with = app.composed.clone().unwrap();
        assert_eq!(app.placements.len(), 1, "set_theme does not drop the placement");

        let mut fine_app = App::default();
        fine_app.theme = Theme::Fine;
        fine_app.text = TextEdit::new(BODY);
        fine_app.refresh();
        let fine_bare = fine_app.composed.unwrap();
        assert_ne!(&fine_with, &fine_bare, "the placement is still drawn on the new theme");
        let x = ICON_DEFAULT_X.clamp(0, fine_bare.width.saturating_sub(ICON_DOTS as usize) as i32);
        let y = ICON_DEFAULT_Y.min(fine_bare.height.saturating_sub(ICON_DOTS as usize) as i32);
        assert!(added_ink(&fine_bare, &fine_with, x, y) > 0, "icon ink lands in its box on Fine too");

        // And it is still there on the way back, byte for byte.
        app.set_theme(Theme::Plain);
        app.text = TextEdit::new(BODY);
        app.refresh();
        assert_eq!(app.placements.len(), 1, "and it survives the switch back");
        assert_eq!(app.composed.as_ref().unwrap(), &plain_with, "Plain is bit-identical with the icon");
    }
}
