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
/// A shop receipt for the pocket roll, see [`render_svg`].
pub const RECEIPT: &str = include_str!("../../assets/tickets/receipt.svg");

/// Rasterise `source` into a `width × height` bitmap: an opaque, dark pixel becomes a black dot and
/// everything else stays paper. The tree is drawn as it is, at one user unit to one dot.
pub fn render_svg(source: &str, width: u32, height: u32) -> Result<Bitmap, String> {
    if width == 0 || height == 0 {
        return Err("an SVG needs a width and a height in dots".into());
    }
    let mut options = usvg::Options::default();
    options.fontdb = fonts();
    let tree = usvg::Tree::from_str(source, &options).map_err(|e| format!("this SVG cannot be read: {e}"))?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or_else(|| format!("cannot make a {width} × {height} picture"))?;
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut pixmap.as_mut());
    Ok(ink(&pixmap, width as usize, height as usize))
}

/// Rasterise an SVG label (a design page [`label::LABEL_PAGE_W`] × [`label::LABEL_PAGE_H`]) into
/// the 112 × 240 print bitmap: opaque pixels become black dots, then the rounded corners of the
/// paper are masked off and the page is turned clockwise, the way the head lays a tag down.
pub fn label_svg(source: &str) -> Result<Bitmap, String> {
    let mut page = render_svg(source, label::LABEL_PAGE_W as u32, label::LABEL_PAGE_H as u32)?;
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
        // The six templates of the tag engine, each with a sample name and note: they have to draw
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
        ];
        for (source, name, note, extra) in templates {
            let tag = label_svg(&source.replace("{{name}}", name).replace("{{note}}", note).replace("{{extra}}", extra)).expect("the template draws");
            assert_eq!((tag.width, tag.height), (LABEL_WIDTH, LABEL_HEIGHT), "{source} is not a 112 × 240 tag");
            assert!(inked(&tag) > 400, "{source} has no ink: {}", inked(&tag));
        }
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
}
