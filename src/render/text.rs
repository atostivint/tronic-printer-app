//! Text to bitmap, with the fonts the system ships.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use fontdue::layout::{CoordinateSystem, HorizontalAlign, Layout, LayoutSettings, TextStyle, WrapStyle};
use fontdue::{Font, FontSettings};

use crate::protocol::{Bitmap, WIDTH_DOTS};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontChoice {
    Sans,
    Bold,
    Mono,
    Serif,
    Script,
    /// Fonts the themes use; each falls back to a plainer family when Windows lacks it.
    OldEnglish,
    Stencil,
    Impact,
    Playbill,
    Typewriter,
    Chancery,
    Papyrus,
    Ocr,
    Marker,
    /// Windows' symbol font: ✂ ✈ ★ ♈ …
    Symbols,
}

impl FontChoice {
    /// Every face the chooser offers, in display order. The first entry is the default of
    /// `TextOpts`; keep it there so a fresh install still prints the same ticket.
    pub const ALL: [FontChoice; 15] = [
        FontChoice::Sans,
        FontChoice::Bold,
        FontChoice::Mono,
        FontChoice::Serif,
        FontChoice::Script,
        FontChoice::OldEnglish,
        FontChoice::Stencil,
        FontChoice::Impact,
        FontChoice::Playbill,
        FontChoice::Typewriter,
        FontChoice::Chancery,
        FontChoice::Papyrus,
        FontChoice::Ocr,
        FontChoice::Marker,
        FontChoice::Symbols,
    ];

