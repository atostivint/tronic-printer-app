//! Printable frames, applied after a theme has drawn its ticket.
//!
//! The reserved field `_frame` picks one of five 1-bit ornaments. A frame is never part of a
//! theme's own drawing: it is composited on the finished bitmap, and any dot that falls inside a
//! writable [`Region`] is dropped. That keeps the text boxes honest, keeps the seed (and the
//! golden tickets) untouched, and lets every theme share the same post-render rule.

use super::draw;
use super::theme::Region;
use crate::protocol::Bitmap;

/// The five frames on offer. `id` is the value the reserved `_frame` field takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameId {
    Double,
    Corners,
    Perforated,
    Stamp,
    Lace,
}

impl FrameId {
    pub const ALL: [FrameId; 5] = [
        FrameId::Double,
        FrameId::Corners,
        FrameId::Perforated,
        FrameId::Stamp,
        FrameId::Lace,
    ];

    /// The value sent in `_frame`.
    pub fn id(self) -> &'static str {
        match self {
            FrameId::Double => "double",
            FrameId::Corners => "corners",
            FrameId::Perforated => "perforated",
            FrameId::Stamp => "stamp",
            FrameId::Lace => "lace",
        }
    }

    /// Short English name, for the picker another lot will put in the UI.
    pub fn label(self) -> &'static str {
        match self {
            FrameId::Double => "Double rule",
            FrameId::Corners => "Corners",
            FrameId::Perforated => "Perforated",
            FrameId::Stamp => "Stamp band",
            FrameId::Lace => "Lace",
        }
    }

    /// Case-, space- and hyphen-insensitive, like the other reserved fields. A value we do not
    /// know is no frame at all: the ticket keeps the drawing its theme gave it.
    pub fn parse(value: &str) -> Option<FrameId> {
        let key: String = value.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
        FrameId::ALL.into_iter().find(|f| {
            f.id() == key
                || matches!((f, key.as_str()),
                    (FrameId::Double, "doublefilet" | "doublerule")
                    | (FrameId::Corners, "coins")
                    | (FrameId::Perforated, "perforation")
                    | (FrameId::Stamp, "stampband" | "bandetampon" | "tampon")
                    | (FrameId::Lace, "dentelle"))
        })
    }
}

/// Draw `id` on `bitmap`, skipping every dot that lies in a writable `regions` box.
///
/// The ornament is drawn on a separate layer, then copied dot by dot: a frame can only add ink,
/// never erase the ticket underneath, and the region test is made before the copy.
pub fn apply(bitmap: &mut Bitmap, id: FrameId, regions: &[Region]) {
    let (w, h) = (bitmap.width, bitmap.height);
    if w < 24 || h < 24 {
        return;
    }
    let mut layer = Bitmap::blank_at(w, h);
    draw_frame(&mut layer, id);
    for y in 0..h {
        for x in 0..w {
            if layer.get(x, y) && !writable(regions, x, y) {
                bitmap.set(x, y);
            }
        }
    }
}

fn writable(regions: &[Region], x: usize, y: usize) -> bool {
    // Region bounds are half-open: x1 and y1 are the first dot past the part.
    regions.iter().any(|r| x >= r.x0 && x < r.x1 && y >= r.y0 && y < r.y1)
}

