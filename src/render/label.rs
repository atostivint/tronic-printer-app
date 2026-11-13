//! A label page: designed the way the tag is read, 240 dots across by 112 down (30 × 14 mm),
//! then turned a quarter turn clockwise to print as the 112 × 240 dots the head can lay down.
//! Parts are stacked on the design page, cut or padded to its height, and clipped to the rounded
//! corners the paper is cut with, so a label theme only has to say what it puts where.

// Only the label themes build a label page today: the pieces below that they do not use yet
// (dashes, icons) are exercised by the tests until a theme asks for them.
#![allow(dead_code)]

use super::draw;
use super::picture::LABEL_CORNER;
use super::text::{self, Align, FontChoice, TextOpts};
use crate::protocol::Bitmap;

/// The design page of a label, in dots: 30 mm wide, 14 mm tall, because a label is read lying
/// down. The head is only 112 dots wide, so this page is turned before it is printed.
pub const LABEL_PAGE_W: usize = 240;
pub const LABEL_PAGE_H: usize = 112;

/// The blank dots every decoration keeps from the edge of the tag. The rounded mask and the head's
/// own margin eat the outermost dots, so a frame drawn at the edge is cut in half and lost.
pub const SAFETY_MARGIN: usize = 6;
/// Blank dots kept each side of a label's text on the design page. A frame sits [`SAFETY_MARGIN`]
/// dots in and is [`FRAME_THICK`] thick, so the text has to start that far in or the frame is drawn
/// over it.
const MARGIN: f32 = 8.0;
/// The rule's own margin: as far in as the text, so it never touches the frame.
const RULE_MARGIN: usize = 8;
/// A rule is 2 dots thick: one dot is faint once the thermal head bleeds.
const RULE_THICK: usize = 2;
/// The sizes a big line tries, largest first. A word that does not fit is set smaller, never cut
/// in two (`KITCHEN` as `KITC` / `HEN` is unreadable from a shelf).
const BIG_SIZES: [f32; 5] = [40.0, 34.0, 28.0, 22.0, 18.0];
/// The sizes a hero word tries, largest first. A tag is read for one word, so that word takes as
/// much of the 112 design rows as the paper allows: 56 px sets about 76 rows, the rest is for the
/// small line under it.
const HERO_SIZES: [f32; 8] = [56.0, 50.0, 44.0, 40.0, 34.0, 28.0, 22.0, 18.0];
/// The largest hero a tag that also carries a [`ICON_BIG`] and a [`Label::sub`] can take: those two
/// parts cost 28 + 19 of the 112 rows, which leaves 65, and 44 px sets about 60 of them, so the
/// three parts still have air around them instead of touching the cut edge.
pub const HERO_SHARED_MAX: f32 = 44.0;
/// A sub-line's face, in dots: the date or the sender under the hero, a third of its height.
const SUB_PX: f32 = 14.0;
/// The square an icon is drawn in, in dots.
pub const ICON_BOX: usize = 24;
/// The square a big icon is drawn in: an icon that is the second thing read on the tag.
pub const ICON_BIG: usize = 28;
/// A frame's pen: two dots, like a rule, because one dot is faint once the head bleeds.
const FRAME_THICK: usize = 2;
/// Half a dot, in the dots a pen is measured in: a dot of the head covers its own square but a
/// curve does not land on a dot's centre, so a pen is read as inked wherever it falls this close.
const HALF_DOT: f32 = 0.5;
/// A frame sits at the safety margin, so neither the rounded mask nor the head can cut it.
const FRAME_INSET: usize = SAFETY_MARGIN;
/// A dashed frame's dash: four dots of ink. The paper between two dashes is one dot longer: at
/// four and four the frame inked as much as a solid one (the four corners are inked twice there),
/// and the head bleeds a dot into each gap, so a gap has to outlast its dash to read as one.
const FRAME_DASH: usize = 4;
/// Corner marks sit at the safety margin, so the mask does not eat them.
const MARK_INSET: usize = SAFETY_MARGIN;
/// The arm of a corner mark.
const MARK_LEN: usize = 10;
/// The dots of a tear line: three inked, three blank. The head bleeds a dot into a gap, so an even
/// split is what actually reads as a dotted line rather than as a solid one.
const TEAR_DASH: (usize, usize) = (3, 3);
/// A perforation is a mark this many dots wide and deep: one dot is faint once the head bleeds,
/// and the mark has to stay narrower than its step to leave paper between two of them.
const PERF_MARK: usize = 2;
/// A hazard border's stripes: three dots of ink, three of paper, measured along a diagonal. Half
/// ink is what makes the border read as tape rather than as a frame; the gap has to be as wide as
/// the stripe because the head bleeds a dot into it.
const HAZARD_STRIPE: (usize, usize) = (3, 3);
/// A corner ornament's second bracket sits this many dots inside the first, and is as much
/// shorter, so the two pens converge on the corner instead of running side by side.
const ORN_GAP: usize = 4;
/// An ornament's pen: one dot. Two pens of two dots with four dots between them would read as one
/// thick line once the head bleeds; a hairline pair is what a bookplate's corners are printed with.
const ORN_PEN: usize = 1;
/// An arrow's shaft is two dots thick, like a rule, and its head reaches this many dots back from
/// the tip. The tag is turned for the head, so the head runs across the paper: shorter than its
/// own height it would read as a blob, not as a point.
const ARROW_THICK: usize = 2;
const ARROW_HEAD: usize = 12;
/// Half the height of an arrow's head, in dots: the head spans 13 design rows, which is a third of
/// the tag and leaves the two lines of a tag clear of it.
const ARROW_HALF: usize = 6;

/// A small drawing that says what the tag is for, without words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Star,
    Heart,
    Leaf,
    Snowflake,
    Flame,
    Drop,
    Bottle,
    Box,
    Thermometer,
    Tag,
}

impl Icon {
    /// Every icon, for the tests that check each one inks.
    pub const ALL: [Icon; 10] = [Icon::Star, Icon::Heart, Icon::Leaf, Icon::Snowflake, Icon::Flame, Icon::Drop, Icon::Bottle, Icon::Box, Icon::Thermometer, Icon::Tag];
}


/// Something drawn on the design page itself rather than stacked with the text: a frame has to
/// sit at the edge of the tag whatever the text does, so it cannot be a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decor {
    Frame { inset: usize, thickness: usize, dash: Option<usize> },
    CornerMarks { inset: usize, len: usize },
    DoubleFrame { inset: usize, gap: usize, thickness: usize },
    Perforated { inset: usize, step: usize },
    TearLine { y: usize },
    Hole { r: i32 },
    Hazard { inset: usize, thickness: usize },
    CornerOrnaments { inset: usize, len: usize },
    Oval { inset: usize },
    Arrow { y: usize },
}

/// A label page, built from the top down on its design page.
pub struct Label {
    parts: Vec<Bitmap>,
    decor: Vec<Decor>,
}

impl Default for Label {
    fn default() -> Self {
        Label::new()
    }
}

impl Label {
    pub fn new() -> Label {
        Label { parts: Vec::new(), decor: Vec::new() }
    }

    fn opts(px: f32, font: FontChoice, align: Align, margin_x: f32) -> TextOpts {
        TextOpts { px, font, align, invert: false, break_anywhere: false, line_gap: 0.0, margin_y: 0.0, margin_x }
    }

    /// Wrapped text across the design page. A blank string, or a machine with no usable font,
    /// keeps the room a line would take so the parts below stay where they were put.
    ///
    /// The builder cannot fail: on a label the picture is the fallback, and a line that cannot be
    /// set must not cost the user the rest of the label.
    fn put(mut self, s: &str, opts: TextOpts) -> Label {
        match text::text_at(LABEL_PAGE_W, s, opts) {
            Ok(b) => self.parts.push(b),
            Err(_) => self.parts.push(Bitmap::blank_at(LABEL_PAGE_W, (opts.px * 0.6) as usize)),
        }
        self
    }

    /// The heading of the label.
    pub fn title(self, s: &str) -> Label {
        self.put(s, Self::opts(26.0, FontChoice::Bold, Align::Center, MARGIN))
    }

    /// A line of detail, set against the left margin like a listing.
    pub fn line(self, s: &str) -> Label {
        self.put(s, Self::opts(18.0, FontChoice::Sans, Align::Left, MARGIN))
    }

    /// The one thing the label is about.
    pub fn big(self, s: &str) -> Label {
        self.put(s, Self::opts(Self::big_px(s), FontChoice::Sans, Align::Center, MARGIN))
    }

    /// The hero word of a tag: the whole tag is read for this one word, so it is set at the
    /// largest face (up to [`HERO_SIZES`]'s 56 dots) at which it still stands on one line. Bold,
    /// because it is the only thing on the paper that has to be read from far off.
    pub fn hero(self, s: &str) -> Label {
        self.hero_within(HERO_SIZES[0], s)
    }

    /// [`Label::hero`] at most `max_px` tall. A tag that also stacks an [`Label::icon_big`] and a
    /// [`Label::sub`] asks for [`HERO_SHARED_MAX`]: the three parts share the 112 design rows, and
    /// a hero that took all of them would push the small line off the cut edge.
    pub fn hero_within(self, max_px: f32, s: &str) -> Label {
        self.put(s, Self::opts(Self::hero_px(s, max_px), FontChoice::Bold, Align::Center, MARGIN))
    }

