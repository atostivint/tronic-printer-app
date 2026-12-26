//! Paper designs drawn as SVG instead of dot by dot: a tag template (the 240 × 112 design page) and
//! a pocket ticket (384 dots wide). `resvg` parses and rasterises them in pure Rust, so a design is
//! a file to draw in an editor rather than a pile of `draw::hline` calls.
//!
//! Two things are easy to get wrong here:
//! - `usvg::Options::default()` ships an **empty** font database, so a template's `<text>` would
//!   silently print nothing at all. The system fonts are loaded once, below.
//! - A design is drawn at the dot size of the paper, one SVG user unit to one dot, and rendered
//!   with an identity transform: a template authored at another size is not scaled for you.

use std::sync::{Arc, OnceLock};

use resvg::{tiny_skia, usvg};

use super::draw;
use super::label;
use crate::protocol::Bitmap;

/// A pixel has to be at least this opaque to be ink. The anti-aliased edge of a shape fades out,
/// and a dot of the head is either black or paper.
const INK_ALPHA: u8 = 128;
/// …and at least this dark, as a brightness from 0 to 255. The paper has one ink, so a colour is
/// inked by how dark it is rather than by which colour it is: a red alarm still prints black.
const INK_DARK: u32 = 160;

/// A present tag: the design page of a label, see [`label_svg`].
pub const GIFT: &str = include_str!("../../assets/labels/gift.svg");
/// A hazard tag, same page.
pub const DANGER: &str = include_str!("../../assets/labels/danger.svg");
/// An address tag: the whole label is the address, three lines, dashed frame. See [`label_svg`].
pub const ADDRESS: &str = include_str!("../../assets/labels/address.svg");
/// A shelf tag: what it is, and the day it goes off. See [`label_svg`].
pub const SHELF: &str = include_str!("../../assets/labels/shelf.svg");
/// A name badge: the name fills it, the note under it, a star says it is a badge. See [`label_svg`].
pub const NAME: &str = include_str!("../../assets/labels/name.svg");
/// A freezer tag: the contents, the day they went in, and a snowflake. See [`label_svg`].
pub const FREEZER: &str = include_str!("../../assets/labels/freezer.svg");
/// A plant tag: the name, how to care for it, a leaf. See [`label_svg`].
pub const PLANT: &str = include_str!("../../assets/labels/plant.svg");
/// A parcel tag: a double frame says "parcel", the word is the whole point, the name under it. See [`label_svg`].
pub const PARCEL: &str = include_str!("../../assets/labels/parcel.svg");
/// A ticket stub: the event fills it, the serial is the small line under it. See [`label_svg`].
pub const TICKET: &str = include_str!("../../assets/labels/ticket.svg");
/// A jar tag: the contents, the day they were jarred, the black base band. See [`label_svg`].
pub const JAR: &str = include_str!("../../assets/labels/jar.svg");
/// A stamp: the perforated edge all round, the value filling it, the post's name fixed under it. See [`label_svg`].
pub const STAMP: &str = include_str!("../../assets/labels/stamp.svg");
/// A price tag with a punched hole: the price is what the tag is read for, the note under it. See [`label_svg`].
pub const PRICE: &str = include_str!("../../assets/labels/price.svg");
/// A bookplate: a hairline bracket in each corner and the owner's name, which is the plate. See [`label_svg`].
pub const EXLIBRIS: &str = include_str!("../../assets/labels/exlibris.svg");
/// A financial tag: the amount is what the tag is read for, the note is knocked out of a black band. See [`label_svg`].
pub const FINANCIAL: &str = include_str!("../../assets/labels/financial.svg");
/// A soy sauce bottle tag: the bracket of a bottle label in each corner, the contents filling it. See [`label_svg`].
pub const SOY: &str = include_str!("../../assets/labels/soy.svg");
/// A pantry note: a dashed frame, the name filling it, the date under. See [`label_svg`].
pub const SALT: &str = include_str!("../../assets/labels/salt.svg");
/// A cut-out plaque for the freezer: an oval, the contents, then the date. See [`label_svg`].
pub const FROZEN: &str = include_str!("../../assets/labels/frozen.svg");
/// An opened-on tag: the day enormous on the left, the contents and month small above and below,
/// and a clear 48-dot square on the right for the renderer's pictogram. See [`label_svg_with_icon`].
pub const OPENED: &str = include_str!("../../assets/labels/opened.svg");
/// A spice jar plaque: an octagonal frame with bevelled corners, the spice big, the origin under. See [`label_svg`].
pub const SPICE: &str = include_str!("../../assets/labels/spice.svg");
/// A cable flag: a lightning bolt on the left, the device big, the voltage or port under it. See [`label_svg`].
pub const CABLE: &str = include_str!("../../assets/labels/cable.svg");
/// A luggage tag: a strap slot on the left, the city code enormous, the owner under it. See [`label_svg`].
pub const LUGGAGE: &str = include_str!("../../assets/labels/luggage.svg");
/// An appointment card: a clock face on the right, the day and time big, who it is with under. See [`label_svg`].
pub const MEETING: &str = include_str!("../../assets/labels/meeting.svg");
/// A shop receipt for the pocket roll, see [`render_svg`].
pub const RECEIPT: &str = include_str!("../../assets/tickets/receipt.svg");