/// One ornament per frame, every stroke at least three dots wide (DESIGN.md:74).
fn draw_frame(layer: &mut Bitmap, id: FrameId) {
    let (w, h) = (layer.width, layer.height);
    match id {
        FrameId::Double => {
            // Two nested rules with a strip of bare paper between them.
            draw::rect(layer, 2, 2, w - 3, h - 3, 3);
            draw::rect(layer, 9, 9, w - 10, h - 10, 3);
        }
        FrameId::Corners => {
            // Four brackets, not a full frame: the paper stays open between them.
            let len = 15usize;
            for (x, y, sx, sy) in [(2, 2, 1i32, 1i32), (w - 3, 2, -1, 1), (2, h - 3, 1, -1), (w - 3, h - 3, -1, -1)] {
                let (xa, xb) = if sx > 0 { (x, x + len) } else { (x.saturating_sub(len), x) };
                let (ya, yb) = if sy > 0 { (y, y + len) } else { (y.saturating_sub(len), y) };
                // The bar and the foot must sit on the two edges this corner belongs to:
                // otherwise every bracket reads as a top-left `┌`.
                let hy = if sy > 0 { ya } else { yb - 2 };
                let vx = if sx > 0 { xa } else { xb - 2 };
                draw::fill_rect(layer, xa, hy, xb.min(w - 1), hy + 2);
                draw::fill_rect(layer, vx, ya, vx + 2, yb.min(h - 1));
            }
        }
        FrameId::Perforated => {
            // A dotted tear line all the way round: three-dot bites, five dots apart.
            let pitch = 8usize;
            let mut x = 3;
            while x + 2 < w.saturating_sub(3) {
                draw::fill_rect(layer, x, 2, x + 2, 4);
                draw::fill_rect(layer, x, h - 5, x + 2, h - 3);
                x += pitch;
            }
            let mut y = 11;
            while y + 2 < h.saturating_sub(11) {
                draw::fill_rect(layer, 2, y, 4, y + 2);
                draw::fill_rect(layer, w - 5, y, w - 3, y + 2);
                y += pitch;
            }
        }
        FrameId::Stamp => {
            // A cancellation strip near the bottom: one solid rule, with three-dot-tall blocks
            // standing on it at a steady pitch.
            draw::hline(layer, h - 9, 3, w - 4, 3, (0, 0));
            let mut x = 7;
            while x + 6 < w.saturating_sub(7) {
                draw::fill_rect(layer, x, h - 15, x + 6, h - 11);
                x += 17;
            }
        }
        FrameId::Lace => {
            // A scalloped chain down both sides; neighbouring rings touch, so it reads as an
            // edging rather than as separate dots.
            let mut cy = 7usize;
            while cy + 5 < h.saturating_sub(6) {
                draw::disc(layer, 6, cy as i32, 5, Some(3));
                draw::disc(layer, w as i32 - 7, cy as i32, 5, Some(3));
                cy += 10;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::WIDTH_DOTS;

    /// A few three-dot rules: stand-in for the ink a ticket has, without depending on fonts.
    fn page() -> Bitmap {
        let mut b = Bitmap::blank_at(WIDTH_DOTS, 240);
        for y in [50, 100, 150] {
            draw::hline(&mut b, y, 40, 344, 3, (0, 0));
        }
        b
    }

    #[test]
    fn every_frame_is_deterministic_and_inks_a_ticket_of_its_own() {
        let base = page();
        let mut seen: Vec<Bitmap> = Vec::new();
        for id in FrameId::ALL {
            let mut once = base.clone();
            apply(&mut once, id, &[]);
            let mut twice = base.clone();
            apply(&mut twice, id, &[]);
            assert_eq!(once, twice, "{}: a frame must not move between two renders", id.id());
            assert_ne!(once, base, "{}: a frame must add ink", id.id());
            assert!(!seen.contains(&once), "{}: two frames look the same", id.id());
            seen.push(once);
        }
    }

    #[test]
    fn no_frame_ever_inks_a_writable_region() {
        let regions = [Region { key: "body".into(), x0: 24, x1: 360, y0: 25, y1: 205 }];
        for id in FrameId::ALL {
            let base = page();
            let mut framed = base.clone();
            apply(&mut framed, id, &regions);
            for y in regions[0].y0..regions[0].y1 {
                for x in regions[0].x0..regions[0].x1 {
                    assert_eq!(base.get(x, y), framed.get(x, y), "{} inked the body at {x},{y}", id.id());
                }
            }
            assert_ne!(framed, base, "{}: a frame must still draw outside the region", id.id());
        }
    }

    #[test]
    fn corners_have_four_distinct_orientations() {
        // Raw dots only: no font and no screenshot needed to prove the four brackets.
        let (w, h) = (112usize, 240usize);
        let mut b = Bitmap::blank_at(w, h);
        apply(&mut b, FrameId::Corners, &[]);

        // ┌ ┐ └ ┘: each bracket's arm and foot must lie on the two edges of its corner.
        // (name, tip, arm inward, foot inward, hollow inside)
        let cases = [
            ("top-left", (2, 2), (12, 2), (2, 12), (12, 12)),
            ("top-right", (w - 3, 2), (w - 13, 2), (w - 3, 12), (w - 13, 12)),
            ("bottom-left", (2, h - 3), (12, h - 3), (2, h - 13), (12, h - 13)),
            ("bottom-right", (w - 3, h - 3), (w - 13, h - 3), (w - 3, h - 13), (w - 13, h - 13)),
        ];
        for (name, tip, arm, foot, inside) in cases {
            assert!(b.get(tip.0, tip.1), "{name}: no ink at the outer tip");
            assert!(b.get(arm.0, arm.1), "{name}: no horizontal arm");
            assert!(b.get(foot.0, foot.1), "{name}: vertical foot on the wrong edge");
            assert!(!b.get(inside.0, inside.1), "{name}: a bracket must stay hollow");
        }

        // A real four-corner frame survives both flips; four identical `┌` do not.
        for flip_x in [false, true] {
            let mut mirror = Bitmap::blank_at(w, h);
            for y in 0..h {
                for x in 0..w {
                    if b.get(x, y) {
                        let (mx, my) = if flip_x { (w - 1 - x, y) } else { (x, h - 1 - y) };
                        mirror.set(mx, my);
                    }
                }
            }
            assert_eq!(b, mirror, "Corners must be symmetric under a {} flip", if flip_x { "horizontal" } else { "vertical" });
        }
    }

    #[test]
    fn a_frame_id_is_read_like_the_other_reserved_fields() {
        assert_eq!(FrameId::parse("Double rule"), Some(FrameId::Double));
        assert_eq!(FrameId::parse("stamp-band"), Some(FrameId::Stamp));
        assert_eq!(FrameId::parse("DENTELLE"), Some(FrameId::Lace));
        assert_eq!(FrameId::parse(""), None);
        assert_eq!(FrameId::parse("something else"), None);
        for id in FrameId::ALL {
            assert_eq!(FrameId::parse(id.id()), Some(id));
        }
    }
}
