//! The few things the app remembers between runs, in `settings.txt` in the app's config folder
//! (see [`config_dir`]) as `key=value` lines. No serde, no surprises: a missing or garbled file just means defaults.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The cap on [`Settings::space_after`], in millimetres: the same number as `render::MAX_SPACE_MM`.
/// This file is also compiled into `tronic-mcp` (`#[path]`), where there is no renderer to ask, so
/// the number is written here and a test in `app` keeps the two equal.
pub const MAX_SPACE_MM: u8 = 50;
/// Default number of gallery thumbnails (a screenful and a bit of scrolling). Kept below
/// [`MAX_GALLERY_LIMIT`] on purpose (#403): lowering the ceiling does not change the default,
/// only a saved value above the ceiling is clamped on load.
pub const DEFAULT_GALLERY_LIMIT: usize = 96;
/// The ceiling for `gallery_limit`: decoding more big JPEGs into GPU textures is too costly, even
/// though the gallery keeps up to 500 names on disk. Lowered from 240 to 120 (#403, audit #352)
/// to bound thumbnail decode work, IO and transient memory; each non-starred picture up to the
/// limit gets a thumbnail. Mirrors `gallery::MAX_LIMIT`; `parse` clamps a saved value above it,
/// so a file written under the old ceiling soft-migrates with no manual edit (the next save
/// writes the normalized value). This file is also compiled into `tronic-mcp`, which has no
/// gallery to ask, so the number is written here and a test keeps the two ceilings equal.
pub const MAX_GALLERY_LIMIT: usize = 120;

/// Tests in `ui` and `app` save a copy of the real `settings.txt`, change it, read it back and put
/// it back. Without a shared lock two of those pairs can overlap and one test reads the other's
/// value. Test-only: production persistence never takes this lock. A poisoned guard is still
/// taken so one failing assertion cannot jam the rest of the suite.
#[cfg(test)]
pub static SETTINGS_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// `None`: never chosen, so follow the system's animation setting (Windows) or default to on.
    pub effects: Option<bool>,
    /// The folder shown in the picture gallery.
    pub gallery: Option<PathBuf>,
    /// Print new pictures that arrive in the gallery folder.
    pub auto_print: bool,
    /// Blank paper below every print, in millimetres (0 to `render::MAX_SPACE_MM`): the paper fed
    /// out after a ticket so it can be torn off.
    pub space_after: u8,
    /// The port of the app's HTTP MCP endpoint; `None` means the default.
    pub port: Option<u16>,
    /// Ids of the starred writing themes, in the order they were starred.
    pub fav_themes: Vec<String>,
    /// The starred pictures (full paths), in the order they were starred.
    pub fav_pictures: Vec<PathBuf>,
    /// The id of the colour palette (see `style::PaletteId`); empty when never chosen.
    pub palette: String,
    /// How many gallery thumbnails to make, clamped to [`MAX_GALLERY_LIMIT`].
    pub gallery_limit: usize,
    /// Group gallery thumbnails by day and month (false: one plain "Newest" list).
    pub group_by_date: bool,
    /// Whether the Atelier library drawer was left open; `None` when never chosen, so the
    /// app keeps its own starting state.
    pub drawer_open: Option<bool>,
    /// Slugs of the theme families left collapsed in the library, in the order they were folded.
    pub collapsed_families: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            effects: None,
            gallery: None,
            auto_print: false,
            space_after: 0,
            port: None,
            fav_themes: Vec::new(),
            fav_pictures: Vec::new(),
            palette: String::new(),
            gallery_limit: DEFAULT_GALLERY_LIMIT,
            group_by_date: true,
            drawer_open: None,
            collapsed_families: Vec::new(),
        }
    }
}

/// The systems the config folder is laid out for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    MacOs,
    /// Linux and the other Unixes (XDG).
    Other,
}

impl Os {
    pub const CURRENT: Os = if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::MacOs
    } else {
        Os::Other
    };
}

/// The config folder from the pieces that decide it, so every system's layout is testable anywhere:
///
/// * Windows: `%APPDATA%\TronicPrinter` (unchanged since the first release).
/// * macOS: `~/Library/Application Support/TronicPrinter`.
/// * Linux and others: `$XDG_CONFIG_HOME/tronic-printer` (only if absolute, as the spec says),
///   else `~/.config/tronic-printer`.
pub fn config_dir_for(os: Os, appdata: Option<&OsStr>, xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    let set = |v: Option<&OsStr>| v.filter(|v| !v.is_empty()).map(PathBuf::from);
    match os {
        Os::Windows => set(appdata).map(|d| d.join("TronicPrinter")),
        Os::MacOs => set(home).map(|h| h.join("Library").join("Application Support").join("TronicPrinter")),
        Os::Other => set(xdg_config_home)
            .filter(|d| d.is_absolute())
            .or_else(|| set(home).map(|h| h.join(".config")))
            .map(|d| d.join("tronic-printer")),
    }
}