/// The vendored Bootstrap Icons, embedded at compile time: the app ships as one exe and
/// `assets/` is not guaranteed to sit beside it. `(name, source)` pairs, one per `.svg` in
/// `assets/icons/`, sorted by name.
pub const ICONS: &[(&str, &str)] = &[
    ("airplane-fill", include_str!("../../assets/icons/airplane-fill.svg")),
    ("arrow-right-circle", include_str!("../../assets/icons/arrow-right-circle.svg")),
    ("balloon-fill", include_str!("../../assets/icons/balloon-fill.svg")),
    ("book-half", include_str!("../../assets/icons/book-half.svg")),
    ("bug-fill", include_str!("../../assets/icons/bug-fill.svg")),
    ("cake2", include_str!("../../assets/icons/cake2.svg")),
    ("camera-fill", include_str!("../../assets/icons/camera-fill.svg")),
    ("check-circle", include_str!("../../assets/icons/check-circle.svg")),
    ("clock", include_str!("../../assets/icons/clock.svg")),
    ("controller", include_str!("../../assets/icons/controller.svg")),
    ("cookie", include_str!("../../assets/icons/cookie.svg")),
    ("cup-hot-fill", include_str!("../../assets/icons/cup-hot-fill.svg")),
    ("cup-straw", include_str!("../../assets/icons/cup-straw.svg")),
    ("dice-5", include_str!("../../assets/icons/dice-5.svg")),
    ("egg-fried", include_str!("../../assets/icons/egg-fried.svg")),
    ("emoji-dizzy", include_str!("../../assets/icons/emoji-dizzy.svg")),
    ("emoji-heart-eyes", include_str!("../../assets/icons/emoji-heart-eyes.svg")),
    ("emoji-laughing", include_str!("../../assets/icons/emoji-laughing.svg")),
    ("emoji-smile", include_str!("../../assets/icons/emoji-smile.svg")),
    ("emoji-sunglasses", include_str!("../../assets/icons/emoji-sunglasses.svg")),
    ("envelope-fill", include_str!("../../assets/icons/envelope-fill.svg")),
    ("exclamation-triangle-fill", include_str!("../../assets/icons/exclamation-triangle-fill.svg")),
    ("fire", include_str!("../../assets/icons/fire.svg")),
    ("flower1", include_str!("../../assets/icons/flower1.svg")),
    ("gift-fill", include_str!("../../assets/icons/gift-fill.svg")),
    ("hand-thumbs-up-fill", include_str!("../../assets/icons/hand-thumbs-up-fill.svg")),
    ("headphones", include_str!("../../assets/icons/headphones.svg")),
    ("heart-fill", include_str!("../../assets/icons/heart-fill.svg")),
    ("house-fill", include_str!("../../assets/icons/house-fill.svg")),
    ("lightning-charge-fill", include_str!("../../assets/icons/lightning-charge-fill.svg")),
    ("moon-fill", include_str!("../../assets/icons/moon-fill.svg")),
    ("music-note-beamed", include_str!("../../assets/icons/music-note-beamed.svg")),
    ("piggy-bank-fill", include_str!("../../assets/icons/piggy-bank-fill.svg")),
    ("robot", include_str!("../../assets/icons/robot.svg")),
    ("rocket-takeoff-fill", include_str!("../../assets/icons/rocket-takeoff-fill.svg")),
    ("scissors", include_str!("../../assets/icons/scissors.svg")),
    ("snow", include_str!("../../assets/icons/snow.svg")),
    ("star-fill", include_str!("../../assets/icons/star-fill.svg")),
    ("sun-fill", include_str!("../../assets/icons/sun-fill.svg")),
    ("tag-fill", include_str!("../../assets/icons/tag-fill.svg")),
    ("trash-fill", include_str!("../../assets/icons/trash-fill.svg")),
    ("x-circle", include_str!("../../assets/icons/x-circle.svg")),
];

/// The source of a named icon, or `None` when it is not one of the vendored set.
pub fn icon_source(name: &str) -> Option<&'static str> {
    ICONS.iter().find(|(n, _)| *n == name).map(|(_, source)| *source)
}

/// Render a vendored icon into a `dots × dots` bitmap. Bootstrap Icons declare a 16 × 16 page;
/// growing that page to `dots` lets their viewBox scale the shape, the way the icon sheet does.
/// A name outside [`ICONS`], or a size outside 8..=128, is an error rather than a panic.
pub fn icon_bitmap(name: &str, dots: u32) -> Result<Bitmap, String> {
    if !(8..=128).contains(&dots) {
        return Err(format!("an icon size must be between 8 and 128 dots, got {dots}"));
    }
    let source = icon_source(name).ok_or_else(|| format!("unknown icon: {name}"))?;
    let scaled = source.replacen("width=\"16\" height=\"16\"", &format!("width=\"{dots}\" height=\"{dots}\""), 1);
    render_svg(&scaled, dots, dots)
}

/// Rasterise `source` into a `width × height` bitmap: an opaque, dark pixel becomes a black dot and
/// everything else stays paper. The tree is drawn as it is, at one user unit to one dot.
///
/// A template may put `data-fit="x0,y0,x1,y1"` on its big `<text>`: the area, in page units, the
/// line has to stay inside. When that line would touch the box, its `font-size` steps down through
/// [`FIT_SCALES`] and the page is drawn again, so a long word shrinks instead of being cut by its
/// clip path. A drawing without the note — the receipt, or an older template — is drawn as before.
pub fn render_svg(source: &str, width: u32, height: u32) -> Result<Bitmap, String> {
    if width == 0 || height == 0 {
        return Err("an SVG needs a width and a height in dots".into());
    }
    let Some(line) = fit_line(source) else {
        return render_plain(source, width, height);
    };
    let px = fitted_px(&line, width, height);
    let fitted = with_font_size(&line.element, px);
    render_plain(&source.replace(&line.element, &fitted), width, height)
}

/// The faces a fitted line tries, largest first: the declared size and five steps down. Six is
/// enough to take a ten-letter word from a cut edge to clean paper.
const FIT_SCALES: [f32; 6] = [1.0, 0.92, 0.85, 0.78, 0.72, 0.65];
/// A fitted line never goes below this: a smaller word is not worth printing.
const FIT_FLOOR: f32 = 22.0;

