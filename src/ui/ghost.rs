//! The ghost: the empty state's speech bubbles, and the face that floats round a ticket.

use rune::tok::type_;
use rune::{Color, Drag, El, Phase, Tx, col, el, memo, row, text};

use crate::app::App;
use crate::style;
use crate::voice;

use super::{MACHINE_W, STAGE_PAD};


/// The ghost's bubble above the slit, and the narrower one that stands beside the printer.
const GHOST_W: f32 = 340.0;
const GHOST_SIDE_W: f32 = 260.0;
/// The gap between the printer's case and the bubble beside it, and how far the bubble is
/// lifted off the floor (so its tail points at the case, not at the desk).
const GHOST_SIDE_GAP: f32 = 16.0;
const GHOST_SIDE_LIFT: f32 = 64.0;
/// The room the stage's inside needs to stand the bubble beside the printer without moving it:
/// the machine, both sides, and a last gap so the bubble never touches the stage's edge.
pub(crate) const GHOST_SIDE_MIN_W: f32 = MACHINE_W + 2.0 * (GHOST_SIDE_W + GHOST_SIDE_GAP) + GHOST_SIDE_GAP;

/// The ghost that floats round a ticket: a comic bubble over the paper face, one column. The
/// bubble is cream with a dark, round outline, a little tilted, and a tail that grows out of its
/// bottom edge at the face. Its size comes from its own words (measured in the label face), so the
/// talk can never be cut off: wrapped at `GHOST_TEXT_W`, at most `GHOST_TEXT_LINES` lines, then
/// shortened with an ellipsis. The column the placement keeps off the ticket is the bubble and
/// the face, `GHOST_TAIL_GAP` apart.
pub(crate) const GHOST_TEXT_W: f32 = 150.0;
const GHOST_TEXT_MIN_W: f32 = 84.0;
pub(crate) const GHOST_TEXT_LINES: usize = 3;
/// The room the card keeps round its talk.
pub(crate) const GHOST_PAD_X: f32 = 18.0;
pub(crate) const GHOST_PAD_Y: f32 = 12.0;
const GHOST_BUBBLE_MIN_W: f32 = 96.0;
const GHOST_BUBBLE_RADIUS: f32 = 18.0;
/// The card leans a hair, the way a bubble stuck on a page does.
const GHOST_TILT: f32 = -0.035;
/// How far the eyes slide toward the hand while a drag leans the column: at the limit, about half
/// a pupil. Small on purpose: it is a glance, not a swivel.
const GHOST_SWING_GAZE: f32 = 3.0;
pub(crate) const GHOST_BODY_W: f32 = 100.0;
pub(crate) const GHOST_BODY_H: f32 = 88.0;
/// Between the card's bottom edge and the face: room for the tail's point, not touching.
pub(crate) const GHOST_TAIL_GAP: f32 = 14.0;
/// The tail: a little square stood on a corner, half under the card.
const GHOST_TAIL: f32 = 14.0;
/// Clearance between the ghost and the paper, and between it and the stage's edge.
pub(crate) const GHOST_GAP: f32 = 12.0;
pub(crate) const GHOST_EDGE: f32 = 8.0;
/// How far the column's foot floats above the stage's floor when it keeps the case company.
const GHOST_LIFT: f32 = 48.0;