    /// The small line under the hero: a date, who a present is from. 14 px, one line, centred.
    pub fn sub(self, s: &str) -> Label {
        self.put(s, Self::opts(SUB_PX, FontChoice::Sans, Align::Center, MARGIN))
    }

    /// The largest size of [`BIG_SIZES`] at which `s` still sets on one line across the design
    /// page, or the smallest of them when even that is too wide (the word is then cut by
    /// [`finish`]).
    fn big_px(s: &str) -> f32 {
        Self::fit_px(s, &BIG_SIZES, FontChoice::Sans)
    }

    /// The largest of [`HERO_SIZES`] no bigger than `max_px` at which `s` still sets on one line.
    fn hero_px(s: &str, max_px: f32) -> f32 {
        let sizes: Vec<f32> = HERO_SIZES.into_iter().filter(|px| *px <= max_px).collect();
        Self::fit_px(s, &sizes, FontChoice::Bold)
    }

    /// The first size of `sizes` (largest first) at which `s` stands on one line, else the
    /// smallest: shrinking stops somewhere rather than looping.
    fn fit_px(s: &str, sizes: &[f32], font: FontChoice) -> f32 {
        sizes.iter().copied().find(|px| Self::one_line_in(s, *px, font)).unwrap_or_else(|| sizes.last().copied().unwrap_or(SUB_PX))
    }

    /// True when `s` stands on one line at `px`: the same number of rows it would take on paper
    /// wide enough never to wrap. The heights are compared instead of measuring the glyphs, so
    /// this holds whatever face the machine actually has.
    fn one_line(s: &str, px: f32) -> bool {
        Self::one_line_in(s, px, FontChoice::Sans)
    }

    fn one_line_in(s: &str, px: f32, font: FontChoice) -> bool {
        let opts = Self::opts(px, font, Align::Center, MARGIN);
        match (text::text_at(LABEL_PAGE_W, s, opts), text::text_at(LABEL_PAGE_W * 64, s, opts)) {
            (Ok(fitted), Ok(unbounded)) => fitted.height == unbounded.height,
            _ => false,
        }
    }

    /// A horizontal rule between the label's margins.
    pub fn rule(mut self) -> Label {
        let mut b = Bitmap::blank_at(LABEL_PAGE_W, RULE_THICK + 2 * 2);
        draw::hline(&mut b, 2, RULE_MARGIN, LABEL_PAGE_W - 1 - RULE_MARGIN, RULE_THICK, (0, 0));
        self.parts.push(b);
        self
    }

    /// A solid frame `inset` dots in from the edge, `thickness` dots of pen.
    pub fn frame(mut self, inset: usize, thickness: usize) -> Label {
        self.decor.push(Decor::Frame { inset, thickness: thickness.max(1), dash: None });
        self
    }

    /// A dashed frame, for a tag that reads as a note rather than as a card: `dash` dots of ink,
    /// then one dot more of paper — a gap no longer than its dash inked half as much as a solid
    /// frame, which is not a dashed frame at all.
    pub fn dashed_frame(mut self, inset: usize, dash: usize) -> Label {
        self.decor.push(Decor::Frame { inset, thickness: FRAME_THICK, dash: Some(dash.max(1)) });
        self
    }

    /// A frame at the usual inset, two dots thick.
    pub fn framed(self) -> Label {
        self.frame(FRAME_INSET, FRAME_THICK)
    }

    /// A dashed frame at the usual inset.
    pub fn dashed(self) -> Label {
        self.dashed_frame(FRAME_INSET, FRAME_DASH)
    }

    /// Two frames, `gap` dots of paper between them: a thick one at `inset` and a hairline inside
    /// it. A double frame is what a parcel or a ticket is printed with — it says "this edge is
    /// part of the thing", where a single frame could be a box drawn over a photo.
    pub fn double_frame(mut self, inset: usize, gap: usize, thickness: usize) -> Label {
        self.decor.push(Decor::DoubleFrame { inset, gap, thickness: thickness.max(1) });
        self
    }

    /// A border of small marks along the four edges, `step` dots apart: the perforated edge of a
    /// stamp. A mark sits on the very edge and bites inwards, so the edge reads as a scalloped cut
    /// rather than as a rule; `inset` pulls the marks inwards when the theme wants them to stay
    /// inside the paper.
    pub fn perforated(mut self, inset: usize, step: usize) -> Label {
        self.decor.push(Decor::Perforated { inset, step: step.max(1) });
        self
    }

    /// A dotted line across the whole tag at design row `y`: where the ticket is torn off. One dot
    /// thick, so it reads as a fold rather than as a rule; it is drawn over the text, like every
    /// other decoration.
    pub fn tear_line(mut self, y: usize) -> Label {
        self.decor.push(Decor::TearLine { y });
        self
    }

    /// A hole punched at the top of the tag, centred: a price tag had to hang on a hook. The ring
    /// is drawn and the paper inside it cleared, so it stays a hole whatever ink is under it.
    pub fn hole(mut self, r: usize) -> Label {
        self.decor.push(Decor::Hole { r: (r as i32).max(1) });
        self
    }

    /// Four little corner brackets, the marks of a printed card. They sit on the rounded cut of
    /// the paper, so they only reach inwards.
    pub fn corner_marks(mut self, len: usize) -> Label {
        self.decor.push(Decor::CornerMarks { inset: MARK_INSET, len: len.max(1) });
        self
    }

    /// A border of diagonal stripes, `thickness` dots deep, `inset` dots in from the edges: the
    /// hazard tape of a shipping tag. The stripes run at 45°, so the border reads as tape at a
    /// glance while still leaving paper between the stripes — a solid border of the same depth
    /// would just be a frame, and a frame does not say "careful".
    pub fn hazard(mut self, inset: usize, thickness: usize) -> Label {
        self.decor.push(Decor::Hazard { inset, thickness: thickness.max(1) });
        self
    }

    /// Two brackets in each corner, the second `ORN_GAP` dots inside the first and as much
    /// shorter: the printed ornament of a bookplate. Drawn with a hairline pen, unlike
    /// [`Label::corner_marks`], because two pens have to be told apart once the head bleeds.
    /// `inset` pulls the whole ornament in from the edge, so the mask cannot eat it.
    pub fn corner_ornaments(mut self, inset: usize, len: usize) -> Label {
        self.decor.push(Decor::CornerOrnaments { inset, len: len.max(1) });
        self
    }

    /// An oval frame `inset` dots in from the edge, with a frame's pen: an ellipse of the page's
    /// own shape, so a tag with one reads as a cut-out (a jar's lid, a name plaque) where a
    /// rectangle reads as a card. Drawn as the perimeter line of the ellipse, eroded by the pen,
    /// so the ring closes all the way round instead of stepping in two dots at a time.
    pub fn oval(mut self, inset: usize) -> Label {
        self.decor.push(Decor::Oval { inset });
        self
    }

    /// A horizontal arrow pointing right, its shaft on design row `y`: the "and then" of a tag
    /// that reads in one direction. Like every decoration it is drawn over the text, so the theme
    /// has to leave it blank rows of its own; it keeps the safety margin at both ends.
    pub fn arrow(mut self, y: usize) -> Label {
        self.decor.push(Decor::Arrow { y });
        self
    }

    /// White text knocked out of a black band across the tag, `inset` dots in from each edge:
    /// loud, and legible from far off (`FRAGILE`, a shelf's name). The band is a part, so it takes
    /// the room a line takes.
    pub fn band(mut self, s: &str, inset: usize) -> Label {
        // `invert` flips the whole bitmap, margins included, so the part is a black band with
        // the glyphs punched white — no second pass needed.
        let opts = TextOpts { px: 20.0, font: FontChoice::Bold, align: Align::Center, invert: true, break_anywhere: false, line_gap: 0.0, margin_y: 2.0, margin_x: MARGIN };
        let mut b = match text::text_at(LABEL_PAGE_W, s, opts) {
            Ok(b) => b,
            Err(_) => Bitmap::blank_at(LABEL_PAGE_W, (opts.px * 0.6) as usize),
        };
        // The band is a full-width part; clearing the outer columns pulls it off the edge.
        if inset > 0 {
            let h = b.height - 1;
            draw::clear_rect(&mut b, 0, 0, inset - 1, h);
            draw::clear_rect(&mut b, LABEL_PAGE_W - inset, 0, LABEL_PAGE_W - 1, h);
        }
        self.parts.push(b);
        self
    }

    /// A small drawing on its own row, centred across the tag.
    pub fn icon(mut self, kind: Icon) -> Label {
        self.parts.push(icon_part(kind, ICON_BOX));
        self
    }

    /// The same drawing, a size up: the second thing a tag is read for after the hero word.
    pub fn icon_big(mut self, kind: Icon) -> Label {
        self.parts.push(icon_part(kind, ICON_BIG));
        self
    }

    /// Blank rows.
    pub fn gap(mut self, rows: usize) -> Label {
        if rows > 0 {
            self.parts.push(Bitmap::blank_at(LABEL_PAGE_W, rows));
        }
        self
    }

    /// How many design rows the parts take before the page is centred and cut: a theme that
    /// wants to keep all its lines under 112 asks this.
    pub fn stack_height(&self) -> usize {
        self.parts.iter().map(|p| p.height).sum()
    }