/// Draw `source` as it is, one user unit to one dot. [`render_svg`] wraps this with the fitting
/// pass; this is the pass itself, and the one used to measure the line on its own.
fn render_plain(source: &str, width: u32, height: u32) -> Result<Bitmap, String> {
    let mut options = usvg::Options::default();
    options.fontdb = fonts();
    let tree = usvg::Tree::from_str(source, &options).map_err(|e| format!("this SVG cannot be read: {e}"))?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or_else(|| format!("cannot make a {width} × {height} picture"))?;
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut pixmap.as_mut());
    Ok(ink(&pixmap, width as usize, height as usize))
}

/// A `<text>` that says where its own line may live: the whole element, its declared `font-size`,
/// and the safe box `(x0, y0, x1, y1)` in page units.
struct FitLine {
    element: String,
    px: f32,
    box_: [f32; 4],
}

/// Find the big line's note in the source text. `usvg` drops attributes it does not know, so the
/// drawing itself is read. A missing, blank or malformed `data-fit` is no note at all: the template
/// then renders exactly as it did before the fit pass existed.
fn fit_line(source: &str) -> Option<FitLine> {
    let mut from = 0;
    while let Some(rel) = source[from..].find("<text") {
        let start = from + rel;
        let after = start + "<text".len();
        if !matches!(source.as_bytes().get(after), Some(b) if b.is_ascii_whitespace() || *b == b'>') {
            from = after;
            continue;
        }
        let Some(open_rel) = source[after..].find('>') else { break };
        let open = after + open_rel;
        let tag = &source[start..=open];
        let Some(close_rel) = source[open + 1..].find("</text>") else { break };
        let end = open + 1 + close_rel + "</text>".len();
        from = end;

        let Some(box_) = attr(tag, "data-fit").and_then(parse_box) else { continue };
        let Some(px) = attr(tag, "font-size")
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|px| px.is_finite() && *px > 0.0)
        else { continue };
        return Some(FitLine { element: source[start..end].to_string(), px, box_ });
    }
    None
}

/// The value span of `name=".."` or `name='..'` in an opening tag. The name has to start an
/// attribute, so `data-fit` is not found inside another attribute's value.
fn attr_span(tag: &str, name: &str) -> Option<(usize, usize)> {
    for quote in ['"', '\''] {
        let needle = format!("{name}={quote}");
        let mut from = 0;
        while let Some(rel) = tag[from..].find(&needle) {
            let i = from + rel;
            if i == 0 || tag.as_bytes()[i - 1].is_ascii_whitespace() {
                let start = i + needle.len();
                if let Some(end) = tag[start..].find(quote) {
                    return Some((start, start + end));
                }
            }
            from = i + needle.len();
        }
    }
    None
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let (a, b) = attr_span(tag, name)?;
    Some(&tag[a..b])
}

/// Four finite numbers, and a box with room inside it. Anything else is ignored rather than
/// trusted: a stray comma in a drawing must not panic the renderer.
fn parse_box(s: &str) -> Option<[f32; 4]> {
    let parts: Vec<&str> = s.split(',').collect();
    if parts.len() != 4 { return None; }
    let mut b = [0.0; 4];
    for (v, part) in b.iter_mut().zip(parts) {
        *v = part.trim().parse::<f32>().ok()?;
        if !v.is_finite() { return None; }
    }
    (b[2] > b[0] && b[3] > b[1]).then_some(b)
}

/// The face the line settles on: the first step at which its ink clears the box, or the last
/// (smallest) one when even that is too wide. Shrinking stops there instead of looping.
fn fitted_px(line: &FitLine, width: u32, height: u32) -> f32 {
    for scale in FIT_SCALES {
        let px = (line.px * scale).max(FIT_FLOOR);
        if line_fits(&with_font_size(&line.element, px), &line.box_, width, height) {
            return px;
        }
    }
    (line.px * FIT_SCALES[FIT_SCALES.len() - 1]).max(FIT_FLOOR)
}

/// The same `<text>` with a different `font-size`; its note stays with it, so the fitted page can
/// be drawn by swapping this one element back into the source.
fn with_font_size(element: &str, px: f32) -> String {
    let open = element.find('>').expect("a fitted line has an opening tag");
    let (head, tail) = element.split_at(open + 1);
    if let Some((a, b)) = attr_span(head, "font-size") {
        let mut out = String::with_capacity(element.len() + 8);
        out.push_str(&head[..a]);
        out.push_str(&format!("{px}"));
        out.push_str(&head[b..]);
        out.push_str(tail);
        out
    } else {
        element.to_string()
    }
}

/// True when the line's own ink stays clear of the box's edges. The line is measured on its own,
/// on blank paper: a frame, an oval or a clip path drawn by the template is not the word, and must
/// not be mistaken for it reaching the edge.
fn line_fits(element: &str, box_: &[f32; 4], width: u32, height: u32) -> bool {
    let solo = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\"><rect width=\"{width}\" height=\"{height}\" fill=\"#ffffff\"/>{element}</svg>");
    let Ok(bitmap) = render_plain(&solo, width, height) else { return false };
    let mut bounds: Option<(usize, usize, usize, usize)> = None;
    for y in 0..bitmap.height {
        for x in 0..bitmap.width {
            if bitmap.get(x, y) {
                let b = bounds.get_or_insert((x, y, x, y));
                b.0 = b.0.min(x);
                b.1 = b.1.min(y);
                b.2 = b.2.max(x);
                b.3 = b.3.max(y);
            }
        }
    }
    // A blank line touches nothing, so it fits at the declared size.
    let Some((x0, y0, x1, y1)) = bounds else { return true };
    (x0 as f32) > box_[0] && (y0 as f32) > box_[1] && (x1 as f32) < box_[2] && (y1 as f32) < box_[3]
}