/// The ghost's face: a torn scrap of receipt paper, with ink-dot eyes that follow the pointer.
fn ghost_face(mood: voice::Mood, gaze: (f32, f32)) -> El {
    let paper = style::paper();
    let ink = style::ghost_face_ink();
    let dot = |w: f32, h: f32| el().size(w, h).radius(h / 2.0).fill(ink);
    // An outlined eye with a pupil that slides toward the pointer, never past the rim.
    let eye = |size: f32| {
        let pupil = (size * 0.45).max(4.0);
        let room = size - pupil;
        let dx = gaze.0 * (room / 2.0 - 0.8);
        let dy = gaze.1 * (room / 2.0 - 0.8);
        el()
            .size(size, size)
            .radius(size / 2.0)
            .fill(paper)
            .border(1.5, ink)
            .child(el().size(pupil, pupil).radius(pupil / 2.0).fill(ink).absolute(room / 2.0 + dx, room / 2.0 + dy))
    };
    let eyes = match mood {
        voice::Mood::Asleep => row().gap(18.0).child(dot(12.0, 2.0)).child(dot(12.0, 2.0)),
        voice::Mood::Curious => row().gap(14.0).child(eye(13.0)).child(eye(9.0)),
        voice::Mood::Happy => row().gap(20.0).child(eye(12.0)).child(eye(12.0)),
    };
    // The mouth is the receipt's barcode: bars of different widths, hung along a curve so the
    // row reads as a smile (happy), a small "o" (curious) or a flat line (asleep).
    let bar_row = |widths: &[f32], drops: &[f32], h: f32| {
        widths.iter().zip(drops).fold(row().gap(1.5).h(h + 6.0), |r, (w, dy)| r.child(el().w(*w).h(h).fill(ink).offset(0.0, *dy)))
    };
    let mouth = match mood {
        voice::Mood::Happy => bar_row(
            &[2.0, 3.0, 1.5, 2.5, 2.0, 3.5, 1.5, 2.5, 2.0, 3.0, 1.5, 2.0],
            &[0.0, 0.5, 1.5, 2.5, 3.5, 4.0, 4.0, 3.5, 2.5, 1.5, 0.5, 0.0],
            7.0,
        ),
        voice::Mood::Curious => bar_row(&[2.0, 3.0, 1.5, 2.5, 2.0], &[0.0, 0.0, 0.0, 0.0, 0.0], 4.0),
        voice::Mood::Asleep => bar_row(&[2.0, 3.0, 1.5, 2.5, 2.0, 3.0, 1.5, 2.0], &[2.0; 8], 2.0),
    };
    // The torn top edge: uneven teeth (turned squares), half hidden behind the strip.
    let tears = [(11.0, 0.80), (8.0, 0.68), (12.0, 0.86), (9.0, 0.73), (10.0, 0.82), (7.0, 0.66), (11.0, 0.78), (9.0, 0.72), (10.0, 0.84)];
    let teeth = tears.iter().fold(row().gap(0.5), |r, (size, angle)| r.child(el().size(*size, *size).radius(1.5).fill(paper).rotate(*angle)));
    // The face lifts off the stage like the comic bubble does. Its paper is a torn stack, so the
    // shadow sits on the strip rather than the column: a column's shadow is one rectangle, and its
    // straight edges would draw across the teeth. Offset as deep as the blur, so none of it climbs
    // over the strip's top edge: the torn edges cast nothing, the straight sides and the foot do.
    let shade = Color::BLACK.alpha(0.30);
    let strip = col().items_center().gap(8.0).px(26.0).py(14.0).radius(0.0).fill(paper).shadow(3.0, 3.0, shade).child(eyes).child(mouth);
    // The same tear along the bottom, a little different so the two edges do not mirror.
    let teeth_bottom = tears.iter().rev().fold(row().gap(0.5), |r, (size, angle)| r.child(el().size(*size, *size).radius(1.5).fill(paper).rotate(*angle)));
    let face = col().items_center().child(teeth).child(strip.offset(0.0, -6.0)).child(teeth_bottom.offset(0.0, -12.0));
    if mood == voice::Mood::Asleep {
        row().gap(8.0).center_y().child(face).child(text("z Z".to_string()).font(type_::LABEL).color(Color::WHITE.alpha(0.4)))
    } else {
        face
    }
}

/// The empty state: the printer talks. A speech bubble over the slit with a little paper face and
/// a line that changes with the tab, bobbing gently (when effects are on). The real ticket takes
/// its place as soon as there is something to print.
pub(crate) fn ghost_paper(s: &App, gaze: (f32, f32)) -> El {
    // A picture held over the preview: the stage says "Let go to preview" itself, so the bubble steps aside.
    if s.over_stage && s.drag.as_ref().is_some_and(|d| d.travel >= crate::app::DRAG_MIN) {
        return col();
    }
    // The bubble's tail points down at the slit.
    let tail = el().w(14.0).h(14.0).radius(3.0).fill(glass(s.error.is_some())).rotate(0.785).offset(0.0, -9.0);
    col().items_center().child(ghost_bubble(s, gaze, GHOST_W)).child(tail)
}

/// The empty state beside the printer, used when the stage is wide enough to hold both: the bubble
/// stands to the right of the case, its tail pointing left at it, so the printer keeps the room its
/// ticket will need (it must not move when a ticket appears).
pub(crate) fn ghost_beside(s: &App, gaze: (f32, f32)) -> El {
    if s.over_stage && s.drag.as_ref().is_some_and(|d| d.travel >= crate::app::DRAG_MIN) {
        return col();
    }
    let stage_w = memo::layout_size("stage-frame").map_or(0.0, |r| r[0]);
    let left = (stage_w - 2.0 * STAGE_PAD) / 2.0 + MACHINE_W / 2.0 + GHOST_SIDE_GAP;
    // The tail is the bubble's left edge, tucked into its border.
    let tail = el().w(14.0).h(14.0).radius(3.0).fill(glass(s.error.is_some())).rotate(0.785).offset(6.0, 0.0);
    col()
        .pin(Some(left), None, None, Some(GHOST_SIDE_LIFT))
        .child(row().center_y().child(tail).child(ghost_bubble(s, gaze, GHOST_SIDE_W)))
}