    /// Stable machine id. The first five are the slugs the CLI already accepts; the others keep
    /// the same lowercase/hyphen shape. Never rename one: ids are saved and typed by people.
    pub fn id(self) -> &'static str {
        match self {
            FontChoice::Sans => "sans",
            FontChoice::Bold => "bold",
            FontChoice::Mono => "mono",
            FontChoice::Serif => "serif",
            FontChoice::Script => "script",
            FontChoice::OldEnglish => "old-english",
            FontChoice::Stencil => "stencil",
            FontChoice::Impact => "impact",
            FontChoice::Playbill => "playbill",
            FontChoice::Typewriter => "typewriter",
            FontChoice::Chancery => "chancery",
            FontChoice::Papyrus => "papyrus",
            FontChoice::Ocr => "ocr",
            FontChoice::Marker => "marker",
            FontChoice::Symbols => "symbols",
        }
    }

    /// Look up by id. The two aliases the CLI has always accepted stay accepted.
    pub fn by_id(id: &str) -> Option<Self> {
        Some(match id {
            "sans" => FontChoice::Sans,
            "bold" => FontChoice::Bold,
            "mono" | "monospace" => FontChoice::Mono,
            "serif" => FontChoice::Serif,
            "script" | "handwriting" => FontChoice::Script,
            "old-english" => FontChoice::OldEnglish,
            "stencil" => FontChoice::Stencil,
            "impact" => FontChoice::Impact,
            "playbill" => FontChoice::Playbill,
            "typewriter" => FontChoice::Typewriter,
            "chancery" => FontChoice::Chancery,
            "papyrus" => FontChoice::Papyrus,
            "ocr" => FontChoice::Ocr,
            "marker" => FontChoice::Marker,
            "symbols" => FontChoice::Symbols,
            _ => return None,
        })
    }

    /// The name on a chip: plain words, not enum spellings. `label()` is deliberately left alone —
    /// it is the string presets have saved for years, so changing it would orphan them.
    pub fn display_name(self) -> &'static str {
        match self {
            FontChoice::Sans => "Sans",
            FontChoice::Bold => "Bold",
            FontChoice::Mono => "Monospaced",
            FontChoice::Serif => "Serif",
            FontChoice::Script => "Handwriting",
            FontChoice::OldEnglish => "Old English",
            FontChoice::Stencil => "Stencil",
            FontChoice::Impact => "Impact",
            FontChoice::Playbill => "Newspaper",
            FontChoice::Typewriter => "Typewriter",
            FontChoice::Chancery => "Chancery",
            FontChoice::Papyrus => "Papyrus",
            FontChoice::Ocr => "OCR",
            FontChoice::Marker => "Marker",
            FontChoice::Symbols => "Symbols",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FontChoice::Sans => "Sans",
            FontChoice::Bold => "Bold",
            FontChoice::Mono => "Mono",
            FontChoice::Serif => "Serif",
            FontChoice::Script => "Script",
            FontChoice::OldEnglish => "Old English",
            FontChoice::Stencil => "Stencil",
            FontChoice::Impact => "Impact",
            FontChoice::Playbill => "Playbill",
            FontChoice::Typewriter => "Typewriter",
            FontChoice::Chancery => "Chancery",
            FontChoice::Papyrus => "Papyrus",
            FontChoice::Ocr => "OCR",
            FontChoice::Marker => "Marker",
            FontChoice::Symbols => "Symbols",
        }
    }

    fn files(self) -> &'static [&'static str] {
        match self {
            FontChoice::Sans => &["segoeui.ttf", "arial.ttf", "calibri.ttf", "tahoma.ttf"],
            FontChoice::Bold => &["segoeuib.ttf", "arialbd.ttf", "calibrib.ttf", "tahomabd.ttf"],
            FontChoice::Mono => &["consola.ttf", "cour.ttf", "lucon.ttf"],
            FontChoice::Serif => &["georgia.ttf", "times.ttf", "cambria.ttc"],
            FontChoice::Script => &["segoepr.ttf", "comic.ttf", "ink free.ttf", "inkfree.ttf"],
            FontChoice::OldEnglish => &["OLDENGL.TTF", "georgiab.ttf", "timesbd.ttf", "arialbd.ttf"],
            FontChoice::Stencil => &["STENCIL.TTF", "impact.ttf", "arialbd.ttf"],
            FontChoice::Impact => &["impact.ttf", "ariblk.ttf", "arialbd.ttf"],
            FontChoice::Playbill => &["PLAYBILL.TTF", "impact.ttf", "arialbd.ttf"],
            FontChoice::Typewriter => &["cour.ttf", "couri.ttf", "consola.ttf"],
            FontChoice::Chancery => &["LCALLIG.TTF", "MTCORSVA.TTF", "FRSCRIPT.TTF", "segoepr.ttf", "georgiai.ttf"],
            FontChoice::Papyrus => &["PAPYRUS.TTF", "GARA.TTF", "georgia.ttf", "times.ttf"],
            FontChoice::Ocr => &["OCRAEXT.TTF", "consola.ttf", "cour.ttf"],
            FontChoice::Marker => &["MAGNETOB.TTF", "segoepr.ttf", "comic.ttf", "arialbd.ttf"],
            FontChoice::Symbols => &["seguisym.ttf", "segoeui.ttf", "arial.ttf"],
        }
    }

    /// Faces the other systems ship, tried after [`FontChoice::files`]. macOS keeps its extra
    /// faces in `Fonts/Supplemental`; Linux has DejaVu and Liberation, which are what a stock
    /// Ubuntu image carries (and what `ci.yml` installs). Every choice ends on a plain sans, so
    /// text always draws somewhere.
    fn others(self) -> &'static [&'static str] {
        match self {
            FontChoice::Sans => &["arial.ttf", "helvetica.ttc", "dejavusans.ttf", "liberationsans-regular.ttf"],
            FontChoice::Bold => &["arial bold.ttf", "dejavusans-bold.ttf", "liberationsans-bold.ttf"],
            FontChoice::Mono => &["courier new.ttf", "menlo.ttc", "dejavusansmono.ttf", "liberationmono-regular.ttf"],
            FontChoice::Serif => &["times new roman.ttf", "georgia.ttf", "dejavuserif.ttf", "liberationserif-regular.ttf"],
            FontChoice::Script => &["comic sans ms.ttf", "dejavusans-oblique.ttf", "dejavusans.ttf"],
            FontChoice::OldEnglish => &["arial bold.ttf", "dejavusans-bold.ttf", "dejavusans.ttf"],
            FontChoice::Stencil => &["stencil.ttf", "arial bold.ttf", "dejavusans-bold.ttf"],
            FontChoice::Impact => &["impact.ttf", "arial bold.ttf", "dejavusans-bold.ttf"],
            FontChoice::Playbill => &["impact.ttf", "arial bold.ttf", "dejavusans-bold.ttf"],
            FontChoice::Typewriter => &["courier new.ttf", "menlo.ttc", "dejavusansmono.ttf"],
            FontChoice::Chancery => &["comic sans ms.ttf", "dejavusans-oblique.ttf", "dejavusans.ttf"],
            FontChoice::Papyrus => &["papyrus.ttf", "georgia.ttf", "dejavuserif.ttf"],
            FontChoice::Ocr => &["courier new.ttf", "dejavusansmono.ttf"],
            FontChoice::Marker => &["comic sans ms.ttf", "arial bold.ttf", "dejavusans-bold.ttf"],
            FontChoice::Symbols => &["arial unicode.ttf", "dejavusans.ttf"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextOpts {
    /// Glyph height in dots (203 dpi: 32 dots is about 4 mm).
    pub px: f32,
    pub font: FontChoice,
    pub align: Align,
    /// White on black.
    pub invert: bool,
    /// Break anywhere instead of at spaces; for terminal output and fixed columns.
    pub break_anywhere: bool,
    /// Extra dots between lines.
    pub line_gap: f32,
    /// Blank dots above and below the text.
    pub margin_y: f32,
    /// Blank dots left and right of the text.
    pub margin_x: f32,
}

impl Default for TextOpts {
    fn default() -> Self {
        TextOpts { px: 32.0, font: FontChoice::Sans, align: Align::Left, invert: false, break_anywhere: false, line_gap: 0.0, margin_y: MARGIN, margin_x: MARGIN }
    }
}

const MARGIN: f32 = 8.0;

/// The directories searched for fonts, in order. Windows keeps `WINDIR\Fonts`, which is where the
/// app has always looked; macOS and Linux have their stock places. `TRONIC_FONT_DIR` replaces the
/// list, for a test that wants a known set of faces.
fn font_dirs() -> Vec<PathBuf> {
    if let Some(d) = std::env::var_os("TRONIC_FONT_DIR") {
        return vec![PathBuf::from(d)];
    }
    if cfg!(windows) {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        vec![PathBuf::from(windir).join("Fonts")]
    } else if cfg!(target_os = "macos") {
        let mut dirs = vec![PathBuf::from("/System/Library/Fonts"), PathBuf::from("/System/Library/Fonts/Supplemental"), PathBuf::from("/Library/Fonts")];
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join("Library/Fonts"));
        }
        dirs
    } else {
        vec![PathBuf::from("/usr/share/fonts"), PathBuf::from("/usr/local/share/fonts")]
    }
}

/// Every font file under those directories, by lower-case name, so a list can ask for
/// "segoepr.ttf" on Windows and "dejavusans.ttf" on Linux without caring which exists.
fn font_index() -> &'static HashMap<String, PathBuf> {
    static INDEX: OnceLock<HashMap<String, PathBuf>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut map = HashMap::new();
        for dir in font_dirs() {
            collect(&dir, 0, &mut map);
        }
        map
    })
}