    /// The finished label: the parts stacked, centred down the design page (the blank rows split
    /// evenly above and below), the decorations drawn over it, the last rows dropped when they run
    /// past 112, the corners rounded off, and the whole page turned a quarter turn clockwise into
    /// the 112 × 240 dots that go to the head.
    pub fn finish(self) -> Bitmap {
        let page = super::stack(&self.parts, 0);
        let mut out = Bitmap::blank_at(LABEL_PAGE_W, LABEL_PAGE_H);
        let (wb, rows) = (out.width_bytes(), page.height.min(LABEL_PAGE_H));
        // 240 dots is 30 whole bytes, so a line of a wider part (a 384-dot piece stacked in by
        // mistake) copies cleanly into the page width instead of shifting the rows.
        let bytes = wb.min(page.width_bytes());
        // The stack sits in the middle of the page: a label with a rule and two lines reads as one
        // block, not as a line glued to the top edge. A stack taller than the page keeps its top
        // and is truncated at 112, as before.
        let top = LABEL_PAGE_H.saturating_sub(page.height) / 2;
        for y in 0..rows {
            let (to, from) = ((top + y) * wb, y * page.width_bytes());
            out.data[to..to + bytes].copy_from_slice(&page.data[from..from + bytes]);
        }
        // The decorations go over the text: a frame drawn under a line that reaches the edge
        // would be invisible exactly where it matters.
        for d in &self.decor {
            d.draw(&mut out);
        }
        mask_corners(&mut out);
        rotate_cw(&out)
    }
}

impl Decor {
    /// Draw this decoration on the design page. `Bitmap::set` clips, so an inset past the edge
    /// simply draws nothing rather than panicking.
    fn draw(&self, page: &mut Bitmap) {
        let (w, h) = (page.width, page.height);
        match *self {
            Decor::Frame { inset, thickness, dash } => {
                let t = thickness.max(1);
                if w <= 2 * inset + t || h <= 2 * inset + t {
                    return;
                }
                let (x0, y0, x1, y1) = (inset, inset, w - 1 - inset, h - 1 - inset);
                // A dashed frame restarts its dashes at each corner, so the four sides look
                // alike; `(0, 0)` is what `draw` takes for a solid line, and the paper between
                // two dashes is a dot wider than the dash (see `FRAME_DASH`).
                let d = dash.map_or((0, 0), |n| (n, n + 1));
                draw::hline(page, y0, x0, x1, t, d);
                draw::hline(page, y1 + 1 - t, x0, x1, t, d);
                draw::vline(page, x0, y0, y1, t, d);
                draw::vline(page, x1 + 1 - t, y0, y1, t, d);
            }
            Decor::DoubleFrame { inset, gap, thickness } => {
                // Outer frame at `inset`, inner one `thickness + gap` further in, so the paper
                // between the two pens is exactly `gap` dots.
                let t = thickness.max(1);
                let inner = inset + t + gap;
                if w <= 2 * inner + t || h <= 2 * inner + t {
                    return;
                }
                draw::rect(page, inset, inset, w - 1 - inset, h - 1 - inset, t);
                draw::rect(page, inner, inner, w - 1 - inner, h - 1 - inner, t);
            }
            Decor::Perforated { inset, step } => {
                // A mark every `step` dots along each of the four edges, two dots wide and two deep,
                // biting inwards from the edge. A disc of radius one would ink three dots along the
                // edge and, at a step of three, the marks would join into a solid border — which is
                // just a frame, not a perforation.
                let (x0, x1, y0, y1) = (inset, w.saturating_sub(1 + inset), inset, h.saturating_sub(1 + inset));
                if w <= 2 * inset || h <= 2 * inset {
                    return;
                }
                let (m, step) = (PERF_MARK, step.max(1));
                let mut x = x0;
                while x <= x1 {
                    // Inwards is +y on the top edge and -y on the bottom one.
                    draw::fill_rect(page, x, y0, x + m - 1, y0 + m - 1);
                    draw::fill_rect(page, x, y1 + 1 - m, x + m - 1, y1);
                    x += step;
                }
                let mut y = y0;
                while y <= y1 {
                    draw::fill_rect(page, x0, y, x0 + m - 1, y + m - 1);
                    draw::fill_rect(page, x1 + 1 - m, y, x1, y + m - 1);
                    y += step;
                }
            }
            Decor::TearLine { y } => {
                if y >= h {
                    return;
                }
                draw::hline(page, y, 0, w - 1, 1, TEAR_DASH);
            }
            Decor::Hole { r } => {
                // A ring one dot thick with its inside cleared: on a page that is blank there, a
                // hole drawn as nothing would be invisible.
                if 2 * r + 2 >= h.min(w) as i32 {
                    return;
                }
                let (cx, cy) = ((w / 2) as i32, r + 1);
                draw::disc(page, cx, cy, r, Some(1));
                draw::punch(page, cx, cy, r - 1);
            }
            Decor::CornerMarks { inset, len } => corner_brackets(page, inset, len, FRAME_THICK),
            Decor::Hazard { inset, thickness } => {
                // A stripe is a diagonal: `x + y` is constant along one, so the border inks three
                // dots of every six in each direction. The band is only `thickness` dots deep, so
                // the two rows (or columns) of an edge are a dot out of phase and the stripes step
                // down the edge instead of stacking into a solid border. The whole band sits
                // `inset` dots in, so the mask and the head cannot cut it.
                let t = thickness.max(1);
                if w <= 2 * (inset + t) || h <= 2 * (inset + t) {
                    return;
                }
                let (on, off) = HAZARD_STRIPE;
                let period = on + off;
                for y in 0..h {
                    for x in 0..w {
                        let on_edge = x < inset + t
                            || x + t >= w.saturating_sub(inset)
                            || y < inset + t
                            || y + t >= h.saturating_sub(inset);
                        if on_edge && (x + y) % period < on {
                            page.set(x, y);
                        }
                    }
                }
            }
            Decor::CornerOrnaments { inset, len } => {
                // The outer bracket, then a shorter one `ORN_GAP` dots in: the two ends meet, so
                // the hollow between the pens is a corner-shaped wedge rather than a band.
                corner_brackets(page, inset, len, ORN_PEN);
                corner_brackets(page, inset + ORN_GAP, len.saturating_sub(ORN_GAP), ORN_PEN);
            }
            Decor::Oval { inset } => {
                // The ring is the band between the ellipse and the same ellipse pulled in by the
                // pen, and a dot inks it when its centre falls within half a dot of that band.
                // Scanning rows alone cannot draw it: the flat top and bottom of a wide ellipse
                // meet a row in a single dot that sits right on the boundary, so the two long
                // sides of the ring come out open. A distance in dots is the same measure in
                // every direction, so the four sides ink alike. `inset` is measured from the page
                // edge on both axes, so the ring sits the same distance in all round.
                let t = FRAME_THICK as f32;
                if w <= 2 * inset + FRAME_THICK || h <= 2 * inset + FRAME_THICK {
                    return;
                }
                let (cx, cy) = ((w - 1) as f32 / 2.0, (h - 1) as f32 / 2.0);
                let (rx, ry) = (cx - inset as f32, cy - inset as f32);
                // The inner pen path, kept off zero so a fat pen on a thin page divides nothing.
                let (ix, iy) = ((rx - t).max(0.5), (ry - t).max(0.5));
                for y in 0..h {
                    let dy = y as f32 - cy;
                    for x in 0..w {
                        let dx = x as f32 - cx;
                        let out = ellipse_distance(dx, dy, rx, ry);
                        let inn = ellipse_distance(dx, dy, ix, iy);
                        if out <= HALF_DOT && inn >= -HALF_DOT {
                            page.set(x, y);
                        }
                    }
                }
            }
            Decor::Arrow { y } => {
                // A shaft across the tag, then a filled triangle for the head: the head is what
                // says which way, so it is solid where the shaft is a rule. The whole arrow sits
                // the safety margin in, like a frame, so the mask cannot cut its point off.
                let (x0, x1) = (SAFETY_MARGIN, w.saturating_sub(1 + SAFETY_MARGIN));
                let mid = y + ARROW_THICK / 2;
                if x1 <= x0 + ARROW_HEAD + 1 || mid < ARROW_HALF || mid + ARROW_HALF >= h {
                    return;
                }
                let base = x1 - ARROW_HEAD;
                draw::hline(page, y, x0, base, ARROW_THICK, (0, 0));
                for x in base..=x1 {
                    // The head narrows to a single dot at the tip, so the point still inks.
                    let half = (x1 - x) * ARROW_HALF / (x1 - base).max(1);
                    draw::vline(page, x, mid - half, mid + half, 1, (0, 0));
                }
            }
        }
    }
}

/// The distance, in dots, between an ellipse and a point given as an offset from its centre:
/// negative inside, zero on the curve. It is the algebraic form divided by the length of its
/// gradient, which is exact on the boundary and stays a fair pen measure next to it — where the
/// raw form would call a dot on a flat side twice as far out as the same dot at an end. A point
/// at the centre is at infinity inside, so a pen never inks it.
fn ellipse_distance(dx: f32, dy: f32, rx: f32, ry: f32) -> f32 {
    let f = (dx / rx) * (dx / rx) + (dy / ry) * (dy / ry) - 1.0;
    let (gx, gy) = (dx / (rx * rx), dy / (ry * ry));
    let g = 2.0 * (gx * gx + gy * gy).sqrt();
    if g < 1e-6 {
        -f32::INFINITY
    } else {
        f / g
    }
}