/// The bubble itself: the face, a line of talk, and the tap that changes it. `width` lets the empty
/// state stand either above the slit (wide) or beside the printer (narrow). While an error is up the
/// bubble says it whole, at once, and takes a quieter alarm tint: warmer glass, a warmer edge, no
/// red flash. A press then puts the error away instead of asking for another joke.
fn ghost_bubble(s: &App, gaze: (f32, f32), width: f32) -> El {
    let alarm = s.error.is_some();
    let (line, typing) = bubble_line(s);
    let accessible = format!("Printer assistant: {line}");
    let line = if typing { format!("{line}▌") } else { line };
    col()
        .label(accessible)
        .items_center()
        .gap(8.0)
        .px(30.0)
        .py(16.0)
        .radius(20.0)
        .fill(glass(alarm))
        .border(1.0, glass_edge(alarm))
        .w(width)
        .child(ghost_face(s.ghost_mood(), gaze).key("ghost-face"))
        .child(
            col()
                .min_h(44.0)
                .center()
                .child(text(line).font(type_::BODY).color(if alarm { style::ghost_alarm_text().alpha(0.92) } else { style::paper().alpha(0.85) }).wrap().max_w(width - 50.0)),
        )
        .on_press(|s: &mut App| bubble_press(s))
}

/// What the bubble says, and whether it types itself out: an error is said whole at once (the ghost
/// never keeps a joke while the banner explains), the ghost's own line prints out as usual.
fn bubble_line(s: &App) -> (String, bool) {
    match &s.error {
        Some(error) => (voice::error_talk(error).to_string(), false),
        None => s.ghost_line_shown(),
    }
}

/// A press on a bubble: with an error up it puts the error away (`App` has no clearing method, its
/// fields are public), so TK has said the short reason and the banner goes with it. Without one it
/// asks for another line and another spot, as before.
fn bubble_press(s: &mut App) {
    if s.error.is_some() {
        s.error = None;
        s.error_at = None;
        s.touch();
    } else {
        s.ghost_poke();
    }
}

/// The bubble's glass: a faint white pane, so it reads as frosted glass over the stage. While an
/// error is up, a quiet warm wash instead: enough to read as an alarm, never a red flash.
fn glass(alarm: bool) -> Color {
    if alarm { style::amber().alpha(0.15) } else { Color::WHITE.alpha(0.09) }
}

/// The bubble's edge: the same warm tint one step stronger while an error is up.
fn glass_edge(alarm: bool) -> Color {
    if alarm { style::amber().alpha(0.45) } else { Color::WHITE.alpha(0.16) }
}