fn collect(dir: &Path, depth: usize, map: &mut HashMap<String, PathBuf>) {
    // Three levels is enough for the distro layouts (`truetype/dejavu/DejaVuSans.ttf`); the cap
    // also stops a symlink loop from running away.
    if depth > 3 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, depth + 1, map);
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let name = name.to_ascii_lowercase();
        if [".ttf", ".ttc", ".otf"].iter().any(|e| name.ends_with(e)) {
            map.entry(name).or_insert(path);
        }
    }
}

/// Tried by every choice after its own list, so text draws as soon as the system has one plain
/// sans: a name tag set in Arial is the wrong face, which is better than no ticket.
const LAST_RESORT: &[&str] = &["arial.ttf", "segoeui.ttf", "helvetica.ttc", "dejavusans.ttf", "liberationsans-regular.ttf"];

/// A face and the file it came from. Printing needs only the face; the chooser also shows the
/// file, so a missing "Old English" never masquerades as the real thing.
struct LoadedFont {
    font: Arc<Font>,
    face: String,
}

fn load(choice: FontChoice) -> Result<Arc<LoadedFont>, String> {
    static CACHE: OnceLock<Mutex<HashMap<FontChoice, Arc<LoadedFont>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(f) = cache.lock().unwrap().get(&choice) {
        return Ok(f.clone());
    }
    let index = font_index();
    for name in choice.files().iter().chain(choice.others()).chain(LAST_RESORT.iter()) {
        let Some(path) = index.get(&name.to_ascii_lowercase()) else { continue };
        let Ok(bytes) = std::fs::read(path) else { continue };
        if let Ok(f) = Font::from_bytes(bytes, FontSettings::default()) {
            let face = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| name.to_string());
            let loaded = Arc::new(LoadedFont { font: Arc::new(f), face });
            cache.lock().unwrap().insert(choice, loaded.clone());
            return Ok(loaded);
        }
    }
    let dirs: Vec<String> = font_dirs().iter().map(|d| d.display().to_string()).collect();
    Err(format!("no {} font found in {}", choice.label(), dirs.join(", ")))
}