/// Where the app keeps its settings and the `themes` folder.
pub fn config_dir() -> Option<PathBuf> {
    let env = |k| std::env::var_os(k);
    config_dir_for(Os::CURRENT, env("APPDATA").as_deref(), env("XDG_CONFIG_HOME").as_deref(), env("HOME").as_deref())
}

pub fn path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("settings.txt"))
}

/// `--review` lets an automated agent click every settings switch, but none of those choices may
/// outlive the session. `setup()` arms this once; every on-disk write below checks it. Keeping the
/// flag here (rather than in ten App setters) also covers callers outside `App`, e.g. the view's
/// "restore defaults" buttons that call `settings::save` directly.
static REVIEW_MODE: AtomicBool = AtomicBool::new(false);

/// Arm or disarm the suppression. Production calls this once from `setup()`; a normal run never
/// calls it, so persistence stays on.
pub fn set_review_mode(on: bool) {
    REVIEW_MODE.store(on, Ordering::Relaxed);
}

pub fn review_mode() -> bool {
    REVIEW_MODE.load(Ordering::Relaxed)
}

pub fn parse(text: &str) -> Settings {
    let mut s = Settings::default();
    for line in text.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("effects=") {
            s.effects = match v.trim() {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            };
        } else if let Some(v) = line.strip_prefix("drawer=") {
            s.drawer_open = match v.trim() {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            };
        } else if let Some(v) = line.strip_prefix("gallery=") {
            // The path may contain '=' itself, so take everything after the first one.
            if !v.trim().is_empty() {
                s.gallery = Some(PathBuf::from(v.trim()));
            }
        } else if let Some(v) = line.strip_prefix("autoprint=") {
            s.auto_print = v.trim() == "on";
        } else if let Some(v) = line.strip_prefix("space_after=") {
            // Whole millimetres. A value past the cap is cut to it; text that is not a number
            // leaves the default, like any other garbled line.
            s.space_after = v.trim().parse::<f32>().map_or(0, |n| n.clamp(0.0, f32::from(MAX_SPACE_MM)).round() as u8);
        } else if let Some(v) = line.strip_prefix("port=") {
            s.port = v.trim().parse().ok().filter(|p| *p != 0);
        } else if let Some(v) = line.strip_prefix("palette=") {
            s.palette = v.trim().to_ascii_lowercase();
        } else if let Some(v) = line.strip_prefix("gallery_limit=") {
            // A number past the ceiling is cut to it; text that is not a number keeps the default.
            // Cutting rather than rejecting is the soft migration for a value saved under a
            // higher ceiling (240 before #403 now loads as 120): no crash, no data loss, no
            // manual edit, and the next `render` writes the clamped value back.
            s.gallery_limit = v.trim().parse::<usize>().map_or(DEFAULT_GALLERY_LIMIT, |n| n.min(MAX_GALLERY_LIMIT));
        } else if let Some(v) = line.strip_prefix("group_by_date=") {
            s.group_by_date = match v.trim() {
                "off" => false,
                "on" => true,
                // A garbled line keeps the default, like every other setting.
                _ => true,
            };
        } else if let Some(v) = line.strip_prefix("collapsed-family=") {
            let slug = v.trim();
            if !slug.is_empty() && !s.collapsed_families.iter().any(|f| f == slug) {
                s.collapsed_families.push(slug.to_string());
            }
        } else if let Some(v) = line.strip_prefix("fav-theme=") {
            let id = v.trim();
            if !id.is_empty() && !s.fav_themes.iter().any(|t| t == id) {
                s.fav_themes.push(id.to_string());
            }
        } else if let Some(v) = line.strip_prefix("fav-picture=") {
            let path = PathBuf::from(v.trim());
            if !v.trim().is_empty() && !s.fav_pictures.contains(&path) {
                s.fav_pictures.push(path);
            }
        }
    }
    s
}