/// What the floating ghost says, fitted to its comic bubble: the line as far as it has typed
/// out (with the cursor), wrapped at `GHOST_TEXT_W`, cut short with an ellipsis past
/// `GHOST_TEXT_LINES` lines, and the size of the card that holds it. The card is sized from the
/// measured text, so no word is ever clipped by it.
pub(crate) struct Talk {
    pub(crate) text: String,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

impl Talk {
    /// `max_w` is the widest the talk may run: the room the stage leaves beside the paper, up to
    /// `GHOST_TEXT_W`. A narrow window gets a taller card rather than a clipped or missing one.
    pub(crate) fn new(line: &str, typing: bool, max_w: f32) -> Talk {
        let style = type_::LABEL;
        let max_w = max_w.clamp(GHOST_TEXT_MIN_W, GHOST_TEXT_W);
        let shown = if typing { format!("{line}▌") } else { line.to_string() };
        // Three lines of this face, plus a point: the height the fitted talk may take.
        let line_h = rune::text::measure("Hg", &[], style, None).1;
        let text = ghost_fit(&shown, max_w, line_h * GHOST_TEXT_LINES as f32 + 1.0);
        let (tw, th) = rune::text::measure(&text, &[], style, Some(max_w));
        Talk {
            w: (tw + 2.0 * GHOST_PAD_X + 1.0).clamp(GHOST_BUBBLE_MIN_W, max_w + 2.0 * GHOST_PAD_X + 1.0).ceil(),
            h: (th + 2.0 * GHOST_PAD_Y).ceil() + 2.0,
            text,
        }
    }
}

/// `line` wrapped at `max_w` and cut to `room_h`, with an ellipsis where the words stop: whole
/// words only, and never more than the room allows. A line that fits comes back untouched.
fn ghost_fit(line: &str, max_w: f32, room_h: f32) -> String {
    let fits = |t: &str| rune::text::measure(t, &[], type_::LABEL, Some(max_w)).1 <= room_h;
    if fits(line) {
        return line.to_string();
    }
    // Cut the kept words in halves rather than one at a time: the measure is cached, but a long
    // line still costs a handful of layouts every time it changes.
    let chars: Vec<char> = line.chars().collect();
    let cut = |n: usize| {
        let mut kept: String = chars[..n].iter().collect();
        // Do not leave half a word behind: back to the last space, unless that leaves nothing.
        if let Some(space) = kept.rfind(' ') {
            if !kept[..space].trim().is_empty() {
                kept.truncate(space);
            }
        }
        format!("{}…", kept.trim_end())
    };
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(&cut(mid)) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    cut(lo)
}

/// The comic bubble the floating ghost talks through: cream paper, a round dark outline, a slight
/// lean and a tail that grows out of the card's bottom edge at the face. With an error up, the paper
/// goes a shade warmer and the ink warmer with it: the same card, a quieter alarm.
fn ghost_comic(talk: &Talk, alarm: bool, accessible: &str) -> El {
    let paper = if alarm { style::ghost_alarm_paper() } else { style::paper() };
    let ink = if alarm { style::ghost_alarm_ink() } else { style::ghost_ink() };
    let (w, h) = (talk.w, talk.h);
    // The tail goes down first, so the card's fill hides the half it overlaps; the mask then rubs
    // out the stretch of outline the tail opens, and the join reads as one shape rather than a
    // diamond stuck on a card.
    let tail = el()
        .absolute((w - GHOST_TAIL) / 2.0, h - GHOST_TAIL + 4.0)
        .size(GHOST_TAIL, GHOST_TAIL)
        .radius(2.0)
        .fill(paper)
        .border(2.0, ink)
        .rotate(std::f32::consts::FRAC_PI_4);
    let mask = el().absolute((w - 24.0) / 2.0, h - 4.0).size(24.0, 5.0).fill(paper);
    col()
        .label(format!("Printer assistant: {accessible}"))
        .w(w)
        .h(h)
        .rotate(GHOST_TILT)
        .child(tail)
        .child(
            col()
                .absolute(0.0, 0.0)
                .w(w)
                .h(h)
                .px(GHOST_PAD_X)
                .py(GHOST_PAD_Y)
                .radius(GHOST_BUBBLE_RADIUS)
                .fill(paper)
                .border(2.0, ink)
                .shadow(2.0, 10.0, Color::BLACK.alpha(0.35))
                .justify_center()
                .child(text(talk.text.clone()).font(type_::LABEL).color(ink).wrap()),
        )
        .child(mask)
        .on_press(|s: &mut App| bubble_press(s))
}

/// TK's room: the window below the top bar, with the Print key's rectangle cut out of it. In
/// window points — the same points `view` reads from the layouts and the drag reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Room {
    /// The room's rectangle `(x, y, w, h)`: the window, the top bar's height taken off the top.
    pub rect: (f32, f32, f32, f32),
    /// Where the Print key stands in the same points, or `None` while the stage draws no key
    /// over the scene (the label stage builds its own pair in the flow, where TK never floats).
    pub print: Option<(f32, f32, f32, f32)>,
}

impl Room {
    /// The column's top-left corner (`at`, with `stack` its size), pulled back inside the room
    /// and off the Print key. A spot already inside and clear — on the stage, right of it,
    /// below it — comes back unchanged; one above the top bar, past a window edge or over the
    /// key comes back in, off the key along whichever side of it clears soonest. Pure: `paper`
    /// feeds it the rects `view` read from the layouts, the test feeds it numbers.
    pub(crate) fn clamp(self, at: (f32, f32), stack: (f32, f32)) -> (f32, f32) {
        let base = self.inside(at, stack);
        let Some(key) = self.print else { return base; };
        if !covers(base, stack, key) {
            return base;
        }
        // Over the key: step off along its four sides; the shortest step that lands clear of it
        // and still inside the room wins. The key never stands at a room's edge, so one does.
        let (x, y) = base;
        let (kx, ky, kw, kh) = key;
        let steps = [
            (kx - stack.0 - x, 0.0),
            (kx + kw - x, 0.0),
            (0.0, ky - stack.1 - y),
            (0.0, ky + kh - y),
        ];
        let mut best: Option<((f32, f32), f32)> = None;
        for (dx, dy) in steps {
            let step = self.inside((x + dx, y + dy), stack);
            if covers(step, stack, key) {
                continue;
            }
            let cost = dx.abs() + dy.abs();
            if best.map_or(true, |(_, kept)| cost < kept) {
                best = Some((step, cost));
            }
        }
        best.map_or(base, |(step, _)| step)
    }