fn font(choice: FontChoice) -> Result<Arc<Font>, String> {
    Ok(load(choice)?.font.clone())
}

/// The chip caption for the face fontdue actually opened. A stand-in is marked `(fallback)`
/// so a machine without the advertised face never pretends it has it.
fn face_caption(face: &str, original: bool) -> String {
    if original { face.to_string() } else { format!("{face} (fallback)") }
}

impl FontChoice {
    /// True only when the file fontdue opened is the face this choice advertises. The later names
    /// in files() are replacements (Old English -> georgiab.ttf, Stencil -> impact.ttf, ...),
    /// so matching any of them would hide a missing face instead of flagging the fallback.
    fn is_original_face(self, loaded_face: &str) -> bool {
        self.files().first().is_some_and(|n| n.eq_ignore_ascii_case(loaded_face))
    }

    /// The file fontdue really loaded, with a marker when it came from a fallback list instead of
    /// the face's own files. Shown under the chips: "Arial (fallback)" tells the truth about a
    /// machine that lacks the advertised face.
    pub fn resolved_face(self) -> String {
        match load(self) {
            Ok(loaded) => face_caption(&loaded.face, self.is_original_face(&loaded.face)),
            Err(_) => "unavailable".into(),
        }
    }

    /// A tiny "Aa" rasterized by the very same face and threshold as a printed ticket, for the
    /// chooser's chip. It never records drawn strings, so themed tickets keep their own field
    /// attribution. Cached: a view rebuild asks for all fifteen on every frame.
    pub fn sample_bitmap(self) -> Result<Bitmap, String> {
        static CACHE: OnceLock<Mutex<HashMap<FontChoice, Bitmap>>> = OnceLock::new();
        let cache = CACHE.get_or_init(Default::default);
        if let Some(b) = cache.lock().unwrap().get(&self) {
            return Ok(b.clone());
        }
        let loaded = load(self)?;
        let (w, h, margin, px) = (48usize, 30usize, 2.0f32, 22.0f32);
        let mut layout = Layout::new(CoordinateSystem::PositiveYDown);
        layout.reset(&LayoutSettings {
            max_width: Some((w as f32 - 2.0 * margin).max(8.0)),
            horizontal_align: HorizontalAlign::Center,
            line_height: 1.0,
            ..LayoutSettings::default()
        });
        layout.append(&[&*loaded.font], &TextStyle::new("Aa", px, 0));
        let mut gray = vec![255u8; w * h];
        for glyph in layout.glyphs() {
            if glyph.width == 0 || glyph.height == 0 { continue }
            let (metrics, coverage) = loaded.font.rasterize_config(glyph.key);
            for gy in 0..metrics.height {
                for gx in 0..metrics.width {
                    let x = (glyph.x + margin) as i64 + gx as i64;
                    let y = (glyph.y + margin) as i64 + gy as i64;
                    if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 { continue }
                    let cell = &mut gray[y as usize * w + x as usize];
                    *cell = (*cell).min(255 - coverage[gy * metrics.width + gx]);
                }
            }
        }
        let mut bitmap = Bitmap::blank_at(w, h);
        for y in 0..h {
            for x in 0..w {
                if gray[y * w + x] < 128 { bitmap.set(x, y); }
            }
        }
        cache.lock().unwrap().insert(self, bitmap.clone());
        Ok(bitmap)
    }
}

/// The columns between which a bitmap has ink, or `None` when it is blank.
pub fn ink_span(b: &Bitmap) -> Option<(usize, usize)> {
    let mut span: Option<(usize, usize)> = None;
    for y in 0..b.height {
        for x in 0..WIDTH_DOTS {
            if b.get(x, y) {
                span = Some(match span {
                    None => (x, x),
                    Some((a, z)) => (a.min(x), z.max(x)),
                });
            }
        }
    }
    span
}