pub fn render(s: &Settings) -> String {
    let mut out = String::new();
    match s.effects {
        Some(true) => out.push_str("effects=on\n"),
        Some(false) => out.push_str("effects=off\n"),
        None => {}
    }
    match s.drawer_open {
        Some(true) => out.push_str("drawer=on\n"),
        Some(false) => out.push_str("drawer=off\n"),
        None => {}
    }
    if let Some(dir) = &s.gallery {
        out.push_str(&format!("gallery={}\n", dir.display()));
    }
    if s.auto_print {
        out.push_str("autoprint=on\n");
    }
    if s.space_after > 0 {
        out.push_str(&format!("space_after={}\n", s.space_after.min(MAX_SPACE_MM)));
    }
    if let Some(port) = s.port {
        out.push_str(&format!("port={port}\n"));
    }
    if !s.palette.is_empty() {
        out.push_str(&format!("palette={}\n", s.palette));
    }
    if s.gallery_limit != DEFAULT_GALLERY_LIMIT {
        out.push_str(&format!("gallery_limit={}\n", s.gallery_limit.min(MAX_GALLERY_LIMIT)));
    }
    if !s.group_by_date {
        out.push_str("group_by_date=off\n");
    }
    for id in &s.fav_themes {
        out.push_str(&format!("fav-theme={id}\n"));
    }
    for p in &s.fav_pictures {
        out.push_str(&format!("fav-picture={}\n", p.display()));
    }
    for slug in &s.collapsed_families {
        out.push_str(&format!("collapsed-family={slug}\n"));
    }
    out
}

pub fn load_from(path: &Path) -> Settings {
    std::fs::read_to_string(path).map(|t| parse(&t)).unwrap_or_default()
}

pub fn save_to(path: &Path, s: &Settings) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, render(s));
}

pub fn load() -> Settings {
    path().map(|p| load_from(&p)).unwrap_or_default()
}

/// The single gate every settings write passes through. `review` is passed in explicitly so a
/// test can prove the gate with an isolated path — the real user's `settings.txt` is never written
/// by a test. Production passes [`review_mode()`].
fn persist_to(path: Option<&Path>, s: &Settings, review: bool) {
    if review {
        return;
    }
    if let Some(p) = path {
        save_to(p, s);
    }
}

pub fn save(s: &Settings) {
    let path = path();
    persist_to(path.as_deref(), s, review_mode());
}

/// Change one setting and keep the others.
pub fn update(f: impl FnOnce(&mut Settings)) {
    let mut s = load();
    f(&mut s);
    save(&s);
}

// ---- named ticket presets --------------------------------------------------------------------
//
// Kept in their own `presets.txt` next to `settings.txt`, because a preset is a block of many
// values (a body can be several lines) while settings are flat `key=value` lines. Like this whole
// file, the types below are plain data only: `settings.rs` is also compiled into `tronic-mcp`,
// which has no renderer and no `app::IconPlacement`. `app.rs` converts to and from its own types.

/// How many named tickets are kept. The oldest goes when a new name arrives at the cap.
pub const MAX_PRESETS: usize = 16;

/// One pictogram pinned to a saved ticket, in paper dots from the ticket's top-left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetIcon {
    pub name: String,
    pub x: i32,
    pub y: i32,
}

/// Everything that makes a ticket, stored under a name so it can be put back later. Floats are
/// saved as their bit patterns: that round-trips exactly and keeps this type `Eq` for the tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketPreset {
    pub name: String,
    /// `Theme::id()`, resolved back with `Theme::from_id`.
    pub theme: String,
    /// The text written on the body of the ticket.
    pub body: String,
    /// Non-empty values written in the theme's fields, by field key.
    pub fields: Vec<(String, String)>,
    /// `TextOpts::px`, `line_gap`, `margin_y` and `margin_x`, as `f32::to_bits()`.
    pub px: u32,
    pub line_gap: u32,
    pub margin_y: u32,
    pub margin_x: u32,
    /// `FontChoice::label()` and the `Align` variant's name.
    pub font: String,
    /// `FrameId::id()` of the ornament; empty in presets saved before frames existed.
    pub frame: String,
    pub align: String,
    pub invert: bool,
    pub break_anywhere: bool,
    pub density: usize,
    pub copies: usize,
    pub space_after: u8,
    /// `Mode::label()`.
    pub mode: String,
    pub placements: Vec<PresetIcon>,
    /// Shuffle presses and the closing line of a silly form (both change the drawn ticket).
    pub form_shuffle: u64,
    pub closing_line: bool,
}

impl TicketPreset {
    /// What a half-written block starts from, so a garbled line leaves a usable preset.
    fn blank(name: String) -> Self {
        TicketPreset {
            name,
            theme: "plain".into(),
            body: String::new(),
            fields: Vec::new(),
            px: 32.0_f32.to_bits(),
            line_gap: 0.0_f32.to_bits(),
            margin_y: 8.0_f32.to_bits(),
            margin_x: 8.0_f32.to_bits(),
            font: "Sans".into(),
            frame: String::new(),
            align: "Left".into(),
            invert: false,
            break_anywhere: false,
            density: 1,
            copies: 1,
            space_after: 0,
            mode: "Text".into(),
            placements: Vec::new(),
            form_shuffle: 0,
            closing_line: true,
        }
    }
}

pub fn presets_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("presets.txt"))
}