    /// The column inside the room's edges alone, `GHOST_EDGE` to spare: the room's points with
    /// its own top-left at the origin, so the clamp never sees where the room sits in the window.
    fn inside(self, at: (f32, f32), stack: (f32, f32)) -> (f32, f32) {
        let (rx, ry, rw, rh) = self.rect;
        let (x, y) = inside_stage((at.0 - rx, at.1 - ry), (rw, rh), stack);
        (x + rx, y + ry)
    }
}

/// The bob and tilt at ghost-clock time `t` (points, radians): the face lifts a few points and
/// leans a hair so it reads as flying. Pure, so the phase can be tested without a window. `t` is
/// `App::ghost_clock_t` — the app clock accumulated only while effects are on and unpaused
/// (stamped by `App::tick_ghost`) — never the raw clock: after an ambient pause the raw clock
/// has run on by the whole slept span, and bobbing from it would teleport the ghost by up to
/// the bob's full 8-point swing on the wake frame (Perf 317d review).
pub(crate) fn bob_offset(t: f32) -> (f32, f32) {
    ((t * std::f32::consts::TAU / 3.2).sin() * 4.0, (t * std::f32::consts::TAU / 5.3).sin() * 0.02)
}

/// The ghost when a ticket takes the stage: the comic bubble and, under it, the paper face, bobbing
/// a few points and leaning a hair so it reads as flying. Off, the effects switch leaves it still;
/// the eyes keep following the pointer either way. A press on the bubble asks for another line and
/// another spot; the face is grabbed and dragged (see `ghost_grab` in `app`). `room` is TK's
/// window room, so the drag closure knows the bounds without a layout lookup at event time.
pub(crate) fn ghost_flying(
    s: &App,
    gaze: (f32, f32),
    talk: Option<&Talk>,
    at: (f32, f32),
    room: Room,
    stack: (f32, f32),
) -> El {
    let (bob, tilt) = if s.fx_on { bob_offset(s.ghost_clock_t as f32) } else { (0.0, 0.0) };
    // The lean a drag gives the column: it trails the hand, and `tick_ghost_swing` fades it once
    // the hand lets go. The eyes look the way the drag goes, which is the lean's other way round.
    let swing = s.ghost_swing;
    let gaze = ((gaze.0 - swing * GHOST_SWING_GAZE).clamp(-1.0, 1.0), gaze.1);
    // The hand that grabs the face: the press notes where the column stands, and every move puts
    // it back there plus the pointer's travel since the press. That travel is `d.dx`/`d.dy`, in
    // window points: the column's own `d.x`/`d.y` follows the ghost as it moves, so the pointer
    // sits at the same spot of it and a position read from there would never change.
    // `room` is TK's window room, captured at build time: `memo::layout` cannot be read from an
    // event (it answers only inside a view build, so it is `None` and swallows the move).
    let face = col()
        .key("ghost-drag-face")
        .label("Move printer assistant")
        .w(GHOST_BODY_W)
        .h(GHOST_BODY_H)
        .center()
        .child(ghost_face(s.ghost_mood(), gaze).key("ghost-face").rotate(tilt))
        .cursor(rune::Cursor::Grab)
        .on_drag(move |s: &mut App, d: &mut Drag, _: &mut Tx| match d.phase {
            Phase::Down => s.ghost_grab(at),
            Phase::Move => {
                if let Some(from) = s.ghost_drag {
                    s.ghost_drag_to(dragged_to(from, (d.dx, d.dy), room, stack));
                }
            }
            Phase::Up => s.ghost_release(),
        });
    let mut stack_el = col().key("ghost-stack").w(stack.0).h(stack.1).items_center().justify_end().offset(0.0, bob);
    if swing != 0.0 {
        // Pivot at the middle of the face at the foot of the column, so the bubble sways above a
        // face that keeps the spot `ghost_place` chose. A swing of zero adds nothing at all: the
        // still ghost is drawn exactly as before.
        let pivot = ((stack.1 - GHOST_BODY_H / 2.0) / stack.1.max(1.0)).clamp(0.0, 1.0);
        stack_el = stack_el.rotate(swing).origin(0.5, pivot);
    }
    // An error takes the bubble at once, in the room the stage gave the talk it had: TK says what
    // went wrong instead of a joke, and the banner below keeps the exact reason. The card is packed
    // to the foot of the column (`justify_end`), so a shorter line cannot lift the face off its spot.
    let alarm = s.error.is_some();
    // The visible line is revealed progressively; its accessible name stays on the whole line.
    let accessible = s.error.as_deref().map_or_else(
        || s.ghost_line().to_string(),
        |error| voice::error_talk(error).to_string(),
    );
    let said = s.error.as_deref().map(|e| error_card(e, talk));
    if let Some(talk) = said.as_ref().or(talk) {
        stack_el = stack_el.gap(GHOST_TAIL_GAP).child(ghost_comic(talk, alarm, &accessible));
    }
    stack_el.child(face)
}