/// A bracket in each of the four corners: two arms of `len` dots meeting at the corner, drawn
/// `inset` dots in from the edge with a pen `t` dots thick.
fn corner_brackets(page: &mut Bitmap, inset: usize, len: usize, t: usize) {
    let (w, h) = (page.width, page.height);
    if w <= 2 * inset + 2 || h <= 2 * inset + 2 {
        return;
    }
    let (x0, y0, x1, y1) = (inset, inset, w - 1 - inset, h - 1 - inset);
    let (t, len) = (t.max(1), len.max(1).min(x1.saturating_sub(x0)).min(y1.saturating_sub(y0)));
    // Each bracket is two arms meeting in the corner; the right and bottom ones are pulled inside
    // by the pen so they do not fall off the page.
    for (x, y, dx, dy) in [(x0, y0, 1isize, 1isize), (x1 + 1 - t, y0, -1, 1), (x0, y1 + 1 - t, 1, -1), (x1 + 1 - t, y1 + 1 - t, -1, -1)] {
        if dx > 0 {
            draw::hline(page, y, x, x + len, t, (0, 0));
        } else {
            draw::hline(page, y, x.saturating_sub(len), x, t, (0, 0));
        }
        if dy > 0 {
            draw::vline(page, x, y, y + len, t, (0, 0));
        } else {
            draw::vline(page, x, y.saturating_sub(len), y, t, (0, 0));
        }
    }
}

/// One icon as a part: a band `size` dots tall of paper, the drawing centred across the page.
/// Every shape is built from lines and discs, so it stays crisp at one bit. The coordinates below
/// are the ones of the [`ICON_BOX`] box; `k` scales them to the box actually asked for, so `icon`
/// and `icon_big` share one set of shapes.
fn icon_part(kind: Icon, size: usize) -> Bitmap {
    let mut b = Bitmap::blank_at(LABEL_PAGE_W, size);
    let (cx, cy) = ((LABEL_PAGE_W / 2) as i32, (size / 2) as i32);
    let k = size as f32 / ICON_BOX as f32;
    // A nominal offset in the 24-dot box, in dots of this one. A pen never goes below one dot:
    // a half-dot line inks nothing at all.
    let r = |v: f32| (v * k).round() as i32;
    let pen = r(2.0).max(1);
    let pi = std::f32::consts::PI;
    match kind {
        Icon::Star => {
            // Five points, alternating long and short radii, joined by a 2-dot pen.
            let mut pts = [(0i32, 0i32); 10];
            for (i, p) in pts.iter_mut().enumerate() {
                let rad = if i % 2 == 0 { 11.0 * k } else { 4.4 * k };
                let a = -pi / 2.0 + i as f32 * pi / 5.0;
                *p = (cx + (rad * a.cos()).round() as i32, cy + (rad * a.sin()).round() as i32);
            }
            for i in 0..10 {
                let (a, z) = (pts[i], pts[(i + 1) % 10]);
                draw::line(&mut b, a.0, a.1, z.0, z.1, pen);
            }
            draw::disc(&mut b, cx, cy, r(2.0).max(1), None);
        }
        Icon::Heart => {
            // The classic implicit heart, scaled to the box: filled, so it reads at arm's length.
            let n = r(11.0);
            for yy in -n..=n {
                for xx in -n..=n {
                    let x = xx as f32 / (10.0 * k) * 1.2;
                    let y = -(yy as f32) / (10.0 * k) * 1.2 + 0.3;
                    let t = x * x + y * y - 1.0;
                    if t * t * t - x * x * y * y * y <= 0.0 {
                        draw::put(&mut b, cx + xx, cy + yy, true);
                    }
                }
            }
        }
        Icon::Leaf => {
            // An almond: rows narrow towards the tip, with a slanted midrib cleared out of it.
            let n = r(10.0).max(1);
            for dyy in -n..=n {
                let t = dyy as f32 / n as f32;
                let half = (6.0 * k * (1.0 - t * t).max(0.0).sqrt()).round() as i32;
                if half < 1 {
                    continue;
                }
                draw::hline(&mut b, (cy + dyy) as usize, (cx - half) as usize, (cx + half) as usize, 1, (0, 0));
            }
            for dyy in -(n - 2)..=(n - 2) {
                let off = (dyy as f32 * 0.35).round() as i32;
                draw::clear(&mut b, (cx + off) as usize, (cy + dyy) as usize);
            }
            // A stem below the leaf, and one diagonal vein to show which way it grows.
            draw::line(&mut b, cx, cy + r(9.0), cx + r(2.0), cy + r(11.0), 1);
        }
        Icon::Snowflake => {
            // Three axes at 60°, each with a pair of branches near its ends.
            for k3 in 0..3 {
                let a = k3 as f32 * pi / 3.0;
                let (dx, dy) = ((a.cos() * 10.0 * k).round() as i32, (a.sin() * 10.0 * k).round() as i32);
                draw::line(&mut b, cx - dx, cy - dy, cx + dx, cy + dy, pen);
            }
            for k3 in 0..6 {
                let a = k3 as f32 * pi / 3.0;
                let (ex, ey) = (cx + (a.cos() * 7.0 * k).round() as i32, cy + (a.sin() * 7.0 * k).round() as i32);
                for s in [-1.0f32, 1.0] {
                    let ba = a + s * 0.9;
                    draw::line(&mut b, ex, ey, ex + (ba.cos() * 4.0 * k).round() as i32, ey + (ba.sin() * 4.0 * k).round() as i32, pen);
                }
            }
        }
        Icon::Flame => {
            // A flame: a cone that widens from a point to a round belly, with the tip leaning a
            // dot so it reads as fire rather than as a drop. The belly is a filled disc, and a
            // cleared tongue of paper inside keeps the two halves from welding into one blob.
            let (tip, base) = (cy - r(11.0), cy + r(3.0));
            let hw = r(6.0).max(1);
            for y in tip.max(0)..=base {
                let t = (y - tip) as f32 / (base - tip).max(1) as f32;
                let half = (hw as f32 * t).round() as i32;
                let x = cx + (1.0 - t).round() as i32;
                draw::hline(&mut b, y as usize, (x - half) as usize, (x + half) as usize, 1, (0, 0));
            }
            draw::disc(&mut b, cx, base, hw, None);
            draw::clear(&mut b, (cx + r(1.0)) as usize, (cy + r(1.0)) as usize);
            draw::clear(&mut b, (cx + r(1.0)) as usize, (cy + r(2.0)) as usize);
        }
        Icon::Drop => {
            // The same belly, but drawn hollow with a straight point above it: the outline is what
            // tells a drop from the flame at this size, where a fill would look the same.
            let (tip, base) = (cy - r(11.0), cy + r(3.0));
            let hw = r(6.0).max(1);
            draw::disc(&mut b, cx, base, hw, Some(pen));
            for y in tip.max(0)..base {
                let t = (y - tip) as f32 / (base - tip).max(1) as f32;
                let half = (hw as f32 * t).round() as i32;
                draw::put(&mut b, cx - half, y, true);
                draw::put(&mut b, cx + half, y, true);
            }
            // One dot of paper where the light falls, so the inside is not a hole.
            draw::clear(&mut b, (cx - r(2.0)) as usize, (cy + r(2.0)) as usize);
        }
        Icon::Bottle => {
            // A bottle in silhouette: body, shoulder, neck and cap, all filled — at one bit an
            // outline of this shape fills in once the head bleeds.
            let (x0, x1) = (cx - r(5.0), cx + r(5.0));
            draw::fill_rect(&mut b, x0 as usize, (cy - r(1.0)) as usize, x1 as usize, (cy + r(10.0)) as usize);
            draw::fill_rect(&mut b, (cx - r(2.0)) as usize, (cy - r(7.0)) as usize, (cx + r(2.0)) as usize, (cy - r(1.0)) as usize);
            draw::fill_rect(&mut b, (cx - r(3.0)) as usize, (cy - r(10.0)) as usize, (cx + r(3.0)) as usize, (cy - r(7.0)) as usize);
            // The label band, cleared, so the body is not one black rectangle.
            draw::clear_rect(&mut b, (x0 + 1).max(0) as usize, (cy + r(2.0)) as usize, (x1 - 1).max(0) as usize, (cy + r(6.0)) as usize);
        }
        Icon::Box => {
            // A parcel: a box outline with the tape down the middle and across, which is what
            // makes a square read as something wrapped rather than as a frame.
            let (x0, y0, x1, y1) = ((cx - r(9.0)).max(0) as usize, (cy - r(8.0)).max(0) as usize, (cx + r(9.0)) as usize, (cy + r(8.0)) as usize);
            draw::rect(&mut b, x0, y0, x1, y1, pen as usize);
            draw::vline(&mut b, (cx - pen / 2) as usize, y0, y1, pen as usize, (0, 0));
            let mid = (cy - r(2.0)) as usize;
            draw::hline(&mut b, mid, x0, x1, pen as usize, (0, 0));
        }
        Icon::Thermometer => {
            // A tube with a bulb at its foot, and three ticks up the right: the ticks are what
            // say "thermometer" rather than "pin".
            let (top, foot) = (cy - r(9.0), cy + r(4.0));
            draw::vline(&mut b, (cx - r(1.0)) as usize, top.max(0) as usize, foot as usize, pen as usize, (0, 0));
            draw::disc(&mut b, cx, cy + r(7.0), r(4.0).max(1), Some(pen));
            for dy in [-5.0f32, -1.0, 3.0] {
                let y = (cy + r(dy)) as usize;
                draw::hline(&mut b, y, (cx + r(3.0)) as usize, (cx + r(6.0)) as usize, 1, (0, 0));
            }
        }
        Icon::Tag => {
            // A luggage tag: a pointed body with a hole on the point, drawn in outline so the
            // paper inside it stays white.
            let (x0, x1) = (cx - r(4.0), cx + r(10.0));
            let (y0, y1, tip) = (cy - r(7.0), cy + r(7.0), cx - r(10.0));
            let t = pen;
            draw::hline(&mut b, y0.max(0) as usize, x0 as usize, x1 as usize, t as usize, (0, 0));
            draw::hline(&mut b, y1.max(0) as usize, x0 as usize, x1 as usize, t as usize, (0, 0));
            draw::vline(&mut b, x1 as usize, y0.max(0) as usize, y1.max(0) as usize, t as usize, (0, 0));
            draw::line(&mut b, x0, y0, tip, cy, t);
            draw::line(&mut b, x0, y1, tip, cy, t);
            draw::punch(&mut b, cx - r(1.0), cy, r(1.5).max(1));
        }
    }
    b
}