/// A value on one line: a body may hold newlines, and backslash starts the escape. The decoder
/// below is the exact inverse, so any text (including `=` and `,`) survives a save and a load.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            // A stray backslash at the end (or before an unknown letter) is just a backslash.
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Read the flat `preset=…` / `…` / `end` blocks. Unknown lines and values that do not parse are
/// ignored, like a garbled line in `settings.txt`: a bad file never brings the app down.
pub fn parse_presets(text: &str) -> Vec<TicketPreset> {
    let mut out = Vec::new();
    let mut current: Option<TicketPreset> = None;
    for line in text.lines() {
        let line = line.trim_end();
        if line == "end" {
            if let Some(p) = current.take() {
                out.push(p);
            }
            continue;
        }
        if let Some(v) = line.strip_prefix("preset=") {
            // An unterminated block still keeps what it had.
            if let Some(p) = current.take() {
                out.push(p);
            }
            current = Some(TicketPreset::blank(unescape(v)));
            continue;
        }
        let Some(p) = current.as_mut() else { continue };
        if let Some(v) = line.strip_prefix("theme=") {
            p.theme = unescape(v);
        } else if let Some(v) = line.strip_prefix("body=") {
            p.body = unescape(v);
        } else if let Some(v) = line.strip_prefix("field=") {
            if let Some((key, value)) = v.split_once('=') {
                let key = unescape(key);
                if !key.is_empty() {
                    p.fields.push((key, unescape(value)));
                }
            }
        } else if let Some(v) = line.strip_prefix("font=") {
            p.font = unescape(v);
        } else if let Some(v) = line.strip_prefix("frame=") {
            // Kept as written: `app` parses it with `FrameId::parse`, like the `_frame` field.
            // An unknown value simply means no frame, and an absent line means an old preset.
            p.frame = unescape(v);
        } else if let Some(v) = line.strip_prefix("align=") {
            p.align = unescape(v);
        } else if let Some(v) = line.strip_prefix("px=") {
            if let Ok(n) = v.parse() {
                p.px = n;
            }
        } else if let Some(v) = line.strip_prefix("line_gap=") {
            if let Ok(n) = v.parse() {
                p.line_gap = n;
            }
        } else if let Some(v) = line.strip_prefix("margin_y=") {
            if let Ok(n) = v.parse() {
                p.margin_y = n;
            }
        } else if let Some(v) = line.strip_prefix("margin_x=") {
            if let Ok(n) = v.parse() {
                p.margin_x = n;
            }
        } else if let Some(v) = line.strip_prefix("invert=") {
            p.invert = v == "on";
        } else if let Some(v) = line.strip_prefix("break=") {
            p.break_anywhere = v == "on";
        } else if let Some(v) = line.strip_prefix("density=") {
            if let Ok(n) = v.parse() {
                p.density = n;
            }
        } else if let Some(v) = line.strip_prefix("copies=") {
            if let Ok(n) = v.parse() {
                p.copies = n;
            }
        } else if let Some(v) = line.strip_prefix("space_after=") {
            if let Ok(n) = v.parse::<u8>() {
                p.space_after = n.min(MAX_SPACE_MM);
            }
        } else if let Some(v) = line.strip_prefix("mode=") {
            p.mode = unescape(v);
        } else if let Some(v) = line.strip_prefix("icon=") {
            // Split from the right so a name may itself contain a comma.
            let mut parts = v.rsplitn(3, ',');
            if let (Some(y), Some(x), Some(name)) = (parts.next(), parts.next(), parts.next()) {
                if let (Ok(x), Ok(y)) = (x.parse(), y.parse()) {
                    p.placements.push(PresetIcon { name: unescape(name), x, y });
                }
            }
        } else if let Some(v) = line.strip_prefix("shuffle=") {
            if let Ok(n) = v.parse() {
                p.form_shuffle = n;
            }
        } else if let Some(v) = line.strip_prefix("closing=") {
            p.closing_line = v != "off";
        }
    }
    if let Some(p) = current {
        out.push(p);
    }
    out.truncate(MAX_PRESETS);
    out
}