/// The width the stage granted the floating talk: the card it was given, less its padding. With no
/// card at all, the usual limit.
fn granted_w(talk: Option<&Talk>) -> f32 {
    talk.map_or(GHOST_TEXT_W, |t| (t.w - 2.0 * GHOST_PAD_X - 1.0).max(GHOST_TEXT_MIN_W))
}

/// The card an error gets in the floating ghost: the room the stage gave the talk it had, or the
/// bubble's whole width when that card is too narrow for the line. A cut reason is a hidden reason,
/// and `error_talk` never puts an ellipsis in its own lines, so one can only come from `ghost_fit`.
fn error_card(error: &str, talk: Option<&Talk>) -> Talk {
    let line = voice::error_talk(error);
    let roomy = Talk::new(line, false, granted_w(talk));
    if roomy.text.contains('…') { Talk::new(line, false, GHOST_TEXT_W) } else { roomy }
}

/// Where the floating ghost stands: the whole column (bubble and face), the face alone when the
/// bubble has no room, or nothing when neither fits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum GhostPlace {
    Whole((f32, f32)),
    Face((f32, f32)),
    Hidden,
}

/// Where the floating ghost stands in the stage's inside. `spot` is the one it picked; the others
/// are tried in turn, so a narrow stage gets the bubble on its other side rather than clipped by
/// the edge. A spot is first pulled inside the stage (a column that would cross an edge is clamped
/// to it); if that lands it on the ink, the next spot is tried. With no room for the column, only
/// the face is placed; with none for that either, nothing is drawn. `ticket` is the ticket's
/// rectangle and `case_right` the printer's right edge, in the stage's points, from its top-left.
pub(crate) fn ghost_place(spot: u8, inside: (f32, f32), stack: (f32, f32), ticket: (f32, f32, f32, f32), case_right: f32) -> GhostPlace {
    let (w, h) = inside;
    let (tx, ty, tw, th) = ticket;
    let (sw, sh) = stack;
    // Beside the ticket, the face keeps the paper company at the ticket's middle.
    let top = (ty + th / 2.0 - (sh - GHOST_BODY_H / 2.0)).clamp(GHOST_EDGE, (h - sh - GHOST_EDGE).max(GHOST_EDGE));
    let spots = [
        (tx + tw + GHOST_GAP, top),
        (tx - GHOST_GAP - sw, top),
        ((w - sw) / 2.0, ty - GHOST_GAP - sh),
        (case_right + GHOST_GAP, h - GHOST_LIFT - sh),
    ];
    let clamp = |(x, y): (f32, f32)| {
        (
            x.clamp(GHOST_EDGE, (w - sw - GHOST_EDGE).max(GHOST_EDGE)),
            y.clamp(GHOST_EDGE, (h - sh - GHOST_EDGE).max(GHOST_EDGE)),
        )
    };
    for k in 0..spots.len() {
        let at = clamp(spots[(spot as usize + k) % spots.len()]);
        if !covers(at, stack, ticket) {
            return GhostPlace::Whole(at);
        }
    }
    // No room for the bubble anywhere: the face on its own, somewhere clear of the ink.
    let (fw, fh) = (GHOST_BODY_W, GHOST_BODY_H);
    let face_clamp = |(x, y): (f32, f32)| {
        (
            x.clamp(GHOST_EDGE, (w - fw - GHOST_EDGE).max(GHOST_EDGE)),
            y.clamp(GHOST_EDGE, (h - fh - GHOST_EDGE).max(GHOST_EDGE)),
        )
    };
    for k in 0..spots.len() {
        let at = face_clamp(spots[(spot as usize + k) % spots.len()]);
        if !covers(at, (fw, fh), ticket) {
            return GhostPlace::Face(at);
        }
    }
    GhostPlace::Hidden
}

/// Whether the ghost's column (`stack` wide and high, at `(x, y)`) would sit over the ticket.
pub(crate) fn covers((x, y): (f32, f32), (sw, sh): (f32, f32), (tx, ty, tw, th): (f32, f32, f32, f32)) -> bool {
    x < tx + tw && tx < x + sw && y < ty + th && ty < y + sh
}