/// Rasterise an SVG label (a design page [`label::LABEL_PAGE_W`] × [`label::LABEL_PAGE_H`]) into
/// the 112 × 240 print bitmap: opaque pixels become black dots, then the rounded corners of the
/// paper are masked off and the page is turned clockwise, the way the head lays a tag down.
pub fn label_svg(source: &str) -> Result<Bitmap, String> {
    label_svg_with_icon(source, None, (0, 0, 0))
}

/// The SVG design page of a label, with a named pictogram OR'd into `box_` = (x, y, dots) before
/// the die-cut is masked. An empty or unknown name leaves the page exactly as the SVG engine drew
/// it: a theme whose pictogram is missing still prints a whole label, just without the picture.
pub fn label_page_with_icon(source: &str, icon: Option<&str>, box_: (u32, u32, u32)) -> Result<Bitmap, String> {
    let mut page = render_svg(source, label::LABEL_PAGE_W as u32, label::LABEL_PAGE_H as u32)?;
    if let Some(name) = icon.map(str::trim).filter(|n| !n.is_empty()) {
        if let Ok(bmp) = icon_bitmap(name, box_.2) {
            draw::or_at(&mut page, &bmp, box_.0 as i32, box_.1 as i32);
        }
    }
    Ok(page)
}

/// [`label_svg`], with a pictogram drawn into the square the design reserved. Drawing it before
/// the quarter turn keeps the picture in that square; masking after it cuts any stray dot that
/// landed in a rounded corner. See [`label_page_with_icon`].
pub fn label_svg_with_icon(source: &str, icon: Option<&str>, box_: (u32, u32, u32)) -> Result<Bitmap, String> {
    let mut page = label_page_with_icon(source, icon, box_)?;
    label::mask_corners(&mut page);
    Ok(label::rotate_cw(&page))
}

/// `s` with the characters XML reserves replaced: a name like `Tom & Jerry` would otherwise make
/// the whole template unreadable, and the tag would print nothing.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

/// The system fonts, loaded once for the whole process: `usvg` starts with none (its text would
/// vanish without a word) and reading the font folders takes long enough to notice on every
/// redraw of the preview.
fn fonts() -> Arc<usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            Arc::new(db)
        })
        .clone()
}