thread_local! {
    /// The strings drawn since the last [`take_drawn`], while [`record_drawn`] is on: how a themed
    /// ticket finds which part of itself (a field, the text) each element shows.
    static DRAWN: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

/// Start (or stop) remembering the strings that are drawn.
pub fn record_drawn(on: bool) {
    DRAWN.with(|d| *d.borrow_mut() = on.then(Vec::new));
}

/// The strings drawn since the last call.
pub fn take_drawn() -> Vec<String> {
    DRAWN.with(|d| d.borrow_mut().as_mut().map(std::mem::take).unwrap_or_default())
}

/// Text wrapped to `width` dots. An empty string is an error so the UI can say so.
///
/// The pocket rolls are 384 dots wide; a label is 112, so the paper width has to be given.
pub fn text_at(width: usize, text: &str, opts: TextOpts) -> Result<Bitmap, String> {
    if text.trim().is_empty() {
        return Err("nothing to print".into());
    }
    DRAWN.with(|d| {
        if let Some(v) = d.borrow_mut().as_mut() {
            v.push(text.to_string());
        }
    });
    let font = font(opts.font)?;
    let mut layout = Layout::new(CoordinateSystem::PositiveYDown);
    layout.reset(&LayoutSettings {
        max_width: Some((width as f32 - 2.0 * opts.margin_x).max(8.0)),
        wrap_style: if opts.break_anywhere { WrapStyle::Letter } else { WrapStyle::Word },
        horizontal_align: match opts.align {
            Align::Left => HorizontalAlign::Left,
            Align::Center => HorizontalAlign::Center,
            Align::Right => HorizontalAlign::Right,
        },
        line_height: 1.0 + opts.line_gap / opts.px.max(1.0),
        ..LayoutSettings::default()
    });
    layout.append(&[&*font], &TextStyle::new(text, opts.px, 0));

    let height = layout.height().ceil() as usize + 2 * opts.margin_y as usize;
    let mut gray = vec![255u8; width * height];
    for glyph in layout.glyphs() {
        if glyph.width == 0 || glyph.height == 0 {
            continue;
        }
        let (metrics, coverage) = font.rasterize_config(glyph.key);
        for gy in 0..metrics.height {
            for gx in 0..metrics.width {
                let x = (glyph.x + opts.margin_x) as i64 + gx as i64;
                let y = (glyph.y + opts.margin_y) as i64 + gy as i64;
                if x < 0 || y < 0 || x >= width as i64 || y >= height as i64 {
                    continue;
                }
                let cell = &mut gray[y as usize * width + x as usize];
                *cell = (*cell).min(255 - coverage[gy * metrics.width + gx]);
            }
        }
    }
    let mut bitmap = Bitmap::blank_at(width, height);
    for y in 0..height {
        for x in 0..width {
            if (gray[y * width + x] < 128) != opts.invert {
                bitmap.set(x, y);
            }
        }
    }
    Ok(bitmap)
}

/// Text wrapped to the pocket roll ([`WIDTH_DOTS`]). An empty string is an error so the UI can
/// say so.
pub fn text(text: &str, opts: TextOpts) -> Result<Bitmap, String> {
    text_at(WIDTH_DOTS, text, opts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_is_refused() {
        assert!(text("   ", TextOpts::default()).is_err());
    }

    #[test]
    fn text_prints_something_and_inverting_flips_the_paper() {
        let normal = text("Hello", TextOpts::default()).unwrap();
        let inverted = text("Hello", TextOpts { invert: true, ..TextOpts::default() }).unwrap();
        let ink = |b: &Bitmap| b.data.iter().map(|x| x.count_ones()).sum::<u32>();
        assert!(ink(&normal) > 0);
        assert!(ink(&inverted) > ink(&normal), "white on black covers more of the paper");
    }

    #[test]
    fn the_vertical_margin_is_adjustable_so_live_batches_can_join() {
        let loose = text("a", TextOpts::default()).unwrap();
        let tight = text("a", TextOpts { margin_y: 0.0, ..TextOpts::default() }).unwrap();
        assert_eq!(loose.height - tight.height, 16);
    }

    #[test]
    fn long_text_wraps_into_a_taller_ticket() {
        let short = text("one line", TextOpts::default()).unwrap();
        let long = text(&"word ".repeat(60), TextOpts::default()).unwrap();
        assert!(long.height > short.height * 3);
    }

    #[test]
    fn text_at_112_renders_a_112_dot_bitmap() {
        let opts = TextOpts { px: 18.0, margin_x: 6.0, margin_y: 0.0, ..TextOpts::default() };
        let short = text_at(112, "Hello label", opts).unwrap();
        assert_eq!((short.width, short.width_bytes()), (112, 14), "112 dots is 14 whole bytes");
        assert!(short.height > 0);
        assert!(short.data.iter().any(|b| *b != 0), "the text draws ink");
        // A line far longer than the label wraps instead of running off the paper or panicking.
        let long = text_at(112, &"word ".repeat(80), opts).unwrap();
        assert_eq!(long.width, 112);
        assert!(long.height > short.height * 3);
        assert!(text_at(112, "", opts).is_err(), "an empty label line is still refused");
    }

    #[test]
    fn every_font_has_a_stable_id_and_a_readable_name() {
        assert_eq!(FontChoice::ALL.len(), 15);
        let mut ids = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for f in FontChoice::ALL {
            assert!(ids.insert(f.id()), "{}: id repeated", f.id());
            assert!(names.insert(f.display_name()), "{}: name repeated", f.display_name());
            assert_eq!(FontChoice::by_id(f.id()), Some(f), "{} does not round-trip", f.id());
            assert!(!f.label().is_empty(), "the saved preset label must stay usable");
        }
        // The labels presets already hold are untouched, even where the chip says something
        // friendlier ("Handwriting", "Newspaper").
        assert_eq!(FontChoice::Script.label(), "Script");
        assert_eq!(FontChoice::Playbill.label(), "Playbill");
        assert_eq!(FontChoice::Ocr.label(), "OCR");
        assert_eq!(FontChoice::by_id("handwriting"), Some(FontChoice::Script));
        assert_eq!(FontChoice::by_id("monospace"), Some(FontChoice::Mono));
        assert_eq!(FontChoice::by_id("no-such-font"), None);
        assert_eq!(FontChoice::ALL[0], FontChoice::Sans, "the default face stays first");
    }

    #[test]
    fn a_font_sample_is_drawn_by_the_same_resolver_and_is_repeatable() {
        for f in FontChoice::ALL {
            let a = f.sample_bitmap().unwrap_or_else(|e| panic!("{}: {e}", f.id()));
            let b = f.sample_bitmap().unwrap();
            assert_eq!(a, b, "{}: the same face gave two different samples", f.id());
            assert_eq!((a.width, a.height), (48, 30));
            assert!(a.data.iter().any(|byte| *byte != 0), "{}: the sample is blank", f.id());
            // The name shown under the chips is the file fontdue really opened, not a wish.
            assert!(!f.resolved_face().is_empty());
        }
    }

    #[test]
    fn a_stand_in_face_is_marked_as_a_fallback() {
        // Pure decision logic: no font installed on this machine is needed. Only the FIRST name
        // in files() is the advertised face; the later ones are replacements and must be marked.
        assert!(FontChoice::Impact.is_original_face("impact.ttf"));
        assert!(FontChoice::Impact.is_original_face("IMPACT.TTF"), "face names are case-insensitive");
        assert!(FontChoice::OldEnglish.is_original_face("OLDENGL.TTF"));
        // georgiab.ttf is listed in files(), but it is a stand-in for Old English. The old
        // any() check took it for the real face and hid the fallback.
        assert!(!FontChoice::OldEnglish.is_original_face("georgiab.ttf"));
        assert!(!FontChoice::Stencil.is_original_face("impact.ttf"));
        assert!(!FontChoice::Symbols.is_original_face("segoeui.ttf"));
        // The marker lives in the caption, and only a stand-in gets it.
        assert_eq!(face_caption("impact.ttf", FontChoice::Impact.is_original_face("impact.ttf")), "impact.ttf");
        assert_eq!(
            face_caption("georgiab.ttf", FontChoice::OldEnglish.is_original_face("georgiab.ttf")),
            "georgiab.ttf (fallback)"
        );
    }
}