/// The column pulled back inside the box it is given, `GHOST_EDGE` to spare. The box is the
/// window room now (`Room` shifts the room's own points into it); the stage's own spots are
/// clamped locally, in `ghost_place`.
pub(crate) fn inside_stage((x, y): (f32, f32), (w, h): (f32, f32), (sw, sh): (f32, f32)) -> (f32, f32) {
    (
        x.clamp(GHOST_EDGE, (w - sw - GHOST_EDGE).max(GHOST_EDGE)),
        y.clamp(GHOST_EDGE, (h - sh - GHOST_EDGE).max(GHOST_EDGE)),
    )
}

/// Where the ghost's column goes while the hand holds it: the place it had when the button went
/// down (`from`) plus the pointer's travel since (`travel`, window points), kept in `room` —
/// inside the window below the top bar and off the Print key.
pub(crate) fn dragged_to(from: (f32, f32), travel: (f32, f32), room: Room, ghost: (f32, f32)) -> (f32, f32) {
    room.clamp((from.0 + travel.0, from.1 + travel.1), ghost)
}

#[cfg(test)]
mod tests {
    use super::{GHOST_EDGE, Room, Talk, bob_offset, bubble_line, bubble_press, covers, dragged_to, error_card, granted_w, GHOST_PAD_X, GHOST_TEXT_MIN_W, GHOST_TEXT_W};

    use crate::app::App;
    use crate::voice;

    // The stage's inside as the room TK had before the window room grew around it.
    const STAGE: Room = Room { rect: (0.0, 0.0, 900.0, 600.0), print: None };
    const GHOST: (f32, f32) = (260.0, 300.0);

    #[test]
    fn a_dragged_ghost_follows_the_hand_from_where_it_was_and_stops_at_the_edge() {
        let from = (300.0, 100.0);
        assert_eq!(dragged_to(from, (0.0, 0.0), STAGE, GHOST), from, "a press with no move leaves it where it was");
        assert_eq!(dragged_to(from, (120.0, 40.0), STAGE, GHOST), (420.0, 140.0), "the column takes the pointer's travel");
        // Past the top-left corner: it stops at the stage's edge, not outside it.
        assert_eq!(dragged_to(from, (-500.0, -400.0), STAGE, GHOST), (8.0, 8.0), "the corner holds it in");
        // Past the bottom-right corner: the column's own size is kept clear of the edge.
        let (x, y) = dragged_to(from, (5000.0, 5000.0), STAGE, GHOST);
        assert_eq!((x, y), (900.0 - 260.0 - 8.0, 600.0 - 300.0 - 8.0), "it stops with the column inside the stage");
    }

    #[test]
    fn a_press_a_move_and_a_release_carry_the_ghost_in_the_room_it_was_given() {
        // The path the face's drag closure takes, with the room passed in at build time: no
        // layout lookup at event time, so the move is never silently dropped.
        let mut app = App::default();
        let from = (300.0, 100.0);
        app.ghost_grab(from);
        app.ghost_drag_to(dragged_to(from, (120.0, 40.0), STAGE, GHOST));
        assert_eq!(app.ghost_at, Some((420.0, 140.0)), "a move in the given room carries it");
        app.ghost_drag_to(dragged_to(from, (5000.0, 5000.0), STAGE, GHOST));
        assert_eq!(app.ghost_at, Some((632.0, 292.0)), "the given room's edge holds it");
        app.ghost_release();
        assert_eq!((app.ghost_drag, app.ghost_at), (None, Some((632.0, 292.0))), "letting go keeps the place");
    }

    #[test]
    fn the_bob_resumes_its_phase_after_a_pause_instead_of_teleporting() {
        // Perf 317d review: the bob reads `ghost_clock_t`, stamped by `tick_ghost` only while
        // effects are on and unpaused. Ninety slept seconds must not leak into the phase.
        let mut app = App::default();
        app.fx_on = true;
        app.tick_ghost(10.0);
        app.tick_ghost(12.0);
        assert_eq!(app.ghost_clock_t, 2.0, "two unpaused seconds stamped");
        let before = bob_offset(app.ghost_clock_t as f32);
        app.fx_paused = true;
        app.tick_ghost(100.0);
        assert_eq!(app.ghost_clock_t, 2.0, "paused: the ghost clock is frozen");
        assert_eq!(bob_offset(app.ghost_clock_t as f32), before, "and the bob with it");
        app.clock = 100.0;
        app.note_activity();
        app.tick_ghost(101.0);
        assert_eq!(bob_offset(app.ghost_clock_t as f32), before, "the wake frame resumes the phase: no teleport");
        assert_ne!(bob_offset(101.0), before, "the raw clock would have jumped (this is what the guard prevents)");
        app.tick_ghost(103.0);
        assert_eq!(app.ghost_clock_t, 4.0, "then it flies on from where it stopped");
    }