/// The rendered pixels as the head's 1-bit dots: dark and opaque is ink, the rest is paper.
fn ink(pixmap: &tiny_skia::Pixmap, width: usize, height: usize) -> Bitmap {
    let mut out = Bitmap::blank_at(width, height);
    for (i, px) in pixmap.pixels().iter().enumerate() {
        // `demultiply` undoes the alpha: a black pixel half transparent is a grey one, not black
        // with its colour divided by the alpha.
        let c = px.demultiply();
        let bright = (299 * c.red() as u32 + 587 * c.green() as u32 + 114 * c.blue() as u32) / 1000;
        if c.alpha() > INK_ALPHA && bright < INK_DARK {
            out.set(i % width, i / width);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::WIDTH_DOTS;
    use crate::render::picture::{LABEL_HEIGHT, LABEL_WIDTH};

    /// How many dots of the bitmap are ink.
    fn inked(b: &Bitmap) -> usize {
        (0..b.height).flat_map(|y| (0..b.width).map(move |x| (x, y))).filter(|&(x, y)| b.get(x, y)).count()
    }

    #[test]
    fn an_svg_label_is_112_by_240_and_has_ink() {
        let tag = label_svg(&GIFT.replace("{{name}}", "Alex").replace("{{note}}", "from Me")).expect("the gift template draws");
        assert_eq!((tag.width, tag.height), (LABEL_WIDTH, LABEL_HEIGHT), "a tag leaves the head at 112 × 240");
        assert_eq!(tag.data.len(), 14 * LABEL_HEIGHT, "14 bytes a line, 240 lines");
        let count = inked(&tag);
        assert!(count > 500, "the tag has {count} inked dots: the frame, the name and the heart");
        // The corners are cut away, like every label (`label::mask_corners`): the page was masked
        // before it was turned, so all four corners of the print are blank.
        for (x, y) in [(0, 0), (LABEL_WIDTH - 1, 0), (0, LABEL_HEIGHT - 1), (LABEL_WIDTH - 1, LABEL_HEIGHT - 1)] {
            assert!(!tag.get(x, y), "({x}, {y}) should be cut off the paper");
        }
        // The 4-dot frame runs down the print: after the clockwise turn the design's top and bottom
        // edges become the two vertical stretches of columns, one near each side of the paper (a
        // design row `r` lands on the column `label::LABEL_PAGE_H - 1 - r`, not on `r`). Measured,
        // the pen sits in columns 6..=9 and 102..=105. Ask for a band rather than one exact column:
        // the antialiased dot where the pen crosses the ink threshold can move by one, while the
        // presence of the frame 4 to 12 dots in from either edge is what the design promises.
        let row = LABEL_HEIGHT * 3 / 4; // under the name and the note: only the frame is ink here
        for side in ["left", "right"] {
            let band: Vec<usize> = (4..=12).map(|inset| if side == "left" { inset } else { LABEL_WIDTH - 1 - inset }).collect();
            let dots = band.iter().filter(|&&x| tag.get(x, row)).count();
            assert!(dots >= 3, "the frame is not near the {side} edge: {dots} ink dots in columns {band:?}");
        }
        // The name is ink of its own: a tag with a name is not the blank template.
        let blank = label_svg(&GIFT.replace("{{name}}", "").replace("{{note}}", "")).expect("the empty template draws");
        assert_ne!(tag, blank, "the name and the note did not reach the paper");
    }

    #[test]
    fn every_svg_label_template_has_ink() {
        // The twenty-two templates of the tag engine, each with a sample name and note: they have to draw
        // on the design page at the size the head promises, and they have to draw something — a
        // tag that ships blank would be a sticker nobody asked for.
        let templates = [
            (GIFT, "Alex", "from Me", ""),
            (DANGER, "FRAGILE", "Do not drop. This way up.", ""),
            (SHELF, "MILK", "Best before 2026-12", ""),
            (NAME, "Alex Dupont", "Hello, my name is", ""),
            (FREEZER, "CHILI", "Frozen 2026-11", ""),
            (PLANT, "BASIL", "Water weekly", ""),
            (ADDRESS, "A. Person", "12 Rue du Pain", "75001 Paris"),
            (PARCEL, "FRAGILE", "A. Person", ""),
            (TICKET, "ADMIT ONE", "No. 0042", ""),
            (JAR, "PICKLES", "Jarred 2026-11", ""),
            (STAMP, "42", "Tronic Post", ""),
            (PRICE, "12.50", "Aged cheese", ""),
            (EXLIBRIS, "Alex Dupont", "", ""),
            (FINANCIAL, "Financial data", "*Very important", ""),
            (SOY, "SOY SAUCE", "29/05/2026", ""),
            (SALT, "SALT", "29/05/2026", ""),
            (FROZEN, "Frozen peas", "2026-11", ""),
            (OPENED, "YAOURT", "NOV 2026", ""),
            (SPICE, "CUMIN", "Whole seeds", ""),
            (CABLE, "ROUTER", "12V · 2A", ""),
            (LUGGAGE, "PAR", "Alex Dupont", ""),
            (MEETING, "TUE 14:30", "Dr. Martin", ""),
        ];
        for (source, name, note, extra) in templates {
            let tag = label_svg(&source.replace("{{name}}", name).replace("{{note}}", note).replace("{{extra}}", extra).replace("{{day}}", "20")).expect("the template draws");
            assert_eq!((tag.width, tag.height), (LABEL_WIDTH, LABEL_HEIGHT), "{source} is not a 112 × 240 tag");
            assert!(inked(&tag) > 400, "{source} has no ink: {}", inked(&tag));
        }
    }

    use crate::render::label::{LABEL_PAGE_H, LABEL_PAGE_W};
    use crate::render::theme::{self, Ctx, Fields, Target, Theme};

    /// The 240 × 112 design page of a label theme, with the same placeholders the app fills when
    /// the fields are left at their hints. This is the page as it is read (before the quarter turn
    /// into the 112 × 240 print), so the sheet can be judged for legibility at the size it is read.
    fn label_page(theme: Theme) -> Bitmap {
        let fields = Fields::new();
        let ctx = Ctx::new("", &fields).with_theme(theme);
        if theme == Theme::LabelOpened {
            // The opened-on tag reserves a square for a pictogram. Draw the default cup here, the
            // way the printer does when the field is filled, or the sheet would show an empty box.
            let (day, when) = theme::opened_date_parts(&theme::date_of(&ctx, theme));
            let filled = OPENED
                .replace("{{name}}", &escape(&ctx.field(theme, "name")))
                .replace("{{note}}", &escape(&when))
                .replace("{{day}}", &escape(&day));
            return label_page_with_icon(&filled, Some("cup-hot-fill"), theme::OPENED_ICON)
                .unwrap_or_else(|e| panic!("{}: {e}", theme.id()));
        }
        let (source, name, note, extra): (&str, String, String, String) = match theme {
            Theme::LabelAddress => (ADDRESS, ctx.field(theme, "to"), ctx.field(theme, "line1"), ctx.field(theme, "line2")),
            Theme::LabelGift => (GIFT, ctx.field(theme, "to"), format!("from {}", ctx.field(theme, "from")), String::new()),
            Theme::LabelShelf => (SHELF, ctx.field(theme, "name"), theme::date_of(&ctx, theme), String::new()),
            Theme::LabelName => (NAME, ctx.field(theme, "name"), ctx.field(theme, "note"), String::new()),
            Theme::LabelParcel => (PARCEL, ctx.field_or(theme, "note", "FRAGILE"), ctx.field(theme, "to"), String::new()),
            Theme::LabelFreezer => (FREEZER, ctx.field(theme, "name"), theme::date_of(&ctx, theme), String::new()),
            Theme::LabelPlant => (PLANT, ctx.field(theme, "name"), ctx.field(theme, "care"), String::new()),
            Theme::LabelStamp => (STAMP, ctx.field(theme, "value"), "TRONIC POST".into(), String::new()),
            Theme::LabelTicket => (TICKET, ctx.field_or(theme, "event", "ADMIT ONE"), ctx.field(theme, "serial"), String::new()),
            Theme::LabelJar => (JAR, ctx.field(theme, "name"), theme::date_of(&ctx, theme), String::new()),
            Theme::LabelDanger => (DANGER, "FRAGILE".into(), ctx.field(theme, "note"), String::new()),
            Theme::LabelPrice => (PRICE, ctx.field(theme, "price"), ctx.field(theme, "note"), String::new()),
            Theme::LabelExlibris => (EXLIBRIS, ctx.field(theme, "name"), String::new(), String::new()),
            Theme::LabelFinancial => (FINANCIAL, ctx.field(theme, "title"), ctx.field(theme, "note"), String::new()),
            Theme::LabelSoy => (SOY, ctx.field(theme, "name"), theme::date_of(&ctx, theme), String::new()),
            Theme::LabelSalt => (SALT, ctx.field(theme, "name"), theme::date_of(&ctx, theme), String::new()),
            Theme::LabelFrozen => (FROZEN, ctx.field(theme, "name"), theme::date_of(&ctx, theme), String::new()),
            Theme::LabelSpice => (SPICE, ctx.field(theme, "name"), ctx.field(theme, "note"), String::new()),
            Theme::LabelCable => (CABLE, ctx.field(theme, "device"), ctx.field(theme, "spec"), String::new()),
            Theme::LabelLuggage => (LUGGAGE, ctx.field(theme, "code"), ctx.field(theme, "owner"), String::new()),
            Theme::LabelMeeting => (MEETING, ctx.field(theme, "when"), ctx.field(theme, "with"), String::new()),
            _ => panic!("{} is not a label theme", theme.id()),
        };
        let filled = source
            .replace("{{name}}", &escape(&name))
            .replace("{{note}}", &escape(&note))
            .replace("{{extra}}", &escape(&extra));
        render_svg(&filled, LABEL_PAGE_W as u32, LABEL_PAGE_H as u32).unwrap_or_else(|e| panic!("{}: {e}", theme.id()))
    }

    /// The face the engine settles on for a filled template, with the declared face and the box
    /// the drawing gave its big line.
    fn face_for(source: &str, name: &str, note: &str) -> (f32, f32, [f32; 4]) {
        let filled = source.replace("{{name}}", name).replace("{{note}}", note);
        let line = fit_line(&filled).expect("the template gives its big line a safe box");
        (fitted_px(&line, LABEL_PAGE_W as u32, LABEL_PAGE_H as u32), line.px, line.box_)
    }

    /// The dots the big line puts on the page, isolated by drawing the same page with that one
    /// `<text>` removed: frames, bands and ovals are in both pictures and cancel out.
    fn line_ink(page: &Bitmap, without: &Bitmap) -> Bitmap {
        let mut out = Bitmap::blank_at(page.width, page.height);
        for y in 0..page.height {
            for x in 0..page.width {
                if page.get(x, y) != without.get(x, y) {
                    out.set(x, y);
                }
            }
        }
        out
    }

    /// A word too wide for its box shrinks until its own ink leaves the box's edge columns, and is
    /// never clipped there. The four words that used to read as cut on the sheet.
    #[test]
    fn long_big_lines_shrink_before_touching_the_box() {
        let cases = [
            (JAR, "SOURDOUGH", "Jarred 2026-11"),
            (EXLIBRIS, "Alex Dupont", ""),
            (SOY, "SOY SAUCE", "29/05/2026"),
            (FROZEN, "GREEN PEAS", "2026-11"),
            (SPICE, "CUMIN SEEDS", "Whole seeds"),
            (CABLE, "ROUTER 12V", "12V · 2A"),
            (LUGGAGE, "MARSEILLE", "Alex Dupont"),
            (MEETING, "TUESDAY 14:30", "Dr. Martin"),
        ];
        for (source, name, note) in cases {
            let filled = source.replace("{{name}}", name).replace("{{note}}", note);
            let line = fit_line(&filled).expect("the template gives its big line a safe box");
            let px = fitted_px(&line, LABEL_PAGE_W as u32, LABEL_PAGE_H as u32);
            let page = render_svg(&filled, LABEL_PAGE_W as u32, LABEL_PAGE_H as u32).unwrap();
            let without = render_plain(&filled.replace(&line.element, ""), LABEL_PAGE_W as u32, LABEL_PAGE_H as u32).unwrap();
            let ink = line_ink(&page, &without);
            let (x0, y0, x1, y1) = (line.box_[0] as usize, line.box_[1] as usize, line.box_[2] as usize, line.box_[3] as usize);
            for x in [x0, x1] {
                let touching: Vec<usize> = (y0..y1).filter(|&y| ink.get(x, y)).collect();
                assert!(touching.is_empty(), "{name}: ink on the box's edge column {x} at rows {touching:?} (size {px} of {})", line.px);
            }
            assert!(px < line.px, "{name}: the long line was not shrunk ({px} of {})", line.px);
            eprintln!("FIT {name}: {px} / {} px, box {:?}", line.px, line.box_);
        }
    }

    /// A short word stays at the size the drawing declares: fitting is not a global rescale.
    #[test]
    fn a_short_big_line_keeps_the_declared_size() {
        let (px, declared, _) = face_for(SHELF, "MILK", "Best before 2026-12");
        assert_eq!(px, declared, "MILK was resized although it fits");
        eprintln!("FIT MILK: {px} / {declared} px");
    }

    /// No note, or a broken one, is no note: the page is drawn exactly as the template says, and
    /// nothing panics on a stray comma or a missing number.
    #[test]
    fn a_bad_fit_note_is_ignored_not_fatal() {
        let filled = JAR.replace("{{name}}", "SOURDOUGH").replace("{{note}}", "Jarred 2026-11");
        let declared = render_plain(&filled, LABEL_PAGE_W as u32, LABEL_PAGE_H as u32).unwrap();
        // Read the box off the template instead of hardcoding it: tightening an edge must not
        // quietly turn this test into a no-op whose "bad" notes are still valid.
        let line = fit_line(&filled).expect("the template gives its big line a safe box");
        let [x0, y0, x1, y1] = line.box_;
        let value = format!("{x0},{y0},{x1},{y1}");
        let attribute = format!("data-fit=\"{value}\"");
        for bad in [
            filled.replace(&format!(" {attribute}"), ""),
            filled.replace(&attribute, "data-fit=\"\""),
            filled.replace(&value, "one,two,three,four"),
            filled.replace(&value, &format!("{x0},{y0},{x1}")),
        ] {
            assert_eq!(render_svg(&bad, LABEL_PAGE_W as u32, LABEL_PAGE_H as u32).unwrap(), declared, "a bad note changed the drawing");
        }
    }

    /// `THEME_SHEETS=dir cargo test label_sheets -- --ignored` writes one contact sheet of all
    /// twenty-two label designs, each drawn at twice its dot size so small type can be judged.
    /// Each page is masked the way the head cuts it, so the sheet shows the real rounded sticker
    /// rather than a square page whose bitten corners are hidden.
    #[test]
    #[ignore]
    fn label_sheets() {
        let Ok(dir) = std::env::var("THEME_SHEETS") else { return };
        std::fs::create_dir_all(&dir).unwrap();

        // The label themes in the built-in order: the order the gallery shows them in.
        let labels: Vec<Theme> = Theme::BUILTIN.into_iter().filter(|t| t.target() == Target::Label).collect();
        assert_eq!(labels.len(), 22, "the sheet is for the twenty-two label designs");

        // The same margins and gaps at both scales; only the cell size changes. The pages above
        // are drawn once and reused, so the two sheets differ only in how many screen pixels one
        // head dot covers: 2× to inspect detail, 1× to judge legibility at final size.
        let (gap, margin) = (8u32, 16u32);

        // The sheet has to show the die-cut: `label_svg` masks the rounded corners before the
        // quarter turn, so draw the same masked page here instead of the raw square one.
        let pages: Vec<Bitmap> = labels
            .iter()
            .copied()
            .map(|theme| {
                let mut page = label_page(theme);
                label::mask_corners(&mut page);
                page
            })
            .collect();
        for (theme, page) in labels.iter().zip(&pages) {
            assert_eq!((page.width, page.height), (LABEL_PAGE_W, LABEL_PAGE_H), "{} is not a 240 × 112 page", theme.id());
            assert!(inked(page) > 400, "{} rendered blank", theme.id());
        }

        let write_sheet = |scale: u32, name: &str| {
            let (cell_w, cell_h) = (LABEL_PAGE_W as u32 * scale, LABEL_PAGE_H as u32 * scale);
            let width = margin * 2 + cell_w;
            let height = margin * 2 + labels.len() as u32 * cell_h + (labels.len() as u32 - 1) * gap;
            let sheet = image::GrayImage::from_fn(width, height, |x, y| {
                if x < margin || x >= margin + cell_w {
                    return image::Luma([224]); // light grey mount around the designs
                }
                let rel = y as i64 - margin as i64;
                if rel < 0 {
                    return image::Luma([224]);
                }
                let step = (cell_h + gap) as i64;
                let (idx, in_cell) = ((rel / step) as usize, rel % step);
                if idx >= pages.len() || in_cell >= cell_h as i64 {
                    return image::Luma([224]); // the gap between two designs
                }
                let page = &pages[idx];
                let sx = ((x - margin) / scale) as usize;
                let sy = (in_cell as u32 / scale) as usize;
                image::Luma([if page.get(sx, sy) { 20 } else { 255 }])
            });
            sheet.save(format!("{dir}/{name}")).unwrap();
        };
        write_sheet(2, "labels-sheet.png");
        write_sheet(1, "labels-sheet-1x.png");
    }

    /// A framed or banded label must not put ink where the die-cut will bite. The seven templates
    /// with an edge frame round that edge with `LABEL_CORNER`, so none of their ink reaches the
    /// part of a corner square that `label::mask_corners` cuts away.
    #[test]
    fn framed_labels_keep_their_ink_out_of_the_die_cut() {
        let cases = [
            (GIFT, "Alex", "from Me", ""),
            (PARCEL, "FRAGILE", "A. Person", ""),
            (TICKET, "ADMIT ONE", "No. 0042", ""),
            (SALT, "SALT", "29/05/2026", ""),
            (ADDRESS, "A. Person", "12 Rue du Pain", "75001 Paris"),
            (JAR, "PICKLES", "Jarred 2026-11", ""),
            (SPICE, "CUMIN", "Whole seeds", ""),
        ];
        let r = crate::render::LABEL_CORNER;
        let (w, h) = (LABEL_PAGE_W, LABEL_PAGE_H);
        // One dot of slack for the antialiased edge: the head trims that half-dot itself, so only
        // ink deeper in the corner counts as a frame the die-cut would bite.
        let cut = (r + 1) * (r + 1);
        let corners = [
            (0usize, 0usize, r as f32 - 0.5, r as f32 - 0.5),
            (w - r, 0, (w - r) as f32 - 0.5, r as f32 - 0.5),
            (0, h - r, r as f32 - 0.5, (h - r) as f32 - 0.5),
            (w - r, h - r, (w - r) as f32 - 0.5, (h - r) as f32 - 0.5),
        ];
        for (source, name, note, extra) in cases {
            let filled = source
                .replace("{{name}}", name)
                .replace("{{note}}", note)
                .replace("{{extra}}", extra);
            let page = render_svg(&filled, w as u32, h as u32)
                .unwrap_or_else(|e| panic!("{name}: the template draws: {e}"));
            for (x0, y0, cx, cy) in corners {
                for y in y0..y0 + r {
                    for x in x0..x0 + r {
                        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                        assert!(
                            dx * dx + dy * dy <= cut as f32 || !page.get(x, y),
                            "{name}: ink at ({x}, {y}) lands in the die-cut corner"
                        );
                    }
                }
            }
        }
    }

    /// `THEME_SHEETS=dir cargo test icon_sheets -- --ignored` draws the vendored Bootstrap Icons
    /// at the three sizes a ticket might print one (32, 48 and 64 dots), three columns to a row,
    /// and fails when a shape is too hollow or too solid to read at 1 bit.
    #[test]
    #[ignore]
    fn icon_sheets() {
        let Ok(dir) = std::env::var("THEME_SHEETS") else { return };
        std::fs::create_dir_all(&dir).unwrap();

        // Read the folder at runtime: the sheet covers whatever is vendored, and the assets are
        // not needed by the app itself, so compile-time embedding would only hide a stray file.
        let mut icons: Vec<(String, String)> = std::fs::read_dir("assets/icons")
            .expect("the icons folder is vendored with the app")
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("svg"))
            .map(|p| {
                let name = p.file_stem().unwrap().to_string_lossy().into_owned();
                let source = std::fs::read_to_string(&p).unwrap();
                (name, source)
            })
            .collect();
        icons.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(icons.len(), ICONS.len(), "the sheet is for the vendored icons");

        let sizes = [32u32, 48u32, 64u32];
        let (cell, gap, margin) = (64u32, 12u32, 16u32);
        let width = margin * 2 + sizes.len() as u32 * cell + (sizes.len() as u32 - 1) * gap;
        let height = margin * 2 + icons.len() as u32 * cell + (icons.len() as u32 - 1) * gap;

        // Draw every icon at every size. The sheet and the ink check read the same bitmaps, so a
        // shape that fails the gate is the one missing from the picture.
        let mut rows: Vec<Vec<Bitmap>> = Vec::new();
        for (name, source) in &icons {
            let mut row = Vec::new();
            for &n in &sizes {
                // Bootstrap Icons are drawn on a 16 × 16 page and `render_svg` draws one user unit
                // to one dot: growing the viewport lets the viewBox scale the shape to the box.
                let scaled = source.replacen("width=\"16\" height=\"16\"", &format!("width=\"{n}\" height=\"{n}\""), 1);
                let bmp = render_svg(&scaled, n, n).unwrap_or_else(|e| panic!("{name} at {n} dots: {e}"));
                let dots = inked(&bmp);
                let pct = dots as f64 / (n * n) as f64 * 100.0;
                eprintln!("ICON {name} {n}: {pct:.1}% ({dots}/{} dots)", n * n);
                assert!((8.0..=70.0).contains(&pct), "{name} at {n} dots covers {pct:.1}% of the box, outside 8%..70%");
                row.push(bmp);
            }
            rows.push(row);
        }

        let sheet = image::GrayImage::from_fn(width, height, |x, y| {
            let (col, row) = (x as i64 - margin as i64, y as i64 - margin as i64);
            if col < 0 || row < 0 { return image::Luma([224]); } // the mount
            let step = (cell + gap) as i64;
            let (ci, ri) = (col / step, row / step);
            let (in_col, in_row) = (col % step, row % step);
            if ci < 0 || ci >= sizes.len() as i64 || ri < 0 || ri >= rows.len() as i64
                || in_col >= cell as i64 || in_row >= cell as i64 {
                return image::Luma([224]); // the gap between cells
            }
            let n = sizes[ci as usize];
            let off = ((cell - n) / 2) as i64; // centre a smaller icon in its 64-dot cell
            let (sx, sy) = (in_col - off, in_row - off);
            if sx < 0 || sy < 0 || sx >= n as i64 || sy >= n as i64 {
                return image::Luma([240]); // paper around the icon
            }
            image::Luma([if rows[ri as usize][ci as usize].get(sx as usize, sy as usize) { 20 } else { 255 }])
        });
        sheet.save(format!("{dir}/icons-sheet.png")).unwrap();
    }

    #[test]
    fn an_svg_ticket_is_384_wide() {
        // A pocket ticket is drawn at the head's own width and is not turned or masked.
        let t = render_svg(&RECEIPT.replace("{{store}}", "FRESH MART").replace("{{lines}}", "").replace("{{total}}", "3.60"), WIDTH_DOTS as u32, 600)
            .expect("the receipt template draws");
        assert_eq!((t.width, t.height), (WIDTH_DOTS, 600), "384 dots across, 600 down");
        assert!(t.get(0, 4) && t.get(WIDTH_DOTS - 1, 4), "the black band runs the whole width");
        // The shop's name is knocked out of the band in white: paper inside the bar.
        let paper_in_band = (20..70).flat_map(|y| (24..360).map(move |x| (x, y))).filter(|&(x, y)| !t.get(x, y)).count();
        assert!(paper_in_band > 200, "{paper_in_band} paper dots in the band: the name did not print");
        assert!(inked(&t) > 2000, "the band, the rules and the barcode are on the paper");
    }

    #[test]
    fn a_bad_svg_is_an_error_not_a_panic() {
        assert!(render_svg("<svg><rect", 240, 112).is_err(), "a truncated document is refused");
        assert!(label_svg("not an SVG at all").is_err(), "so is something that is not one");
        assert!(render_svg("", WIDTH_DOTS as u32, 600).is_err(), "and an empty string");
        assert!(render_svg(&GIFT, 0, 0).is_err(), "a design needs a size");
    }

    /// A named icon is drawn at the size asked for, with real ink on the paper.
    #[test]
    fn an_icon_renders_into_a_square_bitmap_with_ink() {
        let bmp = icon_bitmap("heart-fill", 32).expect("the heart draws");
        assert_eq!((bmp.width, bmp.height), (32, 32), "an icon is square in dots");
        assert!(inked(&bmp) > 0, "the heart left no ink at 32 dots");
    }

    /// An unknown name, or a size off either end of the range, is a clear error and never a panic.
    #[test]
    fn an_unknown_icon_or_size_is_an_error_not_a_panic() {
        assert!(icon_bitmap("not-an-icon", 32).is_err(), "a name outside ICONS is refused");
        assert!(icon_bitmap("heart-fill", 4).is_err(), "4 dots is below the range");
        assert!(icon_bitmap("heart-fill", 129).is_err(), "129 dots is above the range");
    }

    /// Both ends of the allowed range are drawn, not refused, and neither panics.
    #[test]
    fn icon_sizes_at_the_range_edges_draw() {
        for n in [8u32, 128] {
            let bmp = icon_bitmap("star-fill", n).unwrap_or_else(|e| panic!("{n} dots: {e}"));
            assert_eq!((bmp.width, bmp.height), (n as usize, n as usize), "the star must be {n} × {n}");
            assert!(inked(&bmp) > 0, "the star left no ink at {n} dots");
        }
    }
}