/// A bitmap turned a quarter turn clockwise: `out(x, y) = in(y, H - 1 - x)`, where `H` is the
/// height of the input. The 240 × 112 design page becomes the 112 × 240 dots of one label, so the
/// text that reads left to right on the page reads top to bottom on the paper.
pub(super) fn rotate_cw(bitmap: &Bitmap) -> Bitmap {
    let mut out = Bitmap::blank_at(bitmap.height, bitmap.width);
    for y in 0..out.height {
        for x in 0..out.width {
            // `get` answers false outside the bitmap, so the padding of the last byte cannot leak.
            if bitmap.get(y, bitmap.height - 1 - x) {
                out.set(x, y);
            }
        }
    }
    out
}

/// Clear the dots outside the rounded rectangle the paper is cut to.
///
/// `picture::mask_label_corners` draws the same shape but is private to its module; the two must
/// stay in step (both read [`LABEL_CORNER`]). [`super::svg::label_svg`] masks the page it rasterised
/// with this too, so a design drawn in SVG is cut exactly like one stacked by hand.
pub(super) fn mask_corners(bitmap: &mut Bitmap) {
    let (w, h, r) = (bitmap.width, bitmap.height, LABEL_CORNER);
    let wb = bitmap.width_bytes();
    for y in 0..h {
        for x in 0..w {
            let in_corner = (x < r && y < r)
                || (x >= w.saturating_sub(r) && y < r)
                || (x < r && y >= h.saturating_sub(r))
                || (x >= w.saturating_sub(r) && y >= h.saturating_sub(r));
            if !in_corner {
                continue;
            }
            let (cx, cy) = if x < r && y < r {
                (r as f32 - 0.5, r as f32 - 0.5)
            } else if x >= w - r && y < r {
                ((w - r) as f32 - 0.5, r as f32 - 0.5)
            } else if x < r && y >= h - r {
                (r as f32 - 0.5, (h - r) as f32 - 0.5)
            } else {
                ((w - r) as f32 - 0.5, (h - r) as f32 - 0.5)
            };
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            if dx * dx + dy * dy > (r as f32) * (r as f32) {
                bitmap.data[y * wb + x / 8] &= !(0x80 >> (x % 8));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::render::picture::{LABEL_HEIGHT, LABEL_WIDTH};
    use super::*;

    /// A design page with every dot inked.
    fn black_page() -> Bitmap {
        let mut b = Bitmap::blank_at(LABEL_PAGE_W, LABEL_PAGE_H);
        for y in 0..LABEL_PAGE_H {
            for x in 0..LABEL_PAGE_W {
                b.set(x, y);
            }
        }
        b
    }

    /// A bar of ink `rows` deep across the whole design page: one line at the widest the page
    /// allows, so its position and thickness are easy to read back after the turn.
    fn block(rows: usize) -> Bitmap {
        let mut b = Bitmap::blank_at(LABEL_PAGE_W, rows);
        for y in 0..rows {
            for x in 0..LABEL_PAGE_W {
                b.set(x, y);
            }
        }
        b
    }

    fn cols_with_ink(page: &Bitmap) -> (usize, usize) {
        let ink = |x: usize| (0..page.height).any(|y| page.get(x, y));
        let first = (0..page.width).find(|&x| ink(x)).expect("the page has ink");
        let last = (0..page.width).rev().find(|&x| ink(x)).expect("the page has ink");
        (first, last)
    }

    /// A label made of parts alone, no decoration: the tests below read the page the stack makes.
    fn page_of(parts: Vec<Bitmap>) -> Label {
        Label { parts, decor: Vec::new() }
    }

    #[test]
    #[ignore]
    fn print_label_heights() {
        // The stacks the label themes are built from, drawn with their hints, so the 112-row page
        // can be checked without looking at a picture. The test that fails when one of them grows
        // past the page is `every_label_theme_fits_on_its_tag`, in `theme.rs`.
        let stacks: [(&str, Label); 8] = [
            ("address", Label::new().dashed().line("A. Person").line("12 Rue du Pain").line("75001 Paris")),
            ("gift", Label::new().hero_within(HERO_SHARED_MAX, "Alex").icon_big(Icon::Heart).sub("from Me")),
            ("shelf", Label::new().hero("MILK").sub("2026-01-01")),
            ("name", Label::new().hero_within(HERO_SHARED_MAX, "Alex").sub("Say hello").icon_big(Icon::Star)),
            ("parcel", Label::new().double_frame(SAFETY_MARGIN, 2, 1).hero("FRAGILE").sub("A. Person")),
            ("freezer", Label::new().hero_within(HERO_SHARED_MAX, "CHILI").sub("2026-01-01").icon_big(Icon::Snowflake)),
            ("plant", Label::new().hero_within(HERO_SHARED_MAX, "BASIL").sub("Water weekly").icon_big(Icon::Leaf)),
            ("stamp", Label::new().perforated(SAFETY_MARGIN, 3).hero("1.20").sub("TRONIC POST")),
        ];
        for (name, l) in stacks {
            println!("{name}: {} of {LABEL_PAGE_H}", l.stack_height());
        }
    }

    #[test]
    fn a_label_page_is_printed_as_112_by_240() {
        let page = Label::new().title("Coffee").line("1.50").rule().big("OK").gap(4).finish();
        assert_eq!((page.width, page.height), (LABEL_WIDTH, LABEL_HEIGHT));
        assert_eq!(page.data.len(), 14 * LABEL_HEIGHT, "14 bytes a line, 240 lines");
    }

    #[test]
    fn the_design_is_landscape() {
        // The page is laid out lying down: 30 mm across, 14 mm down, so the parts are set on 240
        // dots and the finished bitmap is the same page turned a quarter turn clockwise.
        assert_eq!((LABEL_PAGE_W, LABEL_PAGE_H), (240, 112), "30 × 14 mm at 8 dots a millimetre");
        assert!(LABEL_PAGE_W > LABEL_PAGE_H, "the design page is wider than it is tall");
        // One inked row of the design comes out as one inked column of the print: the page did
        // turn, rather than being laid out in the orientation of the head.
        let page = page_of(vec![block(1)]).finish();
        let (first, last) = cols_with_ink(&page);
        assert_eq!((first, last), (56, 56), "the centred row lands in the middle column");
        assert!((0..page.height).all(|y| page.get(56, y)), "the row spans the whole 240 dots, now downwards");
        for y in 0..page.height {
            assert_eq!((0..page.width).filter(|&x| page.get(x, y)).count(), 1, "row {y} holds one dot, not a line");
        }
        // And the other way round: a column of the design is a row of the print, so the 240 dots
        // of the page become the 240 rows down the paper.
        let mut design = Bitmap::blank_at(LABEL_PAGE_W, LABEL_PAGE_H);
        for y in 0..LABEL_PAGE_H {
            design.set(LABEL_PAGE_W - 1, y);
        }
        let page = page_of(vec![design]).finish();
        // The corners of the design page are rounded off, so the last row of the print is inked
        // between them rather than from edge to edge: the ends of that column were cut away.
        assert!((12..page.width - 12).all(|x| page.get(x, LABEL_HEIGHT - 1)), "the right column of the design is the last row of the print");
        assert!(!page.get(0, LABEL_HEIGHT - 1) && !page.get(page.width - 1, LABEL_HEIGHT - 1), "the cut corners of that column are blank");
        // And the blank left column of the design is the first row of the print, edge to edge.
        assert!((0..page.width).all(|x| !page.get(x, 0)), "the blank left column of the design is a blank first row of the print");
    }

    #[test]
    fn a_page_shorter_than_the_label_leaves_the_rest_blank() {
        // A short stack keeps blank paper on both sides of the ink: what used to be blank rows
        // above and below the text is now blank columns left and right of it.
        let page = page_of(vec![block(20)]).finish();
        let (first, last) = cols_with_ink(&page);
        assert_eq!(last - first + 1, 20);
        assert!(first > 20 && last < LABEL_WIDTH - 20, "{first}..{last}: the ink is an island");
    }

    #[test]
    fn the_corners_of_a_label_page_are_masked() {
        let page = page_of(vec![black_page()]).finish();
        assert!(!page.get(0, 0) && !page.get(LABEL_WIDTH - 1, 0), "the top corners are cut");
        assert!(!page.get(0, LABEL_HEIGHT - 1) && !page.get(LABEL_WIDTH - 1, LABEL_HEIGHT - 1), "the bottom corners are cut");
        assert!(page.get(LABEL_WIDTH / 2, LABEL_HEIGHT / 2), "the middle keeps its ink");
        assert!(page.get(LABEL_WIDTH / 2, 0) && page.get(0, LABEL_HEIGHT / 2), "the edges away from the corners keep theirs");
    }

    #[test]
    fn a_long_big_line_shrinks_instead_of_breaking() {
        // A heading too wide for the tag is set smaller until it stands on one line: `DELICATESSEN`
        // must not come out as `DELICAT` / `ESSEN`, which cannot be read from a shelf.
        for s in ["DELICATESSEN", "Sourdough loaf"] {
            let widest = BIG_SIZES[0];
            assert!(!Label::one_line(s, widest), "{s:?} wraps at {widest}: the check has something to catch");
            let px = Label::big_px(s);
            assert!(px < widest, "{s:?} shrank to {px} instead of breaking at {widest}");
            assert!(Label::one_line(s, px), "{s:?} at {px}: the size it settled on is still wrapped");
            // The part really is one line tall, not a stack of pieces.
            let part = Label::new().big(s).parts.remove(0);
            let one = text::text_at(LABEL_PAGE_W, s, Label::opts(px, FontChoice::Sans, Align::Center, MARGIN)).unwrap().height;
            assert_eq!(part.height, one, "{s:?} at {px} is drawn on one line");
            let wrapped = text::text_at(LABEL_PAGE_W, s, Label::opts(widest, FontChoice::Sans, Align::Center, MARGIN)).unwrap().height;
            assert!(one < wrapped, "{s:?}: the line is shorter than the heading it would have been");
        }
        // `one_line` counts the rows of word-wrapped text, so the label must never ask for a
        // letter wrap: with `break_anywhere` the font would split a word at any letter.
        assert!(!Label::opts(18.0, FontChoice::Sans, Align::Center, MARGIN).break_anywhere, "one_line assumes WrapStyle::Word");
        // When even the smallest size wraps, the smallest is used and the word overflows the tag,
        // clipped at its edge: shrinking stops somewhere rather than looping.
        assert_eq!(Label::big_px(&"M".repeat(40)), BIG_SIZES[BIG_SIZES.len() - 1], "nothing fits: the smallest size is used");
    }

    #[test]
    fn the_hero_word_fills_the_tag() {
        // The hero is the whole tag: the largest face of `HERO_SIZES` at which the word still
        // stands on one line, and no smaller. `MILK` fits at the top size, so it is set there.
        assert_eq!(Label::hero_px("MILK", HERO_SIZES[0]), HERO_SIZES[0], "a short word is set smaller than the tag allows");
        let part = Label::new().hero("MILK").parts.remove(0);
        let top = text::text_at(LABEL_PAGE_W, "MILK", Label::opts(HERO_SIZES[0], FontChoice::Bold, Align::Center, MARGIN)).unwrap();
        assert_eq!(part.height, top.height, "the hero is not drawn at the size it chose");
        // And it is the biggest thing a tag can set: well above `big`, whose top size is 40.
        assert!(HERO_SIZES[0] > BIG_SIZES[0], "the hero is no bigger than the big line");
        // A word too wide for the paper shrinks instead of breaking, and then it does fill it:
        // `SOURDOUGH` is set at the size whose line is the widest that still fits between the
        // margins, so its ink runs most of the way across the tag.
        assert!(Label::hero_px("SOURDOUGH", HERO_SIZES[0]) < HERO_SIZES[0], "the word fits at the top size: nothing to fill");
        let part = Label::new().hero("SOURDOUGH").parts.remove(0);
        let (x0, _, x1, _) = draw::ink_box(&part).expect("the hero drew nothing");
        assert!(x1 - x0 + 1 >= 190, "the hero covers {} dots of {LABEL_PAGE_W}", x1 - x0 + 1);
        // A tag that also carries an icon and a sub-line asks for a smaller cap, and gets it.
        let shared = Label::new().hero_within(HERO_SHARED_MAX, "MILK").parts.remove(0);
        assert!(shared.height < part.height.max(top.height), "the capped hero is as tall as the free one");
        assert!(shared.height > 0);
    }

    #[test]
    fn a_sub_line_is_one_small_line() {
        // The sub-line is the second thing read on a tag: 14 dots, one line, centred. A date or
        // "from Alex" has to come out as a single line of small print, not as a second heading.
        assert_eq!(SUB_PX, 14.0, "the sub-line is 14 px");
        assert!(SUB_PX * 2.0 < HERO_SIZES[0], "the sub-line is not a third of the hero's face");
        for s in ["2026-11-13", "from Alex", "Water weekly", "Best before November"] {
            assert!(Label::one_line_in(s, SUB_PX, FontChoice::Sans), "{s:?} wraps at {SUB_PX} px");
            let part = Label::new().sub(s).parts.remove(0);
            let one = text::text_at(LABEL_PAGE_W, s, Label::opts(SUB_PX, FontChoice::Sans, Align::Center, MARGIN)).unwrap();
            assert_eq!(part.height, one.height, "{s:?} is not drawn on one line");
        }
    }

    #[test]
    fn every_icon_inks_a_shape_of_its_own() {
        // Every icon, at both sizes: a shape of its own (no two the same), inside the box it was
        // given, and enough ink to survive the head bleeding a dot.
        let sizes = [(ICON_BOX, false), (ICON_BIG, true)];
        let mut seen: Vec<(Icon, Bitmap)> = Vec::new();
        for kind in Icon::ALL {
            for (box_size, big) in sizes {
                let part = icon_part(kind, box_size);
                assert_eq!(part.height, box_size, "{kind:?}: not the box it was asked for");
                let (x0, y0, x1, y1) = draw::ink_box(&part).unwrap_or_else(|| panic!("{kind:?} ({box_size}): drew nothing"));
                assert!(y1 - y0 + 1 <= box_size && x1 - x0 + 1 <= box_size, "{kind:?} ({box_size}): {x0},{y0}..{x1},{y1} leaves its box");
                let ink: u32 = part.data.iter().map(|b| b.count_ones()).sum();
                assert!(ink > 20, "{kind:?} ({box_size}): {ink} dots of ink is not a shape");
                // Centred across the tag, like every other part.
                let mid = LABEL_PAGE_W / 2;
                assert!(x0 < mid && x1 > mid, "{kind:?} ({box_size}): {x0}..{x1} is off centre");
                if !big {
                    assert!(seen.iter().all(|(k, b)| *k == kind || b.data != part.data), "{kind:?}: looks exactly like an earlier icon");
                    seen.push((kind, part));
                }
                // And it really lands on the printed tag, at the size it asked for.
                let page = if big { Label::new().icon_big(kind) } else { Label::new().icon(kind) }.finish();
                assert_ne!(page.data, Label::new().finish().data, "{kind:?}: drew nothing on the page");
                assert!(ink_in(&page, 0, 0, LABEL_WIDTH - 1, LABEL_HEIGHT - 1) > 20, "{kind:?}: barely any ink on the page");
            }
        }
        assert_eq!(seen.len(), Icon::ALL.len(), "one shape per icon");
    }

    #[test]
    fn the_page_is_centred_across_the_label() {
        // A bar of ink sits in the middle of the 112 design rows with the same blank band on each
        // side (the odd row goes on the right of the print), so a tag with a rule and two lines
        // reads as one block instead of a line glued to the edge.
        for rows in [39usize, 40, 41] {
            let page = page_of(vec![block(rows)]).finish();
            let (first, last) = cols_with_ink(&page);
            assert_eq!(last - first + 1, rows, "{rows} rows came out whole");
            let after = LABEL_WIDTH - 1 - last;
            assert!(first > 0 && after > 0, "{rows} rows: {first} blank columns before, {after} after");
            assert!(first.abs_diff(after) <= 1, "{rows} rows: {first} before, {after} after");
        }
        // A stack taller than the page keeps its top and is cut at 112 (see `a_long_line_…`).
        let page = page_of(vec![block(LABEL_PAGE_H + 60)]).finish();
        assert!(page.get(LABEL_WIDTH - 1, LABEL_HEIGHT / 2), "a page that overflows starts at the first row");
    }

    #[test]
    fn a_long_line_is_truncated_not_panicking() {
        let page = Label::new().title("Something far too long for fourteen millimetres of paper").line(&"x".repeat(400)).gap(400).finish();
        assert_eq!((page.width, page.height), (LABEL_WIDTH, LABEL_HEIGHT));
    }

    /// Ink in the box (`x0`,`y0`)–(`x1`,`y1`) of the printed bitmap.
    fn ink_in(page: &Bitmap, x0: usize, y0: usize, x1: usize, y1: usize) -> u32 {
        let mut n = 0;
        for y in y0..=y1.min(page.height - 1) {
            for x in x0..=x1.min(page.width - 1) {
                if page.get(x, y) {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn each_decoration_inks_a_tag_of_its_own() {
        // Every primitive has to change the page it is asked to decorate: a frame, its dashes,
        // the corner marks, the black band and the four icons. And none of them may move the page
        // off 112 × 240, since that is what the head can lay down.
        let blank = Label::new().finish();
        let decorated = [
            ("frame", Label::new().frame(4, 2)),
            ("dashed frame", Label::new().dashed_frame(4, 4)),
            ("double frame", Label::new().double_frame(0, 2, 1)),
            ("perforated", Label::new().perforated(0, 3)),
            ("tear line", Label::new().tear_line(70)),
            ("hole", Label::new().hole(3)),
            ("corner marks", Label::new().corner_marks(10)),
            ("hazard", Label::new().hazard(0, 2)),
            ("corner ornaments", Label::new().corner_ornaments(0, 10)),
            ("oval", Label::new().oval(6)),
            ("arrow", Label::new().arrow(56)),
            ("band", Label::new().band("FRAGILE", 0)),
            ("star", Label::new().icon(Icon::Star)),
            ("heart", Label::new().icon(Icon::Heart)),
            ("leaf", Label::new().icon(Icon::Leaf)),
            ("snowflake", Label::new().icon(Icon::Snowflake)),
        ];
        let mut seen: Vec<(&str, Bitmap)> = Vec::new();
        for (name, label) in decorated {
            let b = label.finish();
            assert_eq!((b.width, b.height), (LABEL_WIDTH, LABEL_HEIGHT), "{name}: off the label");
            assert_ne!(b.data, blank.data, "{name}: drew nothing");
            // Fifteen dots is the floor so that each shape really is a shape; a punched hole is the
            // smallest of them, a ring of about twenty dots round.
            assert!(ink_in(&b, 0, 0, LABEL_WIDTH - 1, LABEL_HEIGHT - 1) > 15, "{name}: barely any ink");
            assert!(seen.iter().all(|(_, s)| s.data != b.data), "{name}: looks exactly like an earlier decoration");
            seen.push((name, b));
        }
    }

    /// `finish` maps a design dot (`x`, `y`) to the print dot (`LABEL_PAGE_H - 1 - y`, `x`): the
    /// tests below read the shape on the design page back through that turn.
    fn printed(design_x: usize, design_y: usize) -> (usize, usize) {
        (LABEL_PAGE_H - 1 - design_y, design_x)
    }

    #[test]
    fn a_stamp_is_perforated_all_the_way_round() {
        let page = Label::new().perforated(0, 3).finish();
        // A two-dot mark every three dots on design row 0, biting one dot deeper: on the print that
        // is the two last columns, inked where the marks are and blank between them.
        let (outer, inner) = (printed(0, 0).0, printed(0, 1).0);
        assert!(page.get(outer, 120) && page.get(inner, 120), "no perforation on the top edge");
        assert!(!page.get(printed(0, 2).0, 120), "the bite of a perforation is two dots deep, not three");
        // The marks repeat every three dots along the edge: a dot one away from a multiple of three
        // is inked by the mark before it, the dot in between is paper.
        assert!(page.get(outer, 121) && !page.get(outer, 122), "the marks are not spaced by the step");
        // And the same all the way round: a mark near the far end of the top edge, and on the two
        // short edges. (The very corners are cut away by the rounded mask, so the marks are read
        // just inside them.)
        assert!(page.get(printed(120, 0).0, 222) && !page.get(printed(120, 0).0, 224), "the perforation runs to the end of the top edge");
        assert!(page.get(printed(0, 60).0, 0), "no perforation on the left edge");
        assert!(page.get(printed(239, 60).0, 239), "no perforation on the right edge");
        assert!(page.get(printed(120, 111).0, 120) && page.get(printed(120, 110).0, 120), "the bottom edge is two dots deep");
    }

    #[test]
    fn a_double_frame_is_two_frames_with_paper_between_them() {
        let page = Label::new().double_frame(0, 2, 1).finish();
        // Outer pen on design row 0, inner pen on row 3: paper on rows 1, 2 and 4.
        for (row, what) in [(0usize, "outer"), (3, "inner")] {
            let (x, _) = printed(120, row);
            assert!(page.get(x, 120), "no {what} frame on design row {row}");
        }
        for row in [1usize, 2, 4] {
            let (x, _) = printed(120, row);
            assert!(!page.get(x, 120), "design row {row} should be the paper between the two frames");
        }
        // Both pens run the length of every edge, not only the near one. The last twelve dots are
        // cut away by the rounded corner, so the pens are read just inside it.
        let (outer, inner) = (printed(120, 0), printed(120, 111));
        assert!(page.get(outer.0, 200) && page.get(inner.0, 200), "the frames stop before the far edge");
        assert!(page.get(printed(0, 60).0, 0) && page.get(printed(239, 60).0, 239), "the short edges are framed too");
    }

    #[test]
    fn a_tear_line_is_a_dotted_row_across_the_tag() {
        let page = Label::new().tear_line(70).finish();
        // Design row 70 becomes one print column; the dashes are three dots on, three off along it.
        let (col, _) = printed(0, 70);
        assert!(page.get(col, 120), "no tear line at design row 70");
        assert!((0..6).any(|y| page.get(col, y)) && (0..6).any(|y| !page.get(col, y)), "the tear line is solid, not dotted");
        // One dot deep, and nowhere else: the rows on each side stay clear.
        assert!(!page.get(printed(0, 69).0, 120) && !page.get(printed(0, 71).0, 120), "the tear line is thicker than a fold");
        // Asked for a row off the page, it draws nothing rather than panicking.
        let page = Label::new().tear_line(LABEL_PAGE_H + 5).finish();
        assert_eq!((page.width, page.height), (LABEL_WIDTH, LABEL_HEIGHT));
    }

    #[test]
    fn a_hole_is_a_ring_at_the_top_of_the_tag() {
        let page = Label::new().hole(3).finish();
        // Centred, four dots down on the design page, radius 3: the print dot at the centre is
        // paper (the hole), the ring around it is ink, and nothing else is drawn.
        let (cx, cy) = printed(LABEL_PAGE_W / 2, 4);
        assert!(!page.get(cx, cy), "the middle of the hole is not empty");
        assert!(page.get(cx, cy - 3) && page.get(cx, cy + 3), "the ring is missing");
        assert!(page.get(cx - 3, cy) && page.get(cx + 3, cy), "the ring is not round");
        assert_eq!(ink_in(&page, 0, 0, LABEL_WIDTH - 1, LABEL_HEIGHT - 1), ink_in(&page, cx - 4, cy - 4, cx + 4, cy + 4), "the hole drew something off the top");
        // A radius wider than the tag draws nothing rather than a blob across it.
        let b = Label::new().hole(LABEL_PAGE_H).finish();
        assert_eq!(b.data, Label::new().finish().data, "an impossible hole drew something");
    }

    #[test]
    fn a_frame_goes_all_the_way_round_the_tag() {
        // `frame(4, 2)` on the design page: rows 4–5 and 106–107 across, columns 4–5 and 234–235
        // down. A quarter turn later, the design's rows are the print's columns and the other way
        // round, so the frame is a frame on the paper too — the 240 dots of the page are the
        // 240 rows down the paper.
        let page = Label::new().frame(4, 2).finish();
        for (x, y, what) in [(107, 120, "top"), (4, 120, "bottom"), (60, 4, "left"), (60, 235, "right")] {
            assert!(page.get(x, y), "{what} edge of the frame is missing at ({x}, {y})");
        }
        assert!(!page.get(60, 120), "the middle of the tag is left blank");
    }

    #[test]
    fn a_dashed_frame_leaves_paper_between_its_dashes() {
        let solid = Label::new().frame(4, 2).finish();
        let dashed = Label::new().dashed_frame(4, 4).finish();
        // Same frame, half the ink: the dashes really are gaps.
        let (a, b) = (ink_in(&solid, 0, 0, LABEL_WIDTH - 1, LABEL_HEIGHT - 1), ink_in(&dashed, 0, 0, LABEL_WIDTH - 1, LABEL_HEIGHT - 1));
        assert!(b * 2 < a, "a dashed frame ({b}) should ink less than half a solid one ({a})");
        assert!(b > 40, "and still draw a frame");
        // The dashes reach every side, not just the top.
        for (cx, cy) in [(107, 120), (4, 120), (60, 4), (60, 235)] {
            assert!(ink_in(&dashed, cx - 1, cy - 1, cx + 1, cy + 1) > 0, "no dash near ({cx}, {cy})");
        }
    }

    #[test]
    fn a_band_is_black_with_white_letters() {
        // A band is a black strip with its text knocked out: it has to cover the tag's full width
        // and leave white dots where the glyphs are. On the print it runs down the paper, because
        // the whole design is turned a quarter turn.
        let page = Label::new().band("FRAGILE", 0).finish();
        // Its height is 20 px + 2 dots of margin on each side, so ~24 design rows, centred: print
        // columns 44..67. Check the middle of that strip over the paper's length.
        let strip = ink_in(&page, 50, 30, 61, LABEL_HEIGHT - 31);
        let full = (12 * (LABEL_HEIGHT - 60)) as u32;
        assert!(strip > full / 2, "the band is mostly ink ({strip} of {full})");
        assert!(strip < full, "the letters are knocked out of it ({strip} of {full})");
        // And the paper beside the band stays blank.
        assert_eq!(ink_in(&page, 80, 30, 100, LABEL_HEIGHT - 31), 0, "the band is a strip, not a wash");
    }

    #[test]
    fn the_corner_marks_sit_in_the_four_corners() {
        let page = Label::new().corner_marks(10).finish();
        // A bracket sits `MARK_INSET` dots in from each corner of the design page, so the rounded
        // cut cannot eat it: read back through the quarter turn, that is a corner of the print.
        for (dx, dy) in [
            (MARK_INSET, MARK_INSET),
            (LABEL_PAGE_W - 1 - MARK_INSET, MARK_INSET),
            (MARK_INSET, LABEL_PAGE_H - 1 - MARK_INSET),
            (LABEL_PAGE_W - 1 - MARK_INSET, LABEL_PAGE_H - 1 - MARK_INSET),
        ] {
            let (x, y) = printed(dx, dy);
            let (x0, y0) = (x.saturating_sub(MARK_LEN), y.saturating_sub(MARK_LEN));
            assert!(ink_in(&page, x0, y0, x + MARK_LEN, y + MARK_LEN) > 20, "no mark near ({x}, {y})");
        }
        // They are brackets, not a frame: the middle of each edge stays blank.
        assert_eq!(ink_in(&page, 40, 0, LABEL_WIDTH - 41, 3), 0);
        assert_eq!(ink_in(&page, 40, LABEL_HEIGHT - 4, LABEL_WIDTH - 41, LABEL_HEIGHT - 1), 0);
    }

    #[test]
    fn a_hazard_border_is_striped_all_the_way_round() {
        let page = Label::new().hazard(0, 2).finish();
        // The band is two dots deep on each edge of the design page, i.e. on each edge of the
        // print too (a quarter turn keeps the four edges, it only swaps rows for columns). The
        // corners are rounded off, so the band is read away from them.
        let (w, h) = (LABEL_WIDTH, LABEL_HEIGHT);
        let edges = [("top", 30usize, 0usize, w - 31, 1usize), ("bottom", 30, h - 2, w - 31, h - 1), ("left", 0, 30, 1, h - 31), ("right", w - 2, 30, w - 1, h - 31)];
        for (what, x0, y0, x1, y1) in edges {
            let total = ((x1 - x0 + 1) * (y1 - y0 + 1)) as u32;
            let inked = ink_in(&page, x0, y0, x1, y1);
            assert!(inked > 0, "no hazard on the {what} edge");
            assert!(inked < total, "the {what} edge is a solid frame, not stripes");
        }
        // And the stripes are a border only: the paper inside it stays blank.
        assert_eq!(ink_in(&page, 2, 2, w - 3, h - 3), 0, "the hazard band is deeper than two dots");
    }

    #[test]
    fn corner_ornaments_are_two_brackets_in_each_corner() {
        let ornate = Label::new().corner_ornaments(0, 10).finish();
        let (w, h) = (LABEL_WIDTH, LABEL_HEIGHT);
        for (x0, y0) in [(0, 0), (w - 16, 0), (0, h - 16), (w - 16, h - 16)] {
            assert!(ink_in(&ornate, x0, y0, x0 + 15, y0 + 15) > 20, "no ornament at ({x0}, {y0})");
        }
        // A printed row is a design column (`printed`): row 10 crosses the two horizontal pens of
        // each corner bracket, so it meets four runs of ink — two at each end of the tag. The
        // corner marks, one pen each, meet two.
        let runs = |page: &Bitmap, row: usize| {
            let (mut runs, mut was) = (0, false);
            for x in 0..page.width {
                let now = page.get(x, row);
                if now && !was {
                    runs += 1;
                }
                was = now;
            }
            runs
        };
        let marked = Label::new().corner_marks(10).finish();
        assert_eq!(runs(&marked, 10), 2, "a corner mark is one bracket at each end");
        assert_eq!(runs(&ornate, 10), 4, "a corner ornament is two brackets at each end");
        // The inner bracket stops short of the outer one: row 5 crosses the outer pen only.
        assert_eq!(runs(&ornate, 5), 2, "the two brackets are the same length");
        // They are brackets, not a frame: the middle of each edge stays blank.
        assert_eq!(ink_in(&ornate, 40, 0, w - 41, 2), 0);
        assert_eq!(ink_in(&ornate, 40, h - 3, w - 41, h - 1), 0);
    }

    #[test]
    fn an_oval_is_a_closed_ring_a_safety_margin_in() {
        let page = Label::new().oval(SAFETY_MARGIN).finish();
        // The ring crosses the middle of the four sides on the design page: read back through the
        // quarter turn, that is the four sides of the print too. The middle of the tag is paper.
        for (dx, dy, what) in [
            (inset_x(), LABEL_PAGE_H / 2, "left"),
            (LABEL_PAGE_W - 1 - inset_x(), LABEL_PAGE_H / 2, "right"),
            (LABEL_PAGE_W / 2, SAFETY_MARGIN, "top"),
            (LABEL_PAGE_W / 2, LABEL_PAGE_H - 1 - SAFETY_MARGIN, "bottom"),
        ] {
            let (x, y) = printed(dx, dy);
            assert!(page.get(x, y), "the {what} of the oval is missing at ({x}, {y})");
        }
        assert!(!page.get(printed(LABEL_PAGE_W / 2, LABEL_PAGE_H / 2).0, printed(LABEL_PAGE_W / 2, LABEL_PAGE_H / 2).1), "the oval is a ring, not a wash");
        // And the ring stays off the edge: the rounded mask and the head's margin eat the
        // outermost dots, so a frame drawn on the edge would be cut in half.
        let (x0, y0, x1, y1) = draw::ink_box(&page).expect("the oval drew nothing");
        assert!(x0 >= 5 && y0 >= 5 && x1 + 5 < LABEL_WIDTH && y1 + 5 < LABEL_HEIGHT, "the oval reaches the edge: {x0},{y0}..{x1},{y1}");
    }

    /// The pen of the oval crosses the horizontal middle of the design page a few dots in from
    /// the edge: the safety margin over the first ink of the ring is not exact after the turn, so
    /// the test only needs the middle dot of the pen.
    fn inset_x() -> usize {
        SAFETY_MARGIN + FRAME_THICK / 2
    }

    #[test]
    fn an_arrow_points_right_with_a_filled_head() {
        let y = 56;
        let page = Label::new().arrow(y).finish();
        // The shaft runs along the design row, so on the print it is the column that row becomes:
        // inked from one margin to the other, kept off both ends.
        let (col, _) = printed(0, y + ARROW_THICK / 2);
        assert!(page.get(col, SAFETY_MARGIN + 2), "no shaft near the left end");
        assert!(page.get(col, LABEL_HEIGHT - 1 - SAFETY_MARGIN - ARROW_HEAD - 1), "no shaft near the head");
        // The head is solid: near the tip the arrow inks several columns at once, where the shaft
        // inks one (two design rows).
        let head = (LABEL_HEIGHT - 1 - SAFETY_MARGIN - ARROW_HEAD..=LABEL_HEIGHT - 1 - SAFETY_MARGIN)
            .flat_map(|row| (0..LABEL_WIDTH).map(move |x| (x, row)))
            .filter(|&(x, row)| page.get(x, row))
            .count();
        let shaft = (SAFETY_MARGIN + 2..SAFETY_MARGIN + ARROW_HEAD)
            .flat_map(|row| (0..LABEL_WIDTH).map(move |x| (x, row)))
            .filter(|&(x, row)| page.get(x, row))
            .count();
        assert!(head > shaft, "the head ({head}) is not wider than the shaft ({shaft})");
        // Asked for a row that leaves no room for the head, it draws nothing rather than a half
        // arrow off the page.
        let clipped = Label::new().arrow(2).finish();
        assert_eq!(clipped.data, Label::new().finish().data, "an impossible arrow drew something");
    }

    #[test]
    fn the_text_keeps_its_room_between_the_decorations() {
        // A frame is drawn over the stack, so it must not swallow the text: the lines of a tag
        // with a frame still show inside it, and the frame does not move the stack.
        let plain = Label::new().line("MILK").line("2026-11").finish();
        let framed = Label::new().frame(4, 2).line("MILK").line("2026-11").finish();
        // The frame only adds ink; nothing of the text moved or was covered.
        assert!(ink_in(&plain, 20, 20, LABEL_WIDTH - 21, LABEL_HEIGHT - 21) > 0, "the sample text draws something");
        for y in 0..LABEL_HEIGHT {
            for x in 0..LABEL_WIDTH {
                if plain.get(x, y) {
                    assert!(framed.get(x, y), "the frame covered a dot of text at ({x}, {y})");
                }
            }
        }
    }
}