    #[test]
    fn an_error_takes_the_bubble_at_once_and_a_press_puts_it_away() {
        let mut app = App::default();
        // No error: the ghost's own line, typed out as it always was.
        assert_eq!(bubble_line(&app), app.ghost_line_shown(), "no error: the usual line, cursor and all");
        let reason = "The printer is not connected: press Connect.";
        app.error = Some(reason.into());
        let (line, typing) = bubble_line(&app);
        assert_eq!(line, voice::error_talk(reason), "the bubble says the reason, not a joke");
        assert!(!typing, "said at once: no cursor running");
        // A press is not a poke while an error is up: it puts the error, and its banner, away.
        let taps = app.ghost_taps;
        bubble_press(&mut app);
        assert_eq!(app.error, None);
        assert_eq!(app.ghost_taps, taps, "no new line and no new spot");
        // With the error gone, the usual tap comes back with the jokes.
        bubble_press(&mut app);
        assert_eq!(app.ghost_taps, taps + 1);
    }

    #[test]
    fn the_floating_error_card_keeps_the_room_it_was_given_and_is_never_cut_short() {
        // The narrowest card the stage can hand the floating ghost: a one-word line beside a ticket.
        let narrow = Talk::new("Boo!", false, 93.0);
        assert_eq!(granted_w(Some(&narrow)), (narrow.w - 2.0 * GHOST_PAD_X - 1.0).max(GHOST_TEXT_MIN_W));
        assert_eq!(granted_w(None), GHOST_TEXT_W, "no card: the usual width");
        for reason in ["Printer not found.", "The printer is not connected: press Connect.", "the printer stopped accepting data (no credits)"] {
            let card = error_card(reason, Some(&narrow));
            assert!(!card.text.contains('…'), "the reason is shown whole: {reason} -> {}", card.text);
            assert_eq!(card.text, voice::error_talk(reason), "{reason}");
            assert!(card.w <= GHOST_TEXT_W + 2.0 * GHOST_PAD_X + 1.0, "and no wider than the bubble allows");
        }
        // A card with room keeps the width it was given, so the column does not jump.
        let roomy = Talk::new("Psst. Try Surprise me.", false, GHOST_TEXT_W);
        let card = error_card("Printer not found.", Some(&roomy));
        assert!(card.w <= roomy.w.max(GHOST_TEXT_W), "the error card stays in the column's width");
    }

    #[test]
    fn the_ghost_clamp_keeps_him_in_the_window_room_and_off_the_print_key() {
        // TK's room is the window below the top bar — 1140 x 640, the bar's 80 pt taken off the
        // top — with the Print key cut out of it. The stage-frame stands well inside for
        // reference: the clamp is the window's now, not the stage's box.
        let stage = (100.0, 160.0, 700.0, 150.0);
        let key = (640.0, 360.0, 160.0, 44.0);
        let room = Room { rect: (0.0, 80.0, 1140.0, 560.0), print: Some(key) };
        let stack = (260.0, 300.0);
        // A spot on the stage stays exactly where it stands.
        let on_stage = (300.0, 200.0);
        assert!(on_stage.0 >= stage.0 && on_stage.1 >= stage.1 && on_stage.0 < stage.0 + stage.2 && on_stage.1 < stage.1 + stage.3, "the spot is on the stage");
        assert_eq!(room.clamp(on_stage, stack), on_stage, "a point inside the stage stays put");
        // Right of and below the stage, but inside the window room: accepted as it is — the
        // room is the whole window under the bar, so the stage's edges no longer hold him.
        let right = (820.0, 200.0);
        assert!(right.0 >= stage.0 + stage.2, "right of the stage");
        assert_eq!(room.clamp(right, stack), right, "right of the stage, inside the room: kept");
        let below = (300.0, 320.0);
        assert!(below.1 >= stage.1 + stage.3, "below the stage");
        assert_eq!(room.clamp(below, stack), below, "below the stage, inside the room: kept");
        // Over the Print key: pushed off it, and still inside the room.
        let moved = room.clamp((650.0, 370.0), stack);
        assert_ne!(moved, (650.0, 370.0), "he was over the key, so he moves");
        assert!(!covers(moved, stack, key), "off the Print key");
        assert!(
            moved.0 >= GHOST_EDGE && moved.0 <= 1140.0 - stack.0 - GHOST_EDGE && moved.1 >= 80.0 + GHOST_EDGE && moved.1 <= 80.0 + 560.0 - stack.1 - GHOST_EDGE,
            "and back inside the room: {moved:?}"
        );
        // Above the top bar: pulled back under it, an edge's worth clear of the bar.
        assert_eq!(room.clamp((200.0, 40.0), stack), (200.0, 80.0 + GHOST_EDGE), "above the top bar: back inside");
    }
}