pub fn render_presets(presets: &[TicketPreset]) -> String {
    let mut out = String::new();
    for p in presets.iter().take(MAX_PRESETS) {
        out.push_str(&format!("preset={}\n", escape(&p.name)));
        out.push_str(&format!("theme={}\n", escape(&p.theme)));
        out.push_str(&format!("body={}\n", escape(&p.body)));
        for (key, value) in &p.fields {
            out.push_str(&format!("field={}={}\n", escape(key), escape(value)));
        }
        out.push_str(&format!("font={}\n", escape(&p.font)));
        // Omitted for an old, unframed preset: the file stays byte-for-byte what it was.
        if !p.frame.is_empty() {
            out.push_str(&format!("frame={}\n", escape(&p.frame)));
        }
        out.push_str(&format!("align={}\n", escape(&p.align)));
        out.push_str(&format!("px={}\n", p.px));
        out.push_str(&format!("line_gap={}\n", p.line_gap));
        out.push_str(&format!("margin_y={}\n", p.margin_y));
        out.push_str(&format!("margin_x={}\n", p.margin_x));
        out.push_str(&format!("invert={}\n", if p.invert { "on" } else { "off" }));
        out.push_str(&format!("break={}\n", if p.break_anywhere { "on" } else { "off" }));
        out.push_str(&format!("density={}\n", p.density));
        out.push_str(&format!("copies={}\n", p.copies));
        out.push_str(&format!("space_after={}\n", p.space_after.min(MAX_SPACE_MM)));
        out.push_str(&format!("mode={}\n", escape(&p.mode)));
        for icon in &p.placements {
            out.push_str(&format!("icon={},{},{}\n", escape(&icon.name), icon.x, icon.y));
        }
        out.push_str(&format!("shuffle={}\n", p.form_shuffle));
        out.push_str(&format!("closing={}\n", if p.closing_line { "on" } else { "off" }));
        out.push_str("end\n");
    }
    out
}

pub fn load_presets_from(path: &Path) -> Vec<TicketPreset> {
    std::fs::read_to_string(path).map(|t| parse_presets(&t)).unwrap_or_default()
}

pub fn save_presets_to(path: &Path, presets: &[TicketPreset]) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, render_presets(presets));
}

pub fn load_presets() -> Vec<TicketPreset> {
    presets_path().map(|p| load_presets_from(&p)).unwrap_or_default()
}

/// Same gate as [`persist_to`], for the named-ticket file.
fn persist_presets_to(path: Option<&Path>, presets: &[TicketPreset], review: bool) {
    if review {
        return;
    }
    if let Some(p) = path {
        save_presets_to(p, presets);
    }
}

pub fn save_presets(presets: &[TicketPreset]) {
    let path = presets_path();
    persist_presets_to(path.as_deref(), presets, review_mode());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_garbage_means_defaults() {
        for effects in [Some(true), Some(false), None] {
            for auto_print in [true, false] {
                for port in [Some(8080), None] {
                    let s = Settings {
                        effects,
                        gallery: Some(PathBuf::from(r"C:\Users\me\Pictures\memes = fun")),
                        auto_print,
                        space_after: 15,
                        port,
                        fav_themes: vec!["receipt".into(), "diner".into()],
                        fav_pictures: vec![PathBuf::from(r"C:\Users\me\Pictures\a = b.png")],
                        palette: "night".into(),
                        gallery_limit: 120,
                        group_by_date: false,
                        drawer_open: Some(true),
                        collapsed_families: vec!["shops".into(), "travel".into()],
                    };
                    assert_eq!(parse(&render(&s)), s);
                }
            }
        }
        assert_eq!(parse("effects=maybe\nnonsense\ngallery=\nautoprint=yes\nport=0"), Settings::default());
        assert_eq!(parse("port=70000"), Settings::default(), "out of range is ignored");
        assert_eq!(parse("fav-theme=\nfav-picture=").fav_themes.len(), 0, "empty favorites are ignored");
        assert_eq!(parse("fav-theme=a\nfav-theme=a").fav_themes, ["a"], "no duplicates");
        assert_eq!(parse(""), Settings::default());
    }

    #[test]
    fn saving_creates_the_folder_and_loading_reads_it_back() {
        let dir = std::env::temp_dir().join(format!("tronic-settings-test-{}", std::process::id()));
        let file = dir.join("nested").join("settings.txt");
        let s = Settings { effects: Some(false), gallery: Some(PathBuf::from("memes")), auto_print: true, space_after: 5, port: Some(9000), fav_themes: vec!["fortune".into()], fav_pictures: vec![], palette: "matrix".into(), gallery_limit: 64, group_by_date: false, drawer_open: Some(false), collapsed_families: vec!["retro".into()] };
        save_to(&file, &s);
        assert_eq!(load_from(&file), s);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load_from(&file), Settings::default(), "a missing file is just defaults");
    }

    #[test]
    fn the_review_gate_can_be_armed_and_read_back() {
        // `setup()` arms this once for the whole run; a normal run never touches it. No other
        // test reads the global flag, so toggling it here cannot race another test's writes.
        assert!(!review_mode(), "a normal run starts with persistence on");
        set_review_mode(true);
        assert!(review_mode(), "review mode arms the suppression");
        set_review_mode(false);
        assert!(!review_mode(), "and disarms it again");
    }

    #[test]
    fn review_gate_drops_settings_and_preset_writes_to_an_isolated_file() {
        // The exact gates `save()` and `save_presets()` use, with the flag passed explicitly so
        // no other test's persistence is suppressed and the real settings.txt is never touched.
        let dir = std::env::temp_dir().join(format!("tronic-review-settings-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.txt");
        let saved = Settings { effects: Some(false), palette: "night".into(), auto_print: false, space_after: 12, ..Settings::default() };
        let changed = Settings { effects: Some(true), palette: "matrix".into(), auto_print: true, ..Settings::default() };
        save_to(&file, &saved);
        assert_eq!(load_from(&file), saved, "the isolated baseline was written");

        persist_to(Some(&file), &changed, true);
        assert_eq!(load_from(&file), saved, "a review-mode settings write is dropped");
        persist_to(Some(&file), &changed, false);
        assert_eq!(load_from(&file), changed, "a normal settings write still lands");

        let preset_file = dir.join("presets.txt");
        let presets = vec![sample_preset("un")];
        let other = vec![sample_preset("deux")];
        save_presets_to(&preset_file, &presets);
        persist_presets_to(Some(&preset_file), &other, true);
        assert_eq!(load_presets_from(&preset_file).into_iter().map(|p| p.name).collect::<Vec<_>>(), ["un"], "preset writes are dropped too");
        persist_presets_to(Some(&preset_file), &other, false);
        assert_eq!(load_presets_from(&preset_file).into_iter().map(|p| p.name).collect::<Vec<_>>(), ["deux"], "and still saved normally");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_space_after_is_kept_in_millimetres_and_cut_at_the_cap() {
        assert_eq!(parse("").space_after, 0, "never chosen");
        assert_eq!(parse("space_after=12").space_after, 12);
        assert_eq!(parse("space_after= 12 ").space_after, 12, "the value is trimmed");
        assert_eq!(parse("space_after=400").space_after, MAX_SPACE_MM, "past the cap, the cap");
        assert_eq!(parse("space_after=-4").space_after, 0, "below zero, none");
        assert_eq!(parse("space_after=lots").space_after, 0, "not a number, the default");
        let s = Settings { space_after: 7, ..Settings::default() };
        assert_eq!(parse(&render(&s)).space_after, 7);
        assert!(!render(&Settings::default()).contains("space_after"), "nothing chosen, nothing written");
    }

    #[test]
    fn the_palette_is_kept_as_its_id() {
        assert_eq!(parse("").palette, "", "never chosen");
        assert_eq!(parse("palette= Halloween \n").palette, "halloween");
        let s = Settings { palette: "matrix".into(), ..Settings::default() };
        assert_eq!(parse(&render(&s)).palette, "matrix");
        assert!(!render(&Settings::default()).contains("palette"), "nothing chosen, nothing written");
    }

    #[test]
    fn gallery_settings_round_trip_and_garbled_values_are_clamped_or_defaulted() {
        assert_eq!(Settings::default().gallery_limit, 96);
        assert!(Settings::default().group_by_date);
        assert!(!render(&Settings::default()).contains("gallery_limit"), "nothing changed, nothing written");
        assert!(!render(&Settings::default()).contains("group_by_date"), "the default is on, not written");

        let s = Settings { gallery_limit: 120, group_by_date: false, ..Settings::default() };
        let text = render(&s);
        assert!(text.contains("gallery_limit=120\n"));
        assert!(text.contains("group_by_date=off\n"));
        assert_eq!(parse(&text), s, "both come back byte for byte");

        assert_eq!(parse("gallery_limit=10000").gallery_limit, MAX_GALLERY_LIMIT, "past the ceiling, the ceiling");
        assert_eq!(parse("gallery_limit=0").gallery_limit, 0);
        assert_eq!(parse("gallery_limit=nope").gallery_limit, DEFAULT_GALLERY_LIMIT, "not a number, the default");
        assert_eq!(parse("gallery_limit=-2").gallery_limit, DEFAULT_GALLERY_LIMIT);
        assert_eq!(parse("group_by_date=on").group_by_date, true);
        assert_eq!(parse("group_by_date=off").group_by_date, false);
        assert_eq!(parse("group_by_date=maybe").group_by_date, true, "garbled keeps the default");
        assert_eq!(parse("gallery_limit=12\ngroup_by_date=off").group_by_date, false, "both lines at once");
    }

    #[test]
    fn a_gallery_limit_saved_at_the_old_ceiling_soft_migrates_on_load() {
        // #403 lowered the ceiling from 240 to 120. A settings.txt written under the old
        // ceiling must load clamped (never rejected, never a crash, no manual edit), values
        // inside the new range must survive untouched, and the next save writes the
        // normalized value back (`render` clamps the same way `parse` does).
        assert_eq!(MAX_GALLERY_LIMIT, 120, "the settings ceiling was lowered to 120");
        assert_eq!(DEFAULT_GALLERY_LIMIT, 96, "the default is unchanged");
        assert!(DEFAULT_GALLERY_LIMIT < MAX_GALLERY_LIMIT, "the default stays below the lowered ceiling");

        let migrated = parse("gallery_limit=240");
        assert_eq!(migrated.gallery_limit, 120, "saved at the old ceiling, loads at the new one");
        assert_eq!(migrated.gallery_limit, MAX_GALLERY_LIMIT);
        assert!(render(&migrated).contains("gallery_limit=120\n"), "the next save normalizes the value");
        assert!(!render(&migrated).contains("240"), "the old ceiling is not written back");

        assert_eq!(parse("gallery_limit=121").gallery_limit, 120, "just past the new ceiling, the ceiling");
        let kept = parse("gallery_limit=60");
        assert_eq!(kept.gallery_limit, 60, "a value inside the range is preserved");
        assert!(render(&kept).contains("gallery_limit=60\n"), "and saved back as it was");
        assert_eq!(parse(&render(&kept)).gallery_limit, 60, "and round-trips");
    }

    #[test]
    fn drawer_open_round_trips_and_garbled_values_mean_none() {
        assert_eq!(Settings::default().drawer_open, None, "never chosen");
        assert!(!render(&Settings::default()).contains("drawer="), "nothing chosen, nothing written");
        for (value, expected) in [(Some(true), "drawer=on\n"), (Some(false), "drawer=off\n")] {
            let s = Settings { drawer_open: value, ..Settings::default() };
            assert!(render(&s).contains(expected), "rendered as {expected:?}");
            assert_eq!(parse(&render(&s)), s, "the drawer flag comes back");
        }
        assert_eq!(parse("drawer=on").drawer_open, Some(true));
        assert_eq!(parse("drawer=off").drawer_open, Some(false));
        assert_eq!(parse("drawer=maybe").drawer_open, None, "a garbled value is not a choice");
        assert_eq!(parse("drawer=").drawer_open, None);
    }

    #[test]
    fn collapsed_families_round_trip_deduplicated_in_first_seen_order() {
        assert!(Settings::default().collapsed_families.is_empty());
        assert!(!render(&Settings::default()).contains("collapsed-family="), "none folded, nothing written");
        let s = Settings { collapsed_families: vec!["shops".into(), "old-world".into()], ..Settings::default() };
        let text = render(&s);
        assert!(text.contains("collapsed-family=shops\n"));
        assert!(text.contains("collapsed-family=old-world\n"));
        assert_eq!(parse(&text), s, "the folded families come back in order");
        // Repeated lines keep the first occurrence; blank slugs are skipped and values trimmed.
        let parsed = parse("collapsed-family=shops\ncollapsed-family=travel\ncollapsed-family=shops\ncollapsed-family=\ncollapsed-family=  \ncollapsed-family= retro \ncollapsed-family=travel\n");
        assert_eq!(parsed.collapsed_families, ["shops", "travel", "retro"]);
    }

    #[test]
    fn a_legacy_settings_file_has_no_drawer_flag_or_folded_families() {
        let parsed = parse("effects=on\ngallery_limit=120\ngroup_by_date=off\nfav-theme=receipt\n");
        assert_eq!(parsed.drawer_open, None, "no drawer line in an old file means never chosen");
        assert!(parsed.collapsed_families.is_empty(), "and no family was left folded");
    }

    #[test]
    fn the_config_folder_follows_each_systems_convention() {
        let o = |s: &'static str| Some(OsStr::new(s));
        // Windows keeps the path it always had.
        assert_eq!(config_dir_for(Os::Windows, o("AppData"), o("/ignored"), o("/ignored")), Some(PathBuf::from("AppData").join("TronicPrinter")));
        assert_eq!(config_dir_for(Os::Windows, None, None, o("home")), None);
        assert_eq!(config_dir_for(Os::MacOs, None, None, o("/Users/me")), Some(PathBuf::from("/Users/me/Library/Application Support/TronicPrinter")));
        assert_eq!(config_dir_for(Os::MacOs, None, None, None), None);
        let abs = if cfg!(windows) { r"C:\xdg" } else { "/xdg" };
        assert_eq!(config_dir_for(Os::Other, None, o(abs), o("/home/me")), Some(PathBuf::from(abs).join("tronic-printer")));
        assert_eq!(config_dir_for(Os::Other, None, None, o("/home/me")), Some(PathBuf::from("/home/me/.config/tronic-printer")));
        assert_eq!(config_dir_for(Os::Other, None, o(""), o("/home/me")), Some(PathBuf::from("/home/me/.config/tronic-printer")), "empty is unset");
        assert_eq!(config_dir_for(Os::Other, None, o("relative"), o("/home/me")), Some(PathBuf::from("/home/me/.config/tronic-printer")), "relative is ignored");
        assert_eq!(config_dir_for(Os::Other, None, None, None), None);
    }

    #[test]
    fn this_machine_has_a_config_folder_for_settings() {
        // Every CI machine and desktop has HOME or APPDATA set.
        let p = path().expect("a config folder");
        assert!(p.ends_with("settings.txt"));
        assert!(p.parent().unwrap().ends_with(if cfg!(windows) || cfg!(target_os = "macos") { "TronicPrinter" } else { "tronic-printer" }));
    }

    fn sample_preset(name: &str) -> TicketPreset {
        TicketPreset {
            name: name.into(),
            theme: "receipt".into(),
            body: "deux\nlignes = avec un = et une \\ virgule, tout ça".into(),
            fields: vec![("store".into(), "LE SHOP = 24h".into()), ("address".into(), "rue\ndes Rêves".into())],
            px: 27.5_f32.to_bits(),
            line_gap: 1.25_f32.to_bits(),
            margin_y: 8.0_f32.to_bits(),
            margin_x: 8.0_f32.to_bits(),
            font: "Old English".into(),
            frame: "lace".into(),
            align: "Center".into(),
            invert: true,
            break_anywhere: true,
            density: 2,
            copies: 3,
            space_after: MAX_SPACE_MM,
            mode: "Text".into(),
            placements: vec![PresetIcon { name: "star-fill".into(), x: 24, y: 24 }, PresetIcon { name: "a,b".into(), x: -3, y: 500 }],
            form_shuffle: 42,
            closing_line: false,
        }
    }

    #[test]
    fn a_preset_round_trips_with_newlines_and_every_field() {
        let p = sample_preset("mon ticket");
        let text = render_presets(&[p.clone()]);
        assert!(text.starts_with("preset=mon ticket\n"));
        assert!(text.ends_with("end\n"));
        assert_eq!(parse_presets(&text), [p], "everything comes back, byte for byte");
    }

    #[test]
    fn a_preset_saved_before_frames_still_round_trips_without_one() {
        let mut p = sample_preset("vieux");
        p.frame.clear();
        let text = render_presets(&[p.clone()]);
        assert!(!text.contains("frame="), "no frame line for a preset saved before frames");
        assert_eq!(parse_presets(&text), [p], "the old file still reads back unchanged");

        let old = parse_presets("preset=ancien\ntheme=receipt\nbody=vieux\nend\n");
        assert_eq!(old.len(), 1);
        assert!(old[0].frame.is_empty(), "an absent line is no frame, not a garbled one");
    }

    #[test]
    fn two_presets_do_not_mix_and_the_file_is_capped() {
        let a = sample_preset("premier");
        let b = TicketPreset { name: "deuxième".into(), theme: "diner".into(), ..sample_preset("ignored") };
        let all: Vec<TicketPreset> = (0..20).map(|i| TicketPreset { name: format!("p{i}"), ..sample_preset("ignored") }).collect();
        let parsed = parse_presets(&render_presets(&all));
        assert_eq!(parsed.len(), MAX_PRESETS, "no more than the cap is read back");
        assert_eq!(&parsed[0].name, "p0");
        assert_eq!(&parsed[15].name, "p15");
        assert_eq!(parse_presets(&render_presets(&[a, b])).into_iter().map(|p| p.name).collect::<Vec<_>>(), ["premier", "deuxième"]);
    }

    #[test]
    fn garbled_preset_lines_do_not_panic_or_keep_a_half_block() {
        let text = "preset=cassé\ntheme=\npx=not a number\nspace_after=99\nicon=nope\nfield=no-equals\n\n nonsense\nend\nstray\n";
        let parsed = parse_presets(text);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].name, "cassé");
        assert_eq!(parsed[0].px, 32.0_f32.to_bits(), "a bad number leaves the default");
        assert_eq!(parsed[0].space_after, MAX_SPACE_MM, "out of range is clamped");
        assert!(parsed[0].placements.is_empty());
        assert!(parsed[0].fields.is_empty());
        assert!(parse_presets("").is_empty());
    }

    #[test]
    fn saving_presets_creates_the_folder_and_loading_reads_them_back() {
        let dir = std::env::temp_dir().join(format!("tronic-presets-settings-test-{}", std::process::id()));
        let file = dir.join("nested").join("presets.txt");
        save_presets_to(&file, &[sample_preset("ici"), sample_preset("là")]);
        assert_eq!(load_presets_from(&file).into_iter().map(|p| p.name).collect::<Vec<_>>(), ["ici", "là"]);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(load_presets_from(&file).is_empty(), "a missing file is just no presets");
    }
}
