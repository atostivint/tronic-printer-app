//! The stage: the printer, its ticket, the label case and the print controls.

use rune::tok::type_;
use rune::{Color, Drag, El, FileDialogOptions, Phase, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Progress, glyphs};
use crate::app::{App, Link, Mode};
use crate::fx;
use crate::jobs::clamp_copies;
use crate::protocol;
use crate::render::{self, Family};
use crate::style::{self, amber, coral, dim, ink, panel, pink, red};
use crate::voice;

use super::{PRINT_W, PRINT_H, HIT, GHOST_SIDE_MIN_W, GHOST_TEXT_W, GHOST_PAD_X, GHOST_BODY_W, GHOST_BODY_H, GHOST_TAIL_GAP, GHOST_GAP, GHOST_EDGE, Talk, Room, GhostPlace, kit, hit_area, print_key, label_online, segmented_press_over, ghost_paper, ghost_beside, ghost_place, ghost_flying, write_layer, icon_layer, write_bar, is_busy_dialog};

/// Thumbnails per row in the gallery, and their size in points.
pub(crate) const THUMB: f32 = 80.0;

/// The big glowing button. Disabled, it fades into the panel; ready, it crackles with plasma, and
/// pressing it sends a shockwave through the button. The ticket's family picks the colour of the
/// halo and the lightning.
/// How far the Print button's glow reaches past its edge, in points. Small on purpose: on the case
/// it may not spill onto the ticket above, and beside the case it may not reach the settings strip.
pub(crate) const HALO: f32 = 4.0;

/// The family of the ticket on the paper, when a ticket is what is being printed. The other tabs
/// keep the palette's weather: their theme is not on screen.
pub(crate) fn ticket_family(s: &App) -> Option<Family> {
    if s.mode == Mode::Text { s.theme.family() } else { None }
}

/// What the disabled Print key says while no printer is connected: the picker lives in the
/// top bar now, so the old footer's "press the pill" line no longer points anywhere.
pub(crate) const OFFLINE_HELP: &str = "Connect a printer from the top bar";

/// What the quick Feed key prints on its face: the same 80-dot tear-off the printer takes after
/// every ticket, about 10 mm.
pub(crate) const FEED_LABEL: &str = "Feed 10mm";

/// The Print key. On the case its disabled face is a light grey with dark lettering (the palette's
/// dim is made for dark panels and vanishes on the white shell); beside the case, on the stage's
/// dark floor, it keeps the faint light face.
pub(crate) fn hero_button(s: &App, label: String, on_case: bool) -> El {
    // A label printer takes a picture, and one of its own label themes typed on the Text tab:
    // the key stays dark for the pocket themes and for the other tabs.
    let label_blocked = label_online(s)
        && !((s.mode == Mode::Image && s.source.is_some()) || (s.mode == Mode::Text && s.theme.target() == render::Target::Label));
    let enabled = s.can_print() && !label_blocked;
    // The tooltip explains the greyed key: offline it names the reason (the fix lives at the top
    // right), otherwise it is the key's own name.
    let help = if !matches!(s.link, Link::Online(_)) {
        OFFLINE_HELP.to_string()
    } else if label_blocked {
        voice::label_pictures_only().to_string()
    } else {
        format!("Print  ·  {}", App::print_shortcut_label())
    };
    let (tint, power) = fx::press_style(ticket_family(s));
    let glyph = if enabled {
        style::on_accent()
    } else if on_case {
        Color::BLACK.alpha(0.35)
    } else {
        style::dim_soft()
    };
    let mut b = row()
        .key("print")
        .role("button")
        .label(label.clone())
        .focusable(true)
        .disabled(!enabled)
        .w(PRINT_W)
        .h(PRINT_H)
        // The pill's cap is half its height: keep the glyphs that far from either end so a long
        // label, cut by `.truncate()`, never runs under the curve.
        .px(18.0)
        .gap(8.0)
        .center()
        .radius(PRINT_H / 2.0)
        // The label grows to the key's inner width, then centres its glyphs in that box. Without
        // `.align` a grown text draws at the start of its box, which left the label against the cap.
        .child(print_glyph(glyph))
        .child(
            text(label)
                .font(type_::TITLE)
                .color(if enabled { style::on_accent() } else if on_case { Color::BLACK.alpha(0.42) } else { dim() })
                .align(rune::Align::Center)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .help(help);
    // The shortcut hint sits inside the pill, muted, only while Print can actually run: the
    // screen-reader name and tooltip already carry it, so the visible hint is decorative
    // (`a11y_hidden`, like the glyphs beside it). It never appears on the busy or offline
    // face, whose longer words need the whole width.
    if enabled {
        b = b.child(
            text(App::print_shortcut_label().to_string())
                .key("print-shortcut-hint")
                .font(type_::LABEL)
                .color(style::on_accent().alpha(0.75))
                .a11y_hidden(),
        );
    }
    let b = if enabled {
        b.gradient(style::grad_a(), style::grad_b()).shadow(6.0, 22.0, pink().alpha(if style::pal().glow { 0.45 } else { 0.0 })).on_press(|s: &mut App| {
            s.print();
            // The ripple is drawn from `press_at` on this same frame: ask for the redraw now.
            s.touch();
        })
    } else if on_case {
        b.fill(Color::BLACK.alpha(0.10)).border(1.0, Color::BLACK.alpha(0.14))
    } else {
        b.fill(Color::WHITE.alpha(0.10)).border(1.0, Color::WHITE.alpha(0.18))
    };
    if !s.fx_on {
        return b;
    }
    // Slots overlay the key: a soft neon halo when it is ready, thin lightning while it is
    // pressed or printing, and a short shockwave just after it was pressed. Every effect stays
    // inside the key's box and its few points of bleed, over the case.
    let mut wrap = col().w(PRINT_W).h(PRINT_H).child(b);
    let pressed = s.press_at.is_some_and(|t| s.clock - t < 0.6);
    if style::pal().glow {
        if enabled {
            wrap = wrap.child(fx::slot(fx::GLOW, [0.45, tint, 0.4, 8.0]).absolute(0.0, 0.0).w_full().h(PRINT_H).radius(PRINT_H / 2.0).effect_bleed(HALO));
        }
        // The lightning is the job's own feedback, so it also runs while the key is disabled by
        // a job in flight. Intensity and colour come from the ticket's family.
        if pressed || s.printing.is_busy() {
            let strength = if pressed { 1.2 } else { 0.7 } * power;
            wrap = wrap.child(fx::slot(fx::ELECTRIC, [strength, 1.5, 0.0, tint]).absolute(0.0, 0.0).w_full().h(PRINT_H).radius(PRINT_H / 2.0).effect_bleed(HALO));
        }
    }
    if let Some(t0) = s.press_at.filter(|t| style::pal().glow && s.clock - t < 1.0) {
        // A ripple that stays on the key and its few points of bleed: it used to cross the
        // whole left panel.
        wrap = wrap.child(fx::slot(fx::SHOCK, [0.0, 0.0, t0 as f32, 5.0]).effect_backdrop(true).absolute(0.0, 0.0).w_full().h(PRINT_H).radius(PRINT_H / 2.0).effect_bleed(6.0));
    }
    wrap
}

/// The little printer mark on the key: a sheet leaving a body, with the tray under it. Drawn with
/// blocks rather than a font glyph, which no platform is sure to have.
pub(crate) fn print_glyph(color: Color) -> El {
    el().size(16.0, 15.0)
        .child(el().absolute(4.0, 0.0).size(8.0, 5.0).radius(1.0).fill(color))
        .child(el().absolute(0.0, 4.0).size(16.0, 8.0).radius(2.0).fill(color))
        .child(el().absolute(3.0, 11.0).size(10.0, 4.0).radius(1.0).fill(color.alpha(0.75)))
}

/// A joke headline when we have one, the real reason always underneath. A fresh error shakes and
/// throws a red zap.
pub(crate) fn error_banner(s: &App, reason: String) -> El {
    let fresh = s.fx_on && s.error_at.is_some_and(|t| s.clock - t < 0.9);
    // REVIEW MODE is a notice, not a fault: the faded red line sank into the dark footer. Keep
    // the red panel, but let the words use the bright text token. A real error keeps its red.
    // The startup banner uses REVIEW_STATUS; a click in --review instead writes the `send()`
    // refusal ("Review mode: printing and Bluetooth are disabled."). Both are the same notice,
    // so match the shared phrase rather than the exact string — but keep genuine faults red.
    let review = reason.to_lowercase().contains("review mode");
    let headline_ink = if review { ink() } else { red() };
    let reason_ink = if review { ink() } else { red().alpha(0.85) };
    let mut body = col().gap(2.0);
    if let Some(headline) = voice::error_headline(&reason) {
        body = body.child(text(headline.to_string()).font(type_::BODY).color(headline_ink));
    }
    body = body.child(text(reason).font(type_::LABEL).color(reason_ink).wrap());
    let mut banner = col().w_full().padding(10.0).radius(12.0).fill(red().alpha(0.14)).border(1.0, red().alpha(0.35)).child(body);
    if fresh {
        let since = (s.clock - s.error_at.unwrap_or(0.0)) as f32;
        // A quick shake that settles: a decaying wobble.
        banner = banner
            .rotate(0.018 * (since * 48.0).sin() * (1.0 - since / 0.9).max(0.0))
            .child(fx::slot(fx::ELECTRIC, [1.0, 0.0, 0.0, fx::RED]).absolute(0.0, 0.0).w_full().h_full().radius(12.0).effect_bleed(14.0));
    }
    banner
}

/// Size of the printer picture (`assets/printer.svg`) and where its parts sit in it. The live parts
/// (chrome lip, flames, lamp, lightning) are placed with these numbers, so keep them in step with
/// the picture.
pub(crate) const MACHINE_W: f32 = 600.0;

pub(crate) const MACHINE_H: f32 = 290.0;

/// The smallest the printer is drawn when a long ticket leaves it little room.
pub(crate) const MACHINE_MIN: f32 = 0.5;

/// The stage's padding round the preview (`stage-frame`), which the machine shares with a ghost.
pub(crate) const STAGE_PAD: f32 = 18.0;

/// The gap between the stage frame and the progress or error row that may follow it (see
/// `stage_foot_gap`). The Print Action Dock is a child of the stage frame itself (12 pt column
/// gap under the drop zone), and the drop zone's spare height is split round the centred column,
/// so this gap no longer measures anything about the machine's foot.
pub(crate) const STAGE_FOOT_GAP: f32 = 10.0;

/// The fixed gap between the canvas header's foot and the top of the scene under it (the
/// pocket ticket's top edge): the header travels with the scene instead of staying glued to
/// the top of the stage, so a short ticket never leaves a hole of bare stage between them.
pub(crate) const HEADER_SCENE_GAP: f32 = 14.0;

/// The canvas header's height in Text mode with no tagline line: its 6 pt top and bottom padding
/// round the head row, whose tallest piece is now the 32 pt preview-export tiles (`title_card`
/// draws them in every mode, past the 28 pt favourite star and the 24 pt Reset button). A tagline
/// adds its own line plus the 2 pt column gap (`CANVAS_TAGLINE_H`). `canvas_header_h` reserves
/// that much room for the header inside the drop zone; the headless
/// `canvas_header_height_matches_canvas_header_h_in_every_mode` test pins these numbers against
/// the laid-out `canvas-header` rect, so a padding or row change in `title_card` fails loudly
/// instead of silently eating the ticket's room.
pub(crate) const CANVAS_HEADER_H: f32 = 44.0;

/// The canvas header's height outside Text mode, where there is no star tile: the export tiles
/// still draw there, so the same 6 pt top and bottom padding round the same 32 pt row and the
/// bases coincide.
pub(crate) const CANVAS_HEADER_NO_STAR_H: f32 = 44.0;

pub(crate) const CANVAS_TAGLINE_H: f32 = 17.0;

/// How tall the canvas header is on this ticket: the 32 pt export tiles set the head row in
/// every mode (the favourite star is Text-only and shorter); the tagline line appears exactly
/// when `title_card` draws one (a themed Text ticket with words to say).
pub(crate) fn canvas_header_h(s: &App) -> f32 {
    let base = if s.mode == Mode::Text { CANVAS_HEADER_H } else { CANVAS_HEADER_NO_STAR_H };
    let tagline = s.mode == Mode::Text && s.theme != render::Theme::Plain && !s.theme.tagline().is_empty();
    base + if tagline { CANVAS_TAGLINE_H } else { 0.0 }
}

/// The height left for the printer-and-paper scene inside the drop zone (`stage`), once the
/// canvas header and the gap under it are taken off the top. The drop zone now holds the
/// header and the scene as one centred column, so every fit calculation that used to read the
/// drop zone's height as scene-only room goes through here instead — the room a ticket gets
/// is unchanged, only who owns the top slice of the drop zone moved.
pub(crate) fn scene_room(s: &App, drop_h: Option<f32>) -> Option<f32> {
    drop_h.map(|h| h - canvas_header_h(s) - HEADER_SCENE_GAP)
}

/// Headroom above the case for the empty state's speech bubble (`ghost_paper`) when there is
/// no paper: the bubble plus its tail stand about 165 pt over the slit, counted generously
/// so a longer line of talk never reaches the header. Only the no-paper pocket scene needs
/// it; a ticket's own height sets the scene height whenever there is paper.
const GHOST_SCENE_ALLOWANCE: f32 = 200.0;

/// The pocket scene's own height: from the foot of the case up to the top of whatever stands
/// in the slit — the shown ticket, the machine's own top when a short ticket is lower than it,
/// or the ghost bubble's headroom when there is no paper at all. A wide stage's ghost stands
/// beside the case instead, so it needs no headroom (`beside`). The scene is capped at the
/// room left for it (`scene_room` less the 8 pt frame clearance): while a part is being typed
/// on, the sheet's window takes all of that room and the sheet scrolls inside it, so a growing
/// line never loses its caret. That window is roughly 10 pt shorter than the old `h_full` one
/// (the header and its 14 pt gap now sit above it in the drop zone), not byte-for-byte the same.
pub(crate) fn pocket_scene_h(has_paper: bool, beside: bool, editing: bool, shown_ticket_h: f32, ticket_floor: f32, machine_h: f32, room: Option<f32>) -> f32 {
    let desired = if has_paper && editing {
        // The window, not the ticket, sets the height: cap below gives it the whole room.
        f32::INFINITY
    } else if has_paper {
        (ticket_floor + shown_ticket_h).max(machine_h)
    } else if beside {
        machine_h
    } else {
        (ticket_floor + GHOST_SCENE_ALLOWANCE).max(machine_h)
    };
    match room {
        Some(r) => desired.min((r - 8.0).max(1.0)),
        None if desired.is_infinite() => ticket_floor + shown_ticket_h,
        None => desired,
    }
}

/// Where the centred header-and-scene column starts inside the drop zone: the slack the
/// column does not fill is split evenly above the header and below the scene, so the whole
/// group stands in the middle of the space above the dock. A column taller than the zone
/// (a ticket being scrolled while it is written on) cannot be centred, so it starts at the
/// top and the sheet scrolls inside its window instead.
pub(crate) fn scene_top_in_drop(drop_h: f32, header_h: f32, scene_h: f32) -> f32 {
    ((drop_h - header_h - HEADER_SCENE_GAP - scene_h) / 2.0).max(0.0)
}

/// A label printer gets a scene of its own (`label_stage`): the case turned, the tag coming out of
/// its slot. A pocket printer keeps its ticket standing out of the slit above the case, so the two
/// layouts are exclusive.
pub(crate) fn label_stage_is_side_by_side(label: bool) -> bool {
    label
}

/// Whether the stage uses the turned label layout: a label printer with a sheet stands beside
/// its turned case, while a pocket ticket or an empty label stage keeps the pocket layout. The
/// controls are not built per layout: `paper()` renders one centered Print Action Dock
/// (`atelier_action_dock`, key `stage-footer`) under the scene for both, with the write bar
/// (when the theme needs it) between the scene and that dock.
pub(crate) fn label_stage_draws_controls(label: bool, has_paper: bool) -> bool {
    label_stage_is_side_by_side(label) && has_paper
}

/// Radians the label printer's case is turned, clockwise. Its picture is 600 wide by 290 tall with
/// the slot running along the top (`SLIT_Y`), so a quarter turn stands the case up — visually
/// `LABEL_CASE_W` by `LABEL_CASE_H` — with the slot on its right flank, where the tag comes out.
/// Rune reads a positive angle as clockwise.
pub(crate) fn label_printer_turn() -> f32 {
    std::f32::consts::FRAC_PI_2
}

/// The turned case as it looks on the desk: `MACHINE_H` across and `MACHINE_W` tall.
pub(crate) const LABEL_CASE_W: f32 = MACHINE_H;

pub(crate) const LABEL_CASE_H: f32 = MACHINE_W;

/// Where the case's own 600 x 290 box goes inside the `LABEL_CASE_W` x `LABEL_CASE_H` it looks
/// like: a turn only draws turned (the layout box keeps its size), so the box is pushed out by
/// half the difference to put its middle on the middle of the scene.
pub(crate) fn label_case_origin() -> (f32, f32) {
    ((LABEL_CASE_W - MACHINE_W) / 2.0, (LABEL_CASE_H - MACHINE_H) / 2.0)
}

/// Where the tag's left edge sits from the case's left: the slot's front lip is `SLIT_FRONT` in
/// from the top of the picture, and the turn brings that edge in from the case's right edge by the
/// same amount. The tag starts there and covers the lip's band, so it reads as coming out of the
/// slot — as a pocket ticket covers the band above its slit.
pub(crate) fn label_tag_left() -> f32 {
    LABEL_CASE_W - SLIT_FRONT
}

/// The scene's width: the tag leaves the slot and runs on past the case's right edge.
pub(crate) fn label_pair_w(tag_w: f32) -> f32 {
    label_tag_left() + tag_w
}

/// The gap between the pair and the controls under it, in points.
pub(crate) const LABEL_CONTROLS_GAP: f32 = 12.0;

/// How much the pair is shrunk so that it and the controls under it fit the stage, both ways: the
/// controls' height under the case, and the stage's width, or the tag would run off the right edge
/// on a narrow window. Full size on the 700 pt stage the app's window gives, `MACHINE_MIN` at the
/// smallest, like the pocket case. `room` is the scene's own height (`scene_room`): the drop
/// zone's height with the canvas header and its gap already taken off, so the pair and the
/// Print key under it keep exactly the room they had when the header stood outside the zone.
pub(crate) fn label_scene_k(room: Option<f32>, stage_w: Option<f32>, pair_w: f32) -> f32 {
    let down = room.map_or(1.0, |h| (h - PRINT_H - LABEL_CONTROLS_GAP - 8.0) / LABEL_CASE_H);
    let across = stage_w.map_or(1.0, |w| (w - 2.0 * STAGE_PAD) / pair_w.max(1.0));
    down.min(across).clamp(MACHINE_MIN, 1.0)
}

/// The paper slit: left edge, width, top, and the front lip where the paper enters.
pub(crate) const SLIT_X: f32 = 64.0;

pub(crate) const SLIT_W: f32 = 472.0;

pub(crate) const SLIT_Y: f32 = 78.0;

pub(crate) const SLIT_FRONT: f32 = 86.0;

/// The label case's slot, in the same 600 x 290 box (`label-printer.svg`): short — one label,
/// centred — where the pocket case's runs nearly the whole top.
pub(crate) const LABEL_SLIT_X: f32 = 220.0;

pub(crate) const LABEL_SLIT_W: f32 = 160.0;

/// Where the paper leaves the case, as left edge and width: the two pictures give their slot
/// different lengths, so the band of paper in it, the bare stub and the chrome have to follow the
/// case that is drawn or they spill past its slot. The lip and the top are shared.
pub(crate) fn slit_x_w(label: bool) -> (f32, f32) {
    if label { (LABEL_SLIT_X, LABEL_SLIT_W) } else { (SLIT_X, SLIT_W) }
}

/// The printer as it looks on the desk: a soft white cube with the paper leaving a slit across its
/// top, one lamp low on the front (blue when connected, amber while working or connecting, red
/// when off) and a USB-C port on the side. Its controls are not drawn on this front: `paper()`
/// renders one centered Print Action Dock (`atelier_action_dock`, key `stage-footer`) under the
/// scene, below the printer and its ticket, for both pocket and label stages. The ticket stands
/// above the printer and runs into the slit.
/// The lamp's colour without a scene: linked and idle is blue, amber while working or
/// connecting, red when off. The view used to choose inline; a pure helper lets the four
/// states be asserted directly (TP-150).
pub(crate) fn lamp_color(link: &Link, busy: bool) -> Color {
    match link {
        Link::Online(_) if busy => amber(),
        Link::Online(_) => style::linked(),
        Link::Connecting => amber(),
        Link::Offline => red(),
    }
}

pub(crate) fn printer_body(s: &App, armed: bool) -> El {
    let light = lamp_color(&s.link, s.printing.is_busy());
    let online = matches!(s.link, Link::Online(_));
    let has_paper = matches!((&s.preview, &s.composed), (Some(_), Ok(_)));
    let label = s.on_a_label_printer();
    // Keyed so headless tests can tell whether the case is drawn at all: it is hidden while no
    // printer is connected, but its look is untouched when it is shown.
    let mut m = col().key("printer-case").w(MACHINE_W).h(MACHINE_H);
    let art = if label { &s.printer_art_label } else { &s.printer_art };
    if let Some(art) = art {
        m = m.child(el().absolute(0.0, 0.0).size(MACHINE_W, MACHINE_H).pixels_fit(art.pixels(), SurfaceFit::Fit));
    }
    // With nothing to print only a short stub of paper shows in the slit (it springs up when a
    // picture is dragged over). A ticket is drawn by the stage, over the machine, down to the slit.
    let tail = if has_paper {
        0.0
    } else if armed {
        60.0
    } else if online {
        24.0
    } else {
        0.0
    };
    if tail > 0.0 {
        let (slit_x, slit_w) = slit_x_w(label);
        let w = slit_w - 8.0;
        // The ticket above fades to a darker, shaded paper at its bottom edge (as if going back
        // into the slot), so a ticket's tail picks that up and darkens on towards the slit. A bare
        // stub is fresh paper: bright, shading only a little. The outer strips are the margins the
        // print head cannot reach, a touch darker, as in the ticket.
        let shade = |k: f32| style::rgb(((250.0 * k) as u32) << 16 | ((246.0 * k) as u32) << 8 | (236.0 * k) as u32);
        let (top, bottom) = if armed { (style::armed_paper_top(), style::armed_paper_bottom()) } else { (shade(1.0), shade(0.72)) };
        let rim = |x: f32| el().absolute(x, 0.0).size(40.0, tail).fill(Color::BLACK.alpha(0.06));
        m = m.child(
            el()
                .absolute(slit_x + 4.0, SLIT_FRONT - tail)
                .size(w, tail)
                .gradient(top, bottom)
                .shadow(0.0, 8.0, Color::BLACK.alpha(0.28))
                .child(rim(0.0))
                .child(rim(w - 40.0)),
        );
    }
    // No controls are built here: the centered Print Action Dock is rendered separately by
    // `paper()` (`atelier_action_dock`, key `stage-footer`), so a long ticket never hands the
    // controls to the side. Only the lamp stays as the case's live part.
    let lamp = if label {
        let mut ring = el()
            .absolute(262.0, 186.0)
            .size(76.0, 76.0)
            .radius(38.0)
            .border(3.0, light)
            .shadow(0.0, 16.0, light.alpha(0.85));
        if s.fx_on && matches!(s.link, Link::Connecting) {
            // A slow radar ring around the button while connecting.
            ring = ring.child(
                fx::slot(fx::PULSE, [0.0, fx::AMBER, 2.4, 22.0])
                    .absolute(-10.0, -10.0)
                    .size(96.0, 96.0)
                    .radius(48.0)
                    .effect_bleed(22.0),
            );
        }
        ring
    } else {
        let mut bar = el()
            .absolute(278.0, 200.0)
            .size(44.0, 12.0)
            .radius(6.0)
            .fill(light)
            .shadow(0.0, 16.0, light.alpha(0.85));
        if s.fx_on && matches!(s.link, Link::Connecting) {
            // A small, slow radar ring around the light only.
            bar = bar.child(
                fx::slot(fx::PULSE, [0.0, fx::AMBER, 2.4, 22.0])
                    .absolute(-4.0, -4.0)
                    .size(52.0, 20.0)
                    .radius(10.0)
                    .effect_bleed(22.0),
            );
        }
        bar
    };
    m.child(lamp)
}

/// Opacity of the offline silhouette (#348). At the old 0.30 the white case melted into the
/// dark palettes as a flat grey-blue block with no readable edge; at 0.55 its seam, side shading
/// and ground shadow read again, while it stays plainly dimmer than the online case (full
/// opacity, lit lamp) — and under the 0.6 ceiling the TP-159 stage test pins for "dimmed".
pub(crate) const SILHOUETTE_OPACITY: f32 = 0.55;

/// Alpha of the grounding-edge colour inside the silhouette group, before the group's own
/// opacity multiplies it. It is full strength on purpose: the group already dims it to an
/// effective 0.55, and `dim()` ink even at full alpha composites under 3:1 (sRGB space, as
/// rendered) on Night's and Professional's top floor, while the palette's main ink (`ink()`)
/// at this alpha clears 4.8:1 on both floor ends of every dark palette the ticket names (the
/// stage contrast test composites honestly instead of measuring the opaque token). It stays
/// recessed against the online case: same 0.55 group opacity, no lit lamp, no full-opacity art.
pub(crate) const SILHOUETTE_EDGE_ALPHA: f32 = 1.0;

/// The grounding edge under the offline case: the palette's main ink at `SILHOUETTE_EDGE_ALPHA`
/// inside the dimmed group, so the line that separates the case's foot from the stage floor
/// follows the palette instead of a fixed grey. The pre-decode fallback block's border reuses
/// this same token, and the contrast test asserts the composited result for both.
fn silhouette_edge() -> Color {
    ink().alpha(SILHOUETTE_EDGE_ALPHA)
}

/// A dimmed pocket-printer silhouette kept under the ticket while nothing is connected: the
/// ticket stays anchored to a machine-shaped shadow instead of floating in empty space. It has
/// its own key (`printer-silhouette`, not `printer-case`): only a live link draws the full case
/// (`printer_body`). Offline it stays recessed and lamp-less-looking — the lamp socket carries a
/// dull red lens with no glow, where the online case lights the same spot blue — but the case
/// keeps a readable edge: the grounding line under its foot and, before the picture decodes, a
/// bordered block instead of a bare translucent rectangle.
pub(crate) fn printer_silhouette(s: &App) -> El {
    let mut m = col().key("printer-silhouette").w(MACHINE_W).h(MACHINE_H).opacity(SILHOUETTE_OPACITY);
    if let Some(art) = &s.printer_art {
        m = m.child(el().absolute(0.0, 0.0).size(MACHINE_W, MACHINE_H).pixels_fit(art.pixels(), SurfaceFit::Fit));
    } else {
        // Before the picture is decoded (and in headless tests) a soft block still marks the spot;
        // its border is the grounding token (`silhouette_edge`), so at the group's 0.55 it still
        // composites at the 3:1-plus the contrast test pins, and the block reads as a case-shaped
        // placeholder instead of a smudge. In a real run `setup` sets `printer_art` before the
        // first frame, so this is only the pre-decode / headless path, never the drawn case.
        m = m.child(
            el()
                .key("printer-silhouette-fallback")
                .absolute(0.0, 40.0)
                .size(MACHINE_W, MACHINE_H - 40.0)
                .radius(60.0)
                .fill(Color::WHITE.alpha(0.14))
                .border(1.0, silhouette_edge()),
        );
    }
    // The desk line under the foot (the shell's flat bottom ends at y 266 in the picture): a short
    // token-coloured rule just below it, so the silhouette ends somewhere instead of dissolving
    // into the floor colour — the edge that was invisible at 0.30 on the blue palettes.
    m = m.child(
        el()
            .key("printer-silhouette-edge")
            .absolute(36.0, 268.0)
            .size(528.0, 3.0)
            .radius(1.5)
            .fill(silhouette_edge())
            .a11y_hidden(),
    );
    // The unlit lamp: exactly the online lamp bar's spot, in the palette's dull red ("red when
    // off", as `lamp_color` says) and with none of the online lamp's glow shadow.
    m.child(
        el()
            .key("printer-silhouette-lamp-off")
            .absolute(278.0, 200.0)
            .size(44.0, 12.0)
            .radius(6.0)
            .fill(red().alpha(0.55))
            .a11y_hidden(),
    )
}

/// What happens on top of the printer and the ticket: the chrome lip of the slit, flames and heat
/// haze, lightning. Drawn above the ticket so the flames lick the paper rather than hide behind it.
pub(crate) fn printer_fx(s: &App, _armed: bool) -> El {
    let mut m = col().w(MACHINE_W).h(MACHINE_H);
    let (slit_x, slit_w) = slit_x_w(s.on_a_label_printer());
    if s.fx_on {
        let (flame, smoke) = (s.flame(), s.smoke());
        // The slit's front lip is liquid chrome; the metal only flows while the printer works.
        let flow = if s.printing.is_busy() || flame > 0.0 { 0.6 } else { 0.0 };
        m = m.child(fx::slot(fx::CHROME, [0.0, 0.0, flow, 0.0]).absolute(slit_x, SLIT_FRONT - 1.0).size(slit_w, 3.0).radius(1.5));
        if flame > 0.0 || smoke > 0.0 {
            // Flames while it prints; once the job is done they die down and only smoke is left,
            // drifting up off the paper for a few seconds. The fire keeps feeding its flames
            // whatever the intensity, so "going out" means a short, dim stub that fades away with
            // the smoke (intensity scales the smoke too, so it must stay up while smoke is thick),
            // and a heavy smoke rate so the cooling stub leaves plenty behind.
            let (height, intensity, rate) = if flame > 0.0 {
                (110.0 + 120.0 * flame, 0.55 + flame, smoke)
            } else {
                (45.0, 0.55 * smoke.min(1.0), 2.0)
            };
            m = m.child(fx::slot(fx::FIRE, [height, intensity, 0.0, rate]).absolute(slit_x, SLIT_Y).size(slit_w, 8.0).radius(4.0).effect_bleed(220.0));
        }
        if flame > 0.0 {
            m = m.child(fx::slot(fx::HAZE, [170.0, 1.3 * flame, 0.0, 0.0]).effect_backdrop(true).absolute(0.0, -120.0).size(MACHINE_W, 196.0));
        }
    }
    m
}

/// A machine-sized layer pinned to the bottom centre of the stage, drawn at `k` times its size
/// (about the middle of its bottom edge, so it stays on the floor) when the ticket is long.
pub(crate) fn at_machine(inner: El, k: f32) -> El {
    let inner = if k < 0.999 { inner.scale(k).origin(0.5, 1.0) } else { inner };
    col().items_center().pin(Some(0.0), None, Some(0.0), Some(0.0)).child(inner)
}

/// The label printer's stage: the case turned a quarter turn clockwise (`label_printer_turn`) so
/// the slot that runs along the top of its picture faces right, the tag coming out of that slot,
/// and the machine's controls upright under the pair. A turn only draws turned, so the case keeps
/// its 600 x 290 layout box: the pair sets up the `LABEL_CASE_W` x `LABEL_CASE_H` the case looks
/// like and pushes the box out into it (`label_case_origin`).
pub(crate) fn label_stage(s: &App, armed: bool, sheet: El, k: f32, case_visible: bool) -> El {
    let (case_x, case_y) = label_case_origin();
    // No printer connected means no case on the stage either: keep the tag (and the ghost) as the
    // thing to look at while Offline or Connecting, exactly as the pocket layout does.
    let case = printer_body(s, armed).absolute(case_x, case_y).rotate(label_printer_turn());
    // The tag's left edge on the slot's lip and its middle at the middle of the slot's length:
    // the label case's slot takes one label and is centred on the picture, so the tag is centred
    // on the case's height.
    let tag_h = s.ticket_height();
    let tag = sheet.absolute(label_tag_left(), (LABEL_CASE_H - tag_h) / 2.0);
    let (pair_w, pair_h) = (label_pair_w(preview_w(s)), LABEL_CASE_H);
    let mut pair = col().size(pair_w, pair_h);
    if case_visible {
        pair = pair.child(case);
    }
    let pair = pair.child(tag);
    // A short stage shrinks the pair whole, its box with it so the controls follow; the controls
    // themselves never shrink or turn, they stay legible under the case.
    let pair = if k < 0.999 {
        col().size(pair_w * k, pair_h * k).child(pair.scale(k).origin(0.0, 0.0))
    } else {
        pair
    };
    // The print controls are the stage's one centered action dock (`atelier_action_dock`),
    // built beside the pocket stage too: the pair itself only carries the turned case and its tag.
    col().key("stage-group").items_start().child(pair)
}

/// The width of the preview sheet, in points: the composed bitmap's real width plus its paper
/// margins. A label is a wide landscape sheet (the tag lying down, 30 × 14 mm); a pocket ticket
/// keeps the usual 400 pt.
pub(crate) fn preview_w(s: &App) -> f32 {
    s.composed
        .as_ref()
        .ok()
        .map(|b| render::preview_width(b) as f32)
        .unwrap_or(render::PREVIEW_WIDTH as f32)
}

/// The group's own frame on the stage: the machine and the ticket are each centred in the stage,
/// so the wider of the two sets the box whose side pads have to match. The ticket is never made
/// narrower here — this only names the frame they already occupy.
pub(crate) fn stage_group_w(machine_w: f32, sheet_w: f32) -> f32 {
    machine_w.max(sheet_w)
}

/// Side pads of that frame inside a stage of `stage_w`, measured from the stage frame's outer edge.
/// Both come from one number, so a narrow stage centres the group exactly as a wide one does.
pub(crate) fn stage_pads(stage_w: f32, group_w: f32) -> (f32, f32) {
    let pad = (stage_w - group_w) / 2.0;
    (pad, pad)
}

/// How much the printer gives way: the ticket keeps its own `fit` untouched, the case shrinks to
/// the height it leaves and to the width of the stage (or it would run under the panels with
/// unequal pads). It never grows past full size or sinks below `MACHINE_MIN`.
pub(crate) fn machine_scale(room: f32, shown_ticket_h: f32, stage_w: f32) -> f32 {
    let by_height = ((room - shown_ticket_h) / (MACHINE_H - SLIT_FRONT)).clamp(MACHINE_MIN, 1.0);
    let by_width = ((stage_w - 2.0 * STAGE_PAD) / MACHINE_W).clamp(MACHINE_MIN, 1.0);
    by_height.min(by_width)
}

/// The gap between the stage frame and the progress or error row under it. The stage frame ends
/// at its action dock (no bottom padding); the dock itself sits 12 pt below the drop zone, and
/// the drop zone's spare height is split round its centred column, so the machine's foot no
/// longer rests on the frame's bottom edge. This gap only separates the frame from those rows.
pub(crate) fn stage_foot_gap() -> f32 {
    STAGE_FOOT_GAP
}

/// Whether the pocket ticket is shown at actual size (1:1): the one condition `stage_fit`, the
/// measurement badge and the zoom pill's active styling all read, so the three can never
/// disagree. A turned ticket keeps its group fit (its length runs across the frame, so a 1:1
/// length would leave the turned layer's side), so actual size only applies unturned; the pill
/// there stays clickable, it just never claims or shows 100%.
pub(crate) fn zoomed_actual(s: &App) -> bool {
    let has_paper = matches!((&s.preview, &s.composed), (Some(_), Ok(_)));
    s.zoom_actual && !(has_paper && s.preview_turned())
}

/// How a ticket is scaled to fit the stage whole, and (for a turned ticket) the scale and height of
/// the printer-plus-ticket group. Shared by the stage and by the top bar's `fit NN%`, so the two
/// never disagree.
pub(crate) fn stage_fit(s: &App, drop_h: Option<f32>, stage_w: Option<f32>) -> (f32, f32, f32) {
    // A label printer stands beside its label (`label_stage_is_side_by_side`), which is short and
    // wide: nothing above it, nothing to turn, so the sheet is shown whole at its real size.
    if label_stage_is_side_by_side(s.on_a_label_printer()) {
        return (1.0, 1.0, stage_w.map_or(MACHINE_W * 2.0, |w| w - 36.0));
    }
    let has_paper = matches!((&s.preview, &s.composed), (Some(_), Ok(_)));
    let turned = has_paper && s.preview_turned();
    // A long ticket is scaled down to fit whole on the stage, never below half size; while a part
    // is being typed on it goes back to full size, and the sheet's window keeps the size it had
    // when the box opened (`App::ticket_height`), so typing cannot move the machine.
    let ticket_h = s.ticket_height();
    // The scene's own height inside the drop zone (`scene_room`), not the zone's: the zone now
    // also holds the canvas header and its gap, and the frame above it holds the write bar and
    // the gaps under the printer, so taking either whole would overestimate the room and clip a
    // long ticket. The 8 pt keep its top edge clear of the frame's rounded border.
    let room = scene_room(s, drop_h).map(|h| h - 8.0).unwrap_or(f32::MAX);
    let printer_min = (MACHINE_H - SLIT_FRONT) * MACHINE_MIN;
    // Turned, the printer and its ticket lie on their side as one piece: the printer's width (600)
    // becomes the height it takes, so the whole group is scaled to fit that; its length is then
    // the stage's width divided by that scale, and the ticket gets what the printer leaves.
    let group_k = if turned && room.is_finite() { (room / MACHINE_W).clamp(0.3, 1.0) } else { 1.0 };
    let frame_h = stage_w.map_or(MACHINE_W * 2.0, |w| (w - 36.0) / group_k);
    // Cap the ticket's display scale by the stage's width too, so the whole paper fits
    // horizontally instead of running past the stage's right padding. Floored at each branch's
    // existing minimum, so a narrow stage never shrinks the sheet below what it already did.
    let width_cap = stage_w.map(|w| (w - 2.0 * STAGE_PAD) / preview_w(s).max(1.0));
    let fit = if turned {
        // A turned ticket lies across the frame: its length (`full * fit`) must fit the window
        // the printer leaves above the slit. Once the group is turned, its first edge must also
        // stay inside the turned layer's side (`frame_h / 2 + MACHINE_W / 2 - ticket_floor`),
        // otherwise that edge is cut by the layer the rotated group draws into. Take the tighter
        // window; never scale below 0.25. The pocket (unturned) and label cases keep their
        // geometry, and the write bar is untouched.
        let ticket_floor = MACHINE_H - SLIT_FRONT;
        let window = (frame_h - ticket_floor - 24.0)
            .min(frame_h / 2.0 + MACHINE_W / 2.0 - ticket_floor);
        let height_fit = (window / ticket_h.max(1.0)).clamp(0.25, 1.0);
        match width_cap {
            Some(wc) => height_fit.min(wc.max(0.25)).clamp(0.25, 1.0),
            None => height_fit,
        }
    } else if zoomed_actual(s) {
        // Actual size (1:1): the paper renders one dot per point and the sheet's scroll
        // window in `paper` takes the overflow, exactly as it already does while a part is
        // being typed on. A turned ticket keeps the fit above instead: its length runs
        // across the frame, so a 1:1 length would leave the turned layer's side.
        1.0
    } else if has_paper && room.is_finite() && s.editing.is_none() {
        let height_fit = ((room - printer_min).max(160.0) / ticket_h.max(1.0)).clamp(0.45, 1.0);
        match width_cap {
            Some(wc) => height_fit.min(wc.max(0.45)).clamp(0.45, 1.0),
            None => height_fit,
        }
    } else {
        1.0
    };
    (fit, group_k, frame_h)
}

/// How much of the ticket stands out of the slit while a job runs, in paper points: `progress` of
/// the ticket itself, with a stub of 24 pt so the sheet starts with a visible edge, and never more
/// than the ticket (a short ticket is simply out whole, not a band taller than the paper).
pub(crate) fn rise_height(full: f32, progress: f32) -> f32 {
    (full * progress.clamp(0.02, 1.0)).max(24.0).min(full)
}

/// TK's room in the window, read by `view` from the layouts before the scene is built: the
/// window's own rect, the top bar's bottom edge (his room starts there, so the bar's controls
/// are never his to cover) and the stage's origin (his resting spots are still measured from
/// the stage's top-left, then carried out into the room). `None` until the first frame has
/// been laid out — then the floating ghost simply does not draw yet, as it did not while the
/// stage's own size was still missing.
#[derive(Clone, Copy)]
pub(crate) struct WindowRoom {
    pub(crate) window: (f32, f32, f32, f32),
    pub(crate) top: f32,
    pub(crate) stage_at: (f32, f32),
}

/// The wording a screen reader hears for the favourite star on the stage head.
pub(crate) fn fav_label(fav: bool) -> &'static str {
    if fav { "Remove from favourites" } else { "Add to favourites" }
}

/// The measurement badge on the canvas header: a label is always its 30 × 14 mm tag; a pocket
/// ticket gives its length in cm and how much it is scaled to fit the stage, or reads 100%
/// while actually at actual size (`zoomed_actual` — a turned ticket keeps its fit reading).
pub(crate) fn measurement_badge(s: &App, fit: f32) -> String {
    if s.on_a_label_printer() {
        "30×14 mm · 100%".to_string()
    } else {
        let cm = s.composed.as_ref().map(|b| format!("{:.1} cm", render::length_cm(b))).unwrap_or_else(|_| "— cm".to_string());
        if zoomed_actual(s) {
            format!("{cm} · 100%")
        } else {
            format!("{cm} · fit {:.0}%", fit * 100.0)
        }
    }
}

/// The accessible name and tooltip of the canvas header's copy-export tile.
pub(crate) const EXPORT_COPY_PNG_LABEL: &str = "Copy preview as PNG";

/// The accessible name and tooltip of the canvas header's save-export tile.
pub(crate) const EXPORT_SAVE_PNG_LABEL: &str = "Save preview as PNG";

/// The status line after the preview was copied to the clipboard as a PNG.
pub(crate) const EXPORT_COPY_PNG_DONE: &str = "Preview copied as PNG";

/// The status line after the preview was written to the chosen file as a PNG.
pub(crate) const EXPORT_SAVE_PNG_DONE: &str = "Preview saved as PNG";

/// The preview as a clipboard image, ready for `Tx::copy_rich`: the encoded PNG, or why there is
/// no image to copy (nothing composed yet, or bytes Rune will not take as a PNG). Split from the
/// press handler so the copy logic is testable without a real clipboard.
pub(crate) fn preview_png_clipboard(s: &App) -> Result<rune::ClipboardContent, String> {
    let bytes = s.encode_preview_png()?;
    rune::ClipboardImage::from_png(bytes)
        .map(|image| rune::ClipboardContent::default().with_image(image))
        .ok_or_else(|| "The preview could not be copied as a PNG.".to_string())
}

/// Write the encoded preview PNG to `path`. Split from the save dialog's answer so the write —
/// and its errors — are testable without a dialog.
pub(crate) fn write_preview_png_to(s: &App, path: &std::path::Path) -> Result<(), String> {
    let bytes = s.encode_preview_png()?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

/// One compact export tile of the canvas header: a 32 pt square wearing the kit's hover and
/// (pre-compensated) press washes, like the copies stepper's keys. While `disabled` it carries
/// no press handler at all — Rune's own disabled buttons drop theirs too — and it takes no focus.
fn export_png_tile(key: &'static str, label: &'static str, glyph: &'static rune::Icon, disabled: bool, on_press_tx: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let mut tile = row()
        .key(key)
        .role("button")
        .label(label.to_string())
        .help(label.to_string())
        .focusable(true)
        .disabled(disabled)
        .size(32.0, 32.0)
        .radius(8.0)
        .center()
        .fill(Color::WHITE.alpha(0.04))
        .child(icon(glyph, 16.0).color(if disabled { dim() } else { ink() }).a11y_hidden());
    if !disabled {
        tile = tile
            .hover(kit().c.hover)
            .press(segmented_press_over(kit().c.hover, kit().c.pressed))
            .on_press_tx(on_press_tx);
    }
    tile
}

/// The compact canvas header above the paper: the ticket's name and its measurement on the
/// left, the favourite star, the preview-export tiles and Reset on the right, and on a themed
/// ticket its tagline as one quiet line under the name. It is at least 380 pt wide (a label
/// preview is only 252 pt, which crushed the name between the badge, the star and Reset), and
/// its own padding holds Reset whole: the button used to be nested inside the 28 pt star row
/// and was clipped.
pub(crate) fn title_card(s: &App, fit: f32) -> El {
    let theme = s.theme;
    let fav = s.is_fav_theme(theme);
    let name = if s.mode == Mode::Text { s.theme.name() } else { s.mode.label() };
    // The measurement badge is the zoom toggle on a pocket printer: clicking it switches
    // between fitting the ticket to the stage and showing it at actual size. A label is
    // always its real 30 × 14 mm tag, so there its badge stays a plain, quiet text.
    let badge_text = measurement_badge(s, fit);
    // Same condition as the badge's reading and `stage_fit`: on a turned ticket the pill
    // stays clickable (same key/role) but never wears the active coral/ink, since the
    // toggle cannot put a turned ticket at 1:1.
    let zoomed = zoomed_actual(s);
    let badge = if s.on_a_label_printer() {
        text(badge_text).font(type_::LABEL).color(dim()).truncate()
    } else {
        row()
            .key("stage-zoom-toggle")
            .role("button")
            .label(badge_text.clone())
            .help("Toggle actual size (100%) / fit to window")
            .focusable(true)
            .radius(8.0)
            .px(8.0)
            .py(2.0)
            .center_y()
            // Always a 1 pt border, coral while actually at actual size and quiet otherwise,
            // so toggling never changes the pill's height and the header does not jump.
            .border(1.0, if zoomed { coral() } else { Color::WHITE.alpha(0.10) })
            .hover(kit().c.hover)
            .press(segmented_press_over(kit().c.hover, kit().c.pressed))
            .on_press(|s: &mut App| s.toggle_zoom_actual())
            .child(
                text(badge_text)
                    .font(type_::LABEL)
                    .color(if zoomed { ink() } else { dim() })
                    .truncate(),
            )
    };
    // The header row: name and measurement on the left, star and Reset on the right. It sits
    // inside the card column assembled below, which carries the padding, fill and border.
    let mut head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(name.to_string()).font(type_::TITLE).color(ink()).grow(1.0).min_w(0.0).truncate())
        .child(badge);
    // The favourite star only makes sense in Text mode: other modes print a ready-made ticket,
    // there is no theme to favourite there.
    if s.mode == Mode::Text {
        head = head.child(
            row()
                .key("stage-fav")
                .role("button")
                .label(fav_label(fav).to_string())
                .size(28.0, 28.0)
                .radius(8.0)
                .center()
                .fill(if fav { coral().alpha(0.18) } else { Color::WHITE.alpha(0.04) })
                // Hover wash on the visual tile: hover propagates up from the hit overlay
                // below, so the tile answers the pointer. Press stays with that overlay:
                // Rune assigns the press to the pressable element itself, so the wash
                // lives there (pre-compensated over hover, `segmented_press_over`).
                .hover(kit().c.hover)
                .child(text(if fav { "★" } else { "☆" }).font(type_::LABEL).color(if fav { coral() } else { dim() }).a11y_hidden())
                // The visual stays a compact 28 pt tile; the press target is its own 36 pt
                // overlay, centred on the glyph and clear of Reset beside it.
                .child(
                    hit_area(
                        "stage-fav-hit".to_string(),
                        fav_label(fav).to_string(),
                        Some(fav_label(fav).to_string()),
                        28.0, 28.0, (HIT, HIT),
                        move |s: &mut App| s.toggle_fav_theme(theme),
                    )
                    .radius(8.0)
                    .press(segmented_press_over(kit().c.hover, kit().c.pressed)),
                ),
        );
    }
    // The preview export tiles: copy the composed ticket as a PNG image, or save it to a file.
    // Both are inert while nothing is composed (`s.composed` is an error: the tile then wears no
    // handler), and both sit between the star and Reset so Reset keeps the header's right edge.
    let export_disabled = s.composed.is_err();
    head = head.child(export_png_tile(
        "export-copy-png",
        EXPORT_COPY_PNG_LABEL,
        &glyphs::COPY,
        export_disabled,
        |s: &mut App, tx: &mut Tx| match preview_png_clipboard(s) {
            Ok(content) => {
                tx.copy_rich(content);
                s.error = None;
                s.error_at = None;
                s.status = EXPORT_COPY_PNG_DONE.into();
                s.touch();
            }
            Err(e) => {
                s.error = Some(e);
                s.touch();
            }
        },
    ));
    head = head.child(export_png_tile(
        "export-save-png",
        EXPORT_SAVE_PNG_LABEL,
        &glyphs::FILE_IMAGE,
        export_disabled,
        |_: &mut App, tx: &mut Tx| {
            let options = FileDialogOptions { title: "Save ticket preview".into(), ..Default::default() }
                .filter("PNG image", &["png"]);
            tx.save_file(options, |s: &mut App, result, _| match result {
                Ok(Some(path)) => {
                    match write_preview_png_to(s, &path) {
                        Ok(()) => {
                            s.error = None;
                            s.error_at = None;
                            s.status = EXPORT_SAVE_PNG_DONE.into();
                        }
                        Err(e) => s.error = Some(e),
                    }
                    s.touch();
                }
                Ok(None) => {}
                Err(e) => {
                    // A dialog already showing (a second click, a slow native dialog) is not a
                    // failure worth a banner — the library's file buttons ignore it the same way.
                    let why = e.to_string();
                    if !is_busy_dialog(&why) {
                        s.error = Some(why);
                    }
                }
            });
        },
    ));
    // Reset is a sibling of the star, never its child, and the bar's 6 pt vertical padding gives
    // the kit button its whole height.
    head = head.child(
        row().key("stage-reset").items_center().child(
            Button::new("Reset")
                .variant(ButtonVariant::Ghost)
                .help("Clear everything written on this ticket")
                .on_press(move |s: &mut App| s.reset_writing())
                .build(kit()),
        ),
    );
    // The card: at least 380 pt wide, so a label's 252 pt preview does not crush the name
    // between the badge, the star and Reset. Wider than the tag on purpose, never clipped.
    let mut bar = col()
        .key("canvas-header")
        .w(preview_w(s).max(380.0))
        .min_w(0.0)
        .px(12.0)
        .py(6.0)
        .gap(2.0)
        .radius(10.0)
        .fill(Color::WHITE.alpha(0.05))
        .border(1.0, Color::WHITE.alpha(0.10))
        .child(head);
    // A themed ticket carries its tagline as one quiet line under the name. Plain is left out
    // even though the picker gives it one: on the stage it would only repeat the obvious, and
    // it must not add a line (or the height) to the plain ticket's header.
    if s.mode == Mode::Text && theme != render::Theme::Plain && !theme.tagline().is_empty() {
        bar = bar.child(
            text(theme.tagline().to_string())
                .key("canvas-tagline")
                .font(type_::LABEL)
                .color(dim())
                .w_full()
                .truncate(),
        );
    }
    bar
}

/// The copies stepper of the action dock: a quiet "Copies" caption, then − ×N +, clamped to
/// the printer's 1..5. The `×` and the caption keep `− ×1 +` from reading as a zoom control.
/// Absent on a label printer, where one print is one label and a count would only lie.
pub(crate) fn copies_stepper(s: &App) -> El {
    let step = |glyph: &'static str, delta: i32, key: &'static str, say: &'static str| {
        row()
            .key(key)
            .role("button")
            .label(say.to_string())
            .focusable(true)
            .size(24.0, 24.0)
            .radius(12.0)
            .center()
            .fill(Color::WHITE.alpha(0.06))
            // Tactile wash: press is pre-compensated over hover (`segmented_press_over`)
            // so pressing lands exactly on the kit's `pressed` colour.
            .hover(kit().c.hover)
            .press(segmented_press_over(kit().c.hover, kit().c.pressed))
            .help(say.to_string())
            .on_press(move |s: &mut App| {
                let next = (s.copies as i32 + delta).clamp(1, crate::jobs::MAX_COPIES as i32) as usize;
                s.copies = clamp_copies(next);
                s.touch();
            })
            .child(text(glyph.to_string()).font(type_::BODY).color(ink()).a11y_hidden())
    };
    let count = format!("×{}", s.copies);
    row()
        .key("copies-stepper")
        .gap(4.0)
        .center_y()
        .help(format!("Copies: {count}"))
        .child(text("Copies".to_string()).key("copies-caption").font(type_::LABEL).color(dim()))
        .child(step("−", -1, "copies-minus", "Fewer copies"))
        .child(
            text(count.clone())
                .key("copies-count")
                .label(format!("Copies: {count}"))
                .help(format!("Copies: {count}"))
                .font(type_::BODY)
                .color(ink())
                .w(26.0)
                .align(rune::Align::Center),
        )
        .child(step("+", 1, "copies-plus", "More copies"))
}

/// The quick Feed key (pocket only; the dock hides it on a label printer): pushes about 10 mm
/// of paper out, refused while offline or busy.
pub(crate) fn feed_button(s: &App) -> El {
    let offline = !matches!(s.link, Link::Online(_));
    let busy = s.printing.is_busy();
    let disabled = offline || busy;
    row().key("feed-button").child(
        Button::new(FEED_LABEL)
            .variant(ButtonVariant::Ghost)
            .disabled(disabled)
            .help(if offline { OFFLINE_HELP } else if busy { BUSY_LABEL } else { "Feed about 10 mm of paper" })
            .on_press(|s: &mut App| {
                s.feed(protocol::TEAR_OFF_DOTS);
                s.touch();
            })
            .build(kit()),
    )
}

/// The label on the hero key while a job runs. Shared so the key and the feed tooltip never drift.
pub(crate) const BUSY_LABEL: &str = "Printing…";

/// Which way the connected printer and the ticket on the paper disagree, if they do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrinterMismatch {
    /// A Label printer is online, but the current view cannot print on a label: a pocket
    /// theme on the Text tab, or the Codes or Terminal tab. Image is not listed: a picture
    /// does print on a label, so it never mismatches this way.
    LabelPrinterPocketTicket,
    /// A Pocket printer is online, but the Text tab carries a label theme.
    PocketPrinterLabelTicket,
}

/// The smart mismatch between the online printer and what is on the paper, if any. Offline
/// (and a ticket that matches the connected printer) is no mismatch: there is nothing to
/// switch and the Print key's own refusal already says why a key is greyed.
pub(crate) fn printer_mismatch(s: &App) -> Option<PrinterMismatch> {
    if label_online(s) {
        let cannot_print_on_label = match s.mode {
            Mode::Text => s.theme.target() != render::Target::Label,
            Mode::Codes | Mode::Terminal => true,
            Mode::Image => false,
        };
        if cannot_print_on_label {
            return Some(PrinterMismatch::LabelPrinterPocketTicket);
        }
        return None;
    }
    if matches!(s.link, Link::Online(_))
        && !s.on_a_label_printer()
        && s.mode == Mode::Text
        && s.theme.target() == render::Target::Label
    {
        return Some(PrinterMismatch::PocketPrinterLabelTicket);
    }
    None
}

/// The warm action banner above the dock when the ticket and the online printer disagree:
/// it names the mismatch in one line and offers the one-click switch to the connected
/// printer's themes. Amber border and tint only — the words stay in ink.
pub(crate) fn printer_mismatch_banner(s: &App) -> Option<El> {
    let (message, button_label, button_key, to_label) = match printer_mismatch(s)? {
        PrinterMismatch::LabelPrinterPocketTicket => (
            "Label printer (DP-L13) connected — this ticket is for the 58mm Pocket roll.",
            "Switch to Label themes",
            "switch-to-label-themes",
            true,
        ),
        PrinterMismatch::PocketPrinterLabelTicket => (
            "Pocket printer connected — this ticket is for the Label (DP-L13) tag.",
            "Switch to Pocket themes",
            "switch-to-pocket-themes",
            false,
        ),
    };
    Some(
        row()
            .key("printer-mismatch-banner")
            .w_full()
            .gap(8.0)
            .center_y()
            .px(12.0)
            .py(8.0)
            .radius(10.0)
            .fill(amber().alpha(0.12))
            .border(1.0, amber().alpha(0.45))
            .child(
                text(message.to_string())
                    .font(type_::BODY)
                    .color(ink())
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                Button::new(button_label)
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut App| s.switch_to_target_themes(to_label))
                    .build(kit())
                    .key(button_key),
            ),
    )
}

/// The centered Print Action Dock under the printer: quick copies and quick feed (pocket only)
/// and the hero Print key. Printers now live in the top bar, so the old footer's pill, caret and
/// embedded printers panel are gone.
pub(crate) fn atelier_action_dock(s: &App) -> El {
    let label = if s.printing.is_busy() { BUSY_LABEL } else { "Print" };
    let mut dock = row()
        .key("stage-footer")
        .gap(6.0)
        .center_y()
        .items_center()
        .padding(4.0)
        .px(6.0)
        .radius(24.0)
        .fill(panel().alpha(0.72))
        .border(1.0, Color::WHITE.alpha(0.08))
        .flex_wrap();
    // Copies and the quick Feed are pocket hardware truth: a label printer prints one tag at a
    // time and has no 10 mm of roll to push out, so the dock keeps only the hero Print key there.
    if !s.on_a_label_printer() {
        dock = dock.child(copies_stepper(s)).child(feed_button(s));
    }
    dock = dock.child(hero_button(s, label.to_string(), false));
    dock
}

/// The stage, and TK floating over the window below it (`None` while he has no room or no
/// place): the scene is one element, his layer another, so `view` can pin him over everything.
pub(crate) fn paper(s: &App, drop_h: Option<f32>, stage_w: Option<f32>, gaze: (f32, f32), tk_room: Option<WindowRoom>) -> (El, Option<El>) {
    let has_paper = matches!((&s.preview, &s.composed), (Some(_), Ok(_)));
    // A full printer case (and its slit effects) only appears from Online onward. While Offline
    // on a pocket printer a dimmed silhouette stays under the ticket so it does not float in
    // empty space; Connecting keeps just the ticket and the ghost.
    let case_visible = matches!(s.link, Link::Online(_));
    let silhouette = matches!(s.link, Link::Offline) && !s.on_a_label_printer();
    let turned = has_paper && s.preview_turned();
    // A long ticket is scaled down to fit whole on the stage, never below half size; while a part
    // is being typed on it goes back to full size, and the sheet's window keeps the size it had
    // when the box opened (`App::ticket_height`), so typing cannot move the machine.
    let ticket_h = s.ticket_height();
    let (fit, group_k, frame_h) = stage_fit(s, drop_h, stage_w);
    // How much room the printer and its ticket have, to shrink the printer when the ticket is long:
    // the scene's own room inside the drop zone (`scene_room`), with the frame's 8 pt clearance —
    // the zone also holds the canvas header now, so its whole height would overestimate the room.
    let room = scene_room(s, drop_h).map(|h| h - 8.0).unwrap_or(f32::MAX);
    // On a wide stage with no ticket the printer talks from beside its case, so the space above the
    // slit stays free for the ticket that will come; a narrow stage keeps the bubble over the slit.
    let beside = s.preview.is_none() && stage_w.is_some_and(|w| w - 2.0 * STAGE_PAD >= GHOST_SIDE_MIN_W);
    let w_px = preview_w(s);
    let sheet = match (&s.preview, &s.composed) {
        (Some(image), Ok(bitmap)) => {
            let full = render::preview_height(bitmap) as f32;
            let mut paper = el().key("paper").w(w_px).pixels(image.pixels());
            if s.mode == Mode::Image && s.on_a_label_printer() && !s.printing.is_busy() {
                let (shown_w, shown_h) = (w_px * fit, full * fit);
                paper = paper.on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                    if d.phase == Phase::Move {
                        let c = s
                            .pic_opts
                            .crop
                            .get_or_insert(render::Crop::centered(30.0 / 14.0));
                        crop_drag(c, d.dx, d.dy, shown_w, shown_h);
                        s.touch();
                        tx.instant();
                    }
                });
            }
            if s.fx_on && s.printing.done_at().is_some_and(|t| s.clock - t < 2.2) {
                let t0 = s.printing.done_at().unwrap_or(0.0) as f32;
                paper = paper.child(fx::slot(fx::SPARKLES, [t0, 16.0, 9.0, fx::WHITE]).absolute(0.0, 0.0).size(w_px, full).effect_bleed(30.0));
            }
            if !s.printing.is_busy() && s.mode == Mode::Text {
                paper = paper.child(write_layer(s, full, turned));
                // Handles are added last so a pictogram the user pinned over a field wins the
                // press; everywhere else the field outlines still open their write boxes.
                paper = paper.child(icon_layer(s, full, fit));
            }
            // An empty Codes sheet is the code box: pressing it writes the code text on the paper,
            // like the panel's own text area (the box stays up while the code is typed).
            if !s.printing.is_busy()
                && s.mode == Mode::Codes
                && (s.editing.as_deref() == Some("_code") || s.regions.iter().any(|r| r.key == "_code"))
            {
                paper = paper.child(code_write_layer(s, full));
            }
            let inner = if s.printing.is_busy() && s.fx_on {
                // The ticket is pushed out of the printer as the job goes: only the band that has left
                // the slit shows. That band is the foot of the ticket, its bottom edge on the slit, so
                // the sheet reads as fed out of the machine instead of as a window sliding over it.
                // The paper is taller than its window; `justify_end` pins its foot to the bottom and
                // the part still inside the printer overflows above, where the clip cuts it.
                let shown = rise_height(full, s.printing.progress());
                col().w(w_px).h(shown).clip_rounded(0.0).justify_end().child(paper)
            } else {
                paper
            };
            if fit < 0.999 {
                // The layout box shrinks with the picture, so the scroll window stops guessing.
                col().w(w_px * fit).h(full * fit).clip_rounded(0.0).child(inner.scale(fit).origin(0.0, 0.0))
            } else {
                inner
            }
        }
        _ if beside => col(),
        _ => ghost_paper(s, gaze),
    };
    // A picture is being pulled out of the gallery: the preview lights up as the place to drop it.
    let dragging = s.drag.as_ref().is_some_and(|d| d.travel >= crate::app::DRAG_MIN);
    let armed = dragging && s.over_stage;
    // Where a dragged picture is let go to print: the ticket and the printer, not the gallery.
    // Three layers, painted in this order: the printer's body at the bottom, the ticket standing
    // out of its slit (pinned so its bottom edge sits on the slit, over the body), and the effects
    // on top of both. A bubble for the empty state stays above the printer instead.
    // A label printer has a scene of its own: the case turned so its slot faces right, the tag
    // coming out of it (`label_stage`). With nothing to put there it keeps the pocket layout. The
    // pocket scene is untouched: the printer and its ticket are one group, so a sideways theme can
    // turn all of it, and the turn (and the change of scale) is animated by Rune because the group
    // keeps its key.
    let side_by_side = label_stage_draws_controls(s.on_a_label_printer(), has_paper);
    let shown_ticket_h = ticket_h * fit;
    let k = if turned || side_by_side {
        1.0
    } else if has_paper && room.is_finite() {
        // The ticket's fit is never traded away to close a gap: only the case gives way, and it
        // gives way to the stage's width as well as to the height the ticket leaves.
        machine_scale(room, shown_ticket_h, stage_w.unwrap_or(f32::MAX))
    } else {
        1.0
    };
    let ticket_floor = if has_paper { (MACHINE_H - SLIT_FRONT) * k } else { MACHINE_H - 14.0 };
    // The scene's own height inside the centred column below: the pair's scaled height on a label
    // stage, the turned group's visual height (its layout box is `frame_h` tall by `MACHINE_W`
    // wide, turned a quarter turn), and the pocket scene's height from `pocket_scene_h`. The
    // column's height is the header, this scene and the fixed gap between them, so the drop zone
    // centres the whole group instead of leaving the stage's slack above the ticket.
    let label_k = label_scene_k(scene_room(s, drop_h), stage_w, label_pair_w(w_px));
    let scene_h = if side_by_side {
        LABEL_CASE_H * label_k
    } else if turned {
        MACHINE_W * group_k
    } else {
        pocket_scene_h(has_paper, beside, s.editing.is_some(), shown_ticket_h, ticket_floor, MACHINE_H * k, scene_room(s, drop_h))
    };
    let group = if side_by_side {
        label_stage(s, armed, sheet, label_k, case_visible)
    } else {
        // The group's own frame, not the stage's full width: `drop_zone`'s `items_center` then gives
        // it a left pad equal to its right one for a plain ticket, a long one and a turned label.
        let group_w = stage_group_w(MACHINE_W * k, w_px * fit);
        let mut pocket = col().key("stage-group").w(group_w);
        // Only a connected printer has a full body and slit effects; offline, a dimmed
        // silhouette still anchors the paper. The sheet is pinned to the group's foot
        // independently of those layers, so swapping them moves nothing the user writes on.
        if case_visible {
            pocket = pocket.child(at_machine(printer_body(s, armed), k));
        } else if silhouette {
            pocket = pocket.child(at_machine(printer_silhouette(s), k));
        }
        pocket = pocket.child(
            col()
                .items_center()
                .justify_end()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(ticket_floor))
                // While a part is written on, the sheet must not stick to the bottom of its window:
                // a line that grows would push the box up from under the caret. It scrolls instead.
                .child(col().items_center().child(sheet).scroll(ScrollSpec { stick_bottom: s.editing.is_none() }).shrink().min_h(0.0)),
        );
        if case_visible {
            pocket = pocket.child(at_machine(if k < 0.999 { col() } else { printer_fx(s, armed) }, k));
        }
        if turned {
            // The turned pocket keeps its `frame_h` layout box inside a wrapper exactly as tall
            // as the group looks turned (`scene_h`): the wrapper centres the layout box, and the
            // turn keeps the visual centre, so the centred column sees the group's real height.
            let turned_group = pocket.w(MACHINE_W).h(frame_h).scale(group_k).rotate(-std::f32::consts::FRAC_PI_2);
            col().w_full().h(scene_h).items_center().justify_center().child(turned_group)
        } else {
            // The group's height is the scene's own (`pocket_scene_h`), not the drop zone's: the
            // centred column below splits the stage's leftover height evenly above the header and
            // below the case. The pad comes from `stage_pads` rather than from a fixed inset, so
            // the frame is centred for real — first frame (no layout yet) falls back to the
            // stage's own padding.
            let (left, _) = stage_pads(stage_w.unwrap_or(group_w + 2.0 * STAGE_PAD), group_w);
            pocket.h(scene_h).self_start().ml((left - STAGE_PAD).max(0.0)).scale(1.0).rotate(0.0)
        }
    };
    // The drop zone holds the canvas header and the scene as one column, centred in the space
    // above the dock: the fixed `HEADER_SCENE_GAP` keeps the header close over the ticket (or the
    // case, or the label pair) instead of glued to the top of the stage, and `justify_center`
    // splits whatever height the column does not fill above and below the whole group. The
    // column is full width so the pocket group's `ml` pad above still measures from the stage's
    // inner edge, and the header centres in it as it did in the stage frame.
    let mut centred = col()
        .w_full()
        .items_center()
        .gap(HEADER_SCENE_GAP)
        .child(title_card(s, fit))
        .child(group);
    // The empty state's beside ghost is pinned to this column's own box, not to the drop zone's:
    // the column's bottom edge is the scene's bottom (the machine's foot), which `justify_center`
    // raises off the zone's bottom by half the spare height. Pinned children are out of flow, so
    // it adds no row and no gap; its `GHOST_SIDE_LIFT` stays measured from the foot it talks to.
    if beside {
        centred = centred.child(ghost_beside(s, gaze).key("ghost-beside"));
    }
    let mut drop_zone = col()
        .key("stage")
        .w_full()
        .grow(1.0)
        .min_h(MACHINE_H * MACHINE_MIN)
        .items_center()
        .justify_center()
        .child(centred);
    // With a ticket on the paper the ghost floats round it: above the printer and the ticket in z,
    // but always outside the ticket's rectangle, so no ink is covered. A turned ticket lies across
    // the stage and leaves it no room; a label's sheet is not centred on its case, so the round of
    // spots does not describe where it stands; a stage too narrow for every spot simply goes without.
    // His room is not the stage's box any more but the window below the top bar (`WindowRoom`,
    // read by `view`): the layer built here is pinned over the whole scene by `view`, after it.
    let mut tk: Option<El> = None;
    if has_paper && !turned && !armed {
        if let (Some(sw), Some(dh), Some(wr)) = (stage_w, drop_h, tk_room) {
            let WindowRoom { window: (_, _, ww, wh), top, stage_at: (sx, sy) } = wr;
            let (w, h) = (sw - 2.0 * STAGE_PAD, dh);
            let tw = preview_w(s) * fit;
            // The centred column's top inside the drop zone, and the scene's top under the header
            // and its gap: the ticket's rect below runs from the column's top, header included, so
            // no resting spot lands on the header either.
            let header_h = canvas_header_h(s);
            let column_top = scene_top_in_drop(dh, header_h, scene_h);
            let scene_top = column_top + header_h + HEADER_SCENE_GAP;
            let (ticket, case_right) = if side_by_side {
                // Label stage: the turned case with the tag out of its slot, centred on the stage
                // box. TK stands beside it on the same resting spots; nothing is cut out of the
                // room, so the tag and the case keep their places.
                let pair_w = label_pair_w(preview_w(s));
                let pair_left = (w - pair_w * label_k) / 2.0;
                let ticket = (pair_left, column_top, pair_w * label_k, LABEL_CASE_H * label_k + header_h + HEADER_SCENE_GAP);
                let (case_x, _case_y) = label_case_origin();
                let case_right = pair_left + (case_x + LABEL_CASE_W) * label_k;
                (ticket, case_right)
            } else {
                let shown = shown_ticket_h.min((scene_h - ticket_floor).max(0.0));
                let paper_top = scene_top + scene_h - ticket_floor - shown;
                let ticket = ((w - tw) / 2.0, column_top, tw, paper_top + shown - column_top);
                let case_right = w / 2.0 + MACHINE_W * k / 2.0;
                (ticket, case_right)
            };
            let (line, typing) = s.ghost_line_shown();
            // The card takes the room the stage leaves beside the paper, up to its widest: a
            // narrow window gets a taller, narrower bubble rather than a clipped one.
            let max_text = ((w - tw) / 2.0 - GHOST_GAP - GHOST_EDGE - 2.0 * GHOST_PAD_X - 1.0).min(GHOST_TEXT_W);
            let talk = Talk::new(&line, typing, max_text);
            let stack = (talk.w.max(GHOST_BODY_W), talk.h + GHOST_TAIL_GAP + GHOST_BODY_H);
            // TK's room: the window under the top bar. The Print key lives in the centered Print
            // Action Dock (`atelier_action_dock`, key `stage-footer`) under the scene, not over
            // the stage, so no rectangle is cut out of the room; it goes with the stage into
            // window points.
            let room = Room {
                rect: (0.0, top, ww, (wh - top).max(0.0)),
                print: None,
            };
            // The resting spots are the stage's own (the ticket and the case stand there); they
            // are carried out into the room, where a spot already inside it — every one of them,
            // the stage sitting under the bar — stays exactly where it was put.
            let in_window = |(x, y): (f32, f32)| (x + sx, y + sy);
            // A place the user dragged it to wins over the round of spots; the next drift clears it.
            let place = match s.ghost_at {
                Some(at) => GhostPlace::Whole(room.clamp(at, stack)),
                None => match ghost_place(s.ghost_spot, (w, h), stack, ticket, case_right) {
                    GhostPlace::Whole(at) => GhostPlace::Whole(room.clamp(in_window(at), stack)),
                    GhostPlace::Face(at) => GhostPlace::Face(room.clamp(in_window(at), (GHOST_BODY_W, GHOST_BODY_H))),
                    GhostPlace::Hidden => GhostPlace::Hidden,
                },
            };
            let flying = match place {
                GhostPlace::Whole((x, y)) => Some((ghost_flying(s, gaze, Some(&talk), (x, y), room, stack), x, y)),
                GhostPlace::Face((x, y)) => Some((ghost_flying(s, gaze, None, (x, y), room, (GHOST_BODY_W, GHOST_BODY_H)), x, y)),
                GhostPlace::Hidden => None,
            };
            tk = flying.map(|(ghost, x, y)| {
                el().key("tk-room")
                    .pin(Some(0.0), Some(top), Some(0.0), Some(0.0))
                    .child(ghost.pin(Some(x), Some(y), None, None))
            });
        }
    }
    // Nothing overlays the stage here: the controls are the centered Print Action Dock
    // (`atelier_action_dock`, key `stage-footer`) that `paper()` renders under the scene for
    // both layouts, with the write bar (when the theme needs it) between the scene and that
    // dock. Dragging over the stage only arms the drop target.
    if armed {
        // A picture lands on the preview; a theme tile dressed the text and prints it.
        let what = if s.drag.as_ref().is_some_and(|d| d.theme.is_some()) { "Let go to print" } else { "Let go to preview" };
        drop_zone = drop_zone.child(row().absolute(0.0, 0.0).w_full().h(48.0).center().child(text(what.to_string()).font(type_::TITLE).color(coral())));
    }
    let write_bar_el = if has_paper && !s.printing.is_busy() { write_bar(s) } else { None };
    let mut stage = col()
        .key("stage-frame")
        .w_full()
        .grow(1.0)
        // The stage is what gives way in the row: the printer's case and the turned label pair
        // inside it are wide, and a min width taken from their content would push the settings
        // column past the window's right edge (the Scan key was cut off).
        .min_w(0.0)
        .min_h(0.0)
        .padding(18.0)
        // No bottom padding: the dock ends at the frame's bottom edge, so the centred group, the
        // write bar and the dock below it read as one column instead of two scenes in a tall stage.
        .pb(0.0)
        .gap(12.0)
        .items_center();
    // No frame of its own: the page is the panel now. Only a drag over the stage lights the coral
    // "armed" face, so the drop target is still unmistakable.
    if armed {
        stage = stage.gradient(coral().alpha(0.16), pink().alpha(0.10)).border(2.0, coral());
    }
    // The canvas header travels inside the drop zone, centred with the scene (see `centred`
    // above); the frame's own children are the zone, then what stands between it and the dock.
    stage = stage.child(drop_zone);
    // The write bar, when the theme has parts no box on the paper can hold, stands between the
    // scene and the Print Action Dock — on a label scene as on a pocket one — never under the
    // Print key and never over the case or the tag: it is a flow child, so the case, the label
    // and the bar above it keep their own rows.
    if let Some(bar) = write_bar_el {
        stage = stage.child(bar);
    }
    // Smart mismatch: when the ticket cannot print on the online printer, the warm banner
    // sits directly above the dock with the one-click switch to that printer's themes.
    if let Some(banner) = printer_mismatch_banner(s) {
        stage = stage.child(banner);
    }
    // One centered Print Action Dock under the scene for both layouts.
    stage = stage.child(atelier_action_dock(s));
    // The printing states live under the stage now that the big Print button is a top-bar pill.
    // `min_w(0.0)`: the scene is the row's soft child. Without it its min width is its content's —
    // the 600 pt printer case, the turned label pair — and the row, which cannot shrink the three
    // fixed columns, grew past the window and had the settings column clipped at its right edge.
    let mut out = col().w_full().grow(1.0).min_h(0.0).min_w(0.0).gap(stage_foot_gap()).child(stage);
    if s.printing.is_busy() {
        out = out.child(Progress::new(Some(s.printing.progress())).build(kit()));
    }
    if let Some(e) = s.error.clone() {
        out = out.child(error_banner(s, e));
    }
    (out, tk)
}

/// Move the crop window by dragging the picture on the paper: the window moves the opposite way
/// (pulling the picture pulls what is shown with it). The result is clamped to [0, 1].
pub(crate) fn crop_drag(c: &mut render::Crop, dx: f32, dy: f32, w: f32, h: f32) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    c.x = (c.x - dx / w).clamp(0.0, 1.0);
    c.y = (c.y - dy / h).clamp(0.0, 1.0);
}

/// The empty Codes sheet is one big box for the code: a press starts the code text on the paper,
/// and the box stays up while the first characters turn the blank sheet into the real code.
pub(crate) fn code_write_layer(s: &App, full: f32) -> El {
    let w_px = preview_w(s);
    let mut layer = col().absolute(0.0, 0.0).size(w_px, full);
    if s.editing.is_some() {
        layer = layer.on_press(|s: &mut App| s.stop_editing());
    }
    let (x, y) = (render::PAPER_MARGIN as f32, render::TEETH as f32);
    let (w, h) = ((crate::protocol::WIDTH_DOTS - 2 * render::PAPER_MARGIN) as f32, full - render::TEETH as f32);
    if s.editing.as_deref() == Some("_code") {
        let k = style::paper_kit();
        let mut font = k.ty.ui_compact;
        font.size = 22.0;
        font.line_height = 30.0;
        let ink = k.c.text_base;
        let input = rune::text_input(&s.code_text, font)
            .on_input_key(print_key)
            .key("input")
            .w_full()
            .color(ink)
            .placeholder("A link, some text, or digits for EAN-13", k.c.text_faint)
            .caret(ink, k.selection())
            .on_edit(|s: &mut App| &mut s.code_text)
            .on_input_change(|s: &mut App, _| s.touch());
        layer = layer.child(el().key("region-code").absolute(x, y).size(w, h).radius(4.0).border(1.0, coral()).fill(style::paper()).child(input));
    } else {
        layer = layer.child(el().key("region-code").role("button").label("Edit code").absolute(x, y).size(w, h).radius(4.0).border(1.0, coral().alpha(0.3)).on_press(|s: &mut App| s.edit_region("_code")));
    }
    layer
}

/// The picture being dragged out of the gallery, following the pointer. It does not take presses,
/// so the drag it belongs to carries on.
pub(crate) fn drag_ghost(s: &App) -> Option<El> {
    let (d, (x, y)) = (s.drag.as_ref()?, s.pointer?);
    if d.travel < crate::app::DRAG_MIN {
        return None;
    }
    let tile = el().key("drag-ghost").size(THUMB, THUMB).radius(12.0).fill(Color::BLACK.alpha(0.5)).opacity(0.94).rotate(0.07).shadow(10.0, 26.0, Color::BLACK.alpha(0.6));
    let thumb = match d.theme {
        Some(theme) => s.theme_thumbs.get(&theme),
        None => s.gallery.thumbs.get(&d.path),
    };
    let tile = match thumb {
        Some(image) => tile.pixels_fit(image.pixels(), SurfaceFit::Fit),
        None => tile,
    };
    Some(tile.absolute(x - THUMB / 2.0, y - THUMB / 2.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Printing;
    use rune::Runtime;
    use std::collections::BTreeMap;

    /// Build the real headless view at one window size and settle it for a few frames.
    fn scene(width: f32, setup: impl FnOnce(&mut App)) -> Runtime<App> {
        scene_sized(width, 940.0, setup)
    }

    /// The same headless view at an explicit window height, for tests that compare a short and a
    /// tall window.
    fn scene_sized(width: f32, height: f32, setup: impl FnOnce(&mut App)) -> Runtime<App> {
        let mut app = App::default();
        // Clean UI state, independent of the restored settings (the setup may reopen the drawer).
        app.drawer_open = false;
        app.collapsed_families.clear();
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        app.images = Some(rune::ImageCache::new(waker));
        setup(&mut app);
        let mut rt = Runtime::new(app, crate::ui::view, (width, height), rune::Env::new(false, 1.0));
        for _ in 0..3 {
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("no element keyed {key} in the headless tree"))
            .rect
    }

    fn named(rt: &Runtime<App>) -> BTreeMap<String, [f32; 4]> {
        let mut m = BTreeMap::new();
        for e in rt.elements() {
            if let Some(key) = e.key {
                m.entry(key).or_insert(e.rect);
            }
        }
        m
    }

    fn has_key(rt: &Runtime<App>, key: &str) -> bool {
        rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
    }

    fn has_text(rt: &Runtime<App>, text: &str) -> bool {
        rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref() == Some(text))
    }

    fn center_of(rt: &Runtime<App>, key: &str) -> (f32, f32) {
        let r = rect(rt, key);
        (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
    }

    fn click_at(rt: &mut Runtime<App>, at: (f32, f32)) {
        rt.pointer_down(at.0, at.1);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(at.0, at.1);
        rt.frame(1.0 / 60.0);
    }

    fn element_with(rt: &Runtime<App>, key: &str) -> rune::ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element keyed {key} in the headless tree"))
    }

    /// Let a hover/press animation run its course, as the top-bar tests do.
    fn settle(rt: &mut Runtime<App>) {
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    }

    #[test]
    fn canvas_header_holds_reset_whole_inside_its_bar() {
        for width in [1140.0, 1280.0, 1600.0] {
            let rt = scene(width, |s| {
                s.drawer_open = false;
                s.text = rune::TextEdit::new("Write me");
                s.refresh();
            });
            let header = rect(&rt, "canvas-header");
            let reset = rect(&rt, "stage-reset");
            assert!(header[2] > 0.0 && header[3] > 0.0, "@{width}: the canvas header has no box");
            // The bar's 12 pt horizontal and 6 pt vertical padding contain Reset whole.
            assert!(reset[0] >= header[0] + 12.0 - 0.75, "@{width}: Reset starts outside the header padding: {:?} in {:?}", reset, header);
            assert!(reset[0] + reset[2] <= header[0] + header[2] - 12.0 + 0.75, "@{width}: Reset is clipped at the right edge: {:?} in {:?}", reset, header);
            assert!(reset[1] >= header[1] + 6.0 - 0.75, "@{width}: Reset starts above the header padding: {:?} in {:?}", reset, header);
            assert!(reset[1] + reset[3] <= header[1] + header[3] - 6.0 + 0.75, "@{width}: Reset is clipped at the bottom: {:?} in {:?}", reset, header);
            // Its visible word is whole inside the button, and no ancestor clip cuts it.
            let els = rt.elements();
            let reset_path = els.iter().find(|e| e.key.as_deref() == Some("stage-reset")).unwrap().path.clone();
            let prefix = format!("{reset_path}/");
            let label = els
                .iter()
                .find(|e| !e.exiting && e.path.starts_with(&prefix) && e.text.as_deref() == Some("Reset"))
                .expect("the Reset button lost its visible word");
            assert!(label.rect[0] >= reset[0] - 0.75 && label.rect[0] + label.rect[2] <= reset[0] + reset[2] + 0.75,
                "@{width}: the Reset word leaves its button: {:?} in {:?}", label.rect, reset);
            assert!(label.visible[2] >= label.rect[2] - 0.75 && label.visible[3] >= label.rect[3] - 0.75,
                "@{width}: the Reset word is clipped: visible {:?} of {:?}", label.visible, label.rect);
        }
        // Reset answers a real press: a dirty ticket is cleared back to the theme's sample.
        let mut rt = scene(1140.0, |s| {
            s.drawer_open = false;
            s.text = rune::TextEdit::new("Something typed");
            s.refresh();
        });
        assert_eq!(rt.state.text.display().0, "Something typed");
        let at = center_of(&rt, "stage-reset");
        click_at(&mut rt, at);
        assert_eq!(rt.state.text.display().0, render::Theme::Plain.sample(), "Reset did not clear the ticket");
    }

    #[test]
    fn canvas_header_measures_pocket_and_label_tickets() {
        let mut pocket = App::default();
        pocket.composed = Ok(protocol::Bitmap::blank_at(protocol::WIDTH_DOTS, 240));
        let cm = render::length_cm(pocket.composed.as_ref().unwrap());
        assert_eq!(measurement_badge(&pocket, 0.93), format!("{cm:.1} cm · fit 93%"));
        let label = App { preferred_kind: Some(protocol::Kind::Label), ..App::default() };
        assert_eq!(measurement_badge(&label, 0.5), "30×14 mm · 100%");

        let rt = scene(1140.0, |s| {
            s.drawer_open = false;
            s.preferred_kind = Some(protocol::Kind::Label);
            s.set_theme(render::Theme::LabelName);
            s.text = rune::TextEdit::new("Label");
            s.refresh();
        });
        assert!(has_text(&rt, "30×14 mm · 100%"), "the label header lost its millimetre badge");
        let header = rect(&rt, "canvas-header");
        let reset = rect(&rt, "stage-reset");
        assert!(reset[0] + reset[2] <= header[0] + header[2] - 12.0 + 0.75,
            "label header clips Reset: {:?} in {:?}", reset, header);
    }

    #[test]
    fn action_dock_hides_copies_and_feed_on_a_label_printer() {
        let rt = scene(1140.0, |s| {
            s.preferred_kind = Some(protocol::Kind::Label);
            s.set_theme(render::Theme::LabelName);
            s.text = rune::TextEdit::new("Label");
            s.refresh();
        });
        assert!(rt.state.on_a_label_printer(), "the scene is a label printer");
        assert!(has_key(&rt, "stage-footer"), "the label stage has no action dock");
        assert!(!has_key(&rt, "copies-stepper"), "a label printer must hide the copies stepper");
        assert!(!has_key(&rt, "feed-button"), "a label printer must hide the pocket Feed key");
        assert!(has_key(&rt, "print"), "the dock lost its Print key on a label stage");
        let docks = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some("stage-footer")).count();
        assert_eq!(docks, 1, "the label stage builds the action dock exactly once");

        // Pocket keeps both pocket-only keys beside Print.
        let pocket = scene(1140.0, |s| {
            s.drawer_open = false;
            s.text = rune::TextEdit::new("Write me");
            s.refresh();
        });
        assert!(!pocket.state.on_a_label_printer(), "the pocket scene is not a label printer");
        assert!(has_key(&pocket, "copies-stepper"), "the pocket dock lost its copies stepper");
        assert!(has_key(&pocket, "feed-button"), "the pocket dock lost its Feed key");
        assert!(has_key(&pocket, "print"), "the pocket dock lost its Print key");
    }

    #[test]
    fn canvas_header_label_min_width_holds_a_long_theme_name_whole() {
        // A label preview is 252 pt wide; the header bar holds at least 380 pt so the name,
        // the millimetre badge, the star and Reset all fit whole, in that order, unclipped.
        let inside = |inner: [f32; 4], outer: [f32; 4]| {
            inner[0] >= outer[0] - 0.75
                && inner[1] >= outer[1] - 0.75
                && inner[0] + inner[2] <= outer[0] + outer[2] + 0.75
                && inner[1] + inner[3] <= outer[1] + outer[3] + 0.75
        };
        for theme in [render::Theme::LabelMeeting, render::Theme::LabelLuggage] {
            let rt = scene(1140.0, |s| {
                s.drawer_open = false;
                s.preferred_kind = Some(protocol::Kind::Label);
                s.set_theme(theme);
                s.text = rune::TextEdit::new("Label");
                s.refresh();
            });
            assert!(rt.state.on_a_label_printer(), "the scene is a label printer");
            let header = rect(&rt, "canvas-header");
            assert!(header[2] >= 380.0 - 0.75, "{theme:?}: header is {} pt wide, under the 380 minimum: {:?}", header[2], header);
            let badge_text = measurement_badge(&rt.state, 1.0);
            assert!(has_text(&rt, &badge_text), "{theme:?}: the header lost its badge {badge_text:?}");
            let els = rt.elements();
            let by_text = |text: &str| {
                let e = els
                    .iter()
                    .find(|e| !e.exiting && e.text.as_deref() == Some(text))
                    .unwrap_or_else(|| panic!("{theme:?}: no element with text {text:?}"));
                (e.rect, e.visible)
            };
            let (title, title_visible) = by_text(theme.name());
            let (badge, badge_visible) = by_text(&badge_text);
            let fav = rect(&rt, "stage-fav");
            let copy = rect(&rt, "export-copy-png");
            let save = rect(&rt, "export-save-png");
            let reset = rect(&rt, "stage-reset");
            for (what, r) in [("title", title), ("badge", badge), ("stage-fav", fav), ("Copy PNG", copy), ("Save PNG", save), ("Reset", reset)] {
                assert!(inside(r, header), "{theme:?}: {what} {:?} leaves the header {:?}", r, header);
            }
            // The name and the badge are drawn whole: nothing is clipped away by the bar.
            assert!(title_visible[2] >= title[2] - 0.75 && title_visible[3] >= title[3] - 0.75,
                "{theme:?}: the name {:?} is clipped to {:?} inside {:?}", title, title_visible, header);
            assert!(badge_visible[2] >= badge[2] - 0.75 && badge_visible[3] >= badge[3] - 0.75,
                "{theme:?}: the badge {:?} is clipped to {:?} inside {:?}", badge, badge_visible, header);
            // Left to right, no two of them sit on each other.
            assert!(title[0] + title[2] <= badge[0] + 0.75, "{theme:?}: title {:?} crowds the badge {:?}", title, badge);
            assert!(badge[0] + badge[2] <= fav[0] + 0.75, "{theme:?}: badge {:?} crowds the star {:?}", badge, fav);
            assert!(fav[0] + fav[2] <= copy[0] + 0.75, "{theme:?}: star {:?} crowds Copy PNG {:?}", fav, copy);
            assert!(copy[0] + copy[2] <= save[0] + 0.75, "{theme:?}: Copy PNG {:?} crowds Save PNG {:?}", copy, save);
            assert!(save[0] + save[2] <= reset[0] + 0.75, "{theme:?}: Save PNG {:?} crowds Reset {:?}", save, reset);
        }
    }

    #[test]
    fn canvas_header_tagline_shows_on_themed_tickets_and_never_on_plain() {
        // Plain: no tagline line, so the header keeps its one-line height.
        let plain = scene(1140.0, |s| {
            s.drawer_open = false;
            s.text = rune::TextEdit::new("Write me");
            s.refresh();
        });
        assert!(!has_key(&plain, "canvas-tagline"), "Plain grew a tagline line");
        let plain_header = rect(&plain, "canvas-header");

        // Receipt: its tagline sits inside the header as its own line, clear of Reset,
        // and the header grows by that line over the plain one.
        let themed = scene(1140.0, |s| {
            s.drawer_open = false;
            s.set_theme(render::Theme::Receipt);
            s.refresh();
        });
        let tagline = render::Theme::Receipt.tagline();
        assert!(!tagline.is_empty(), "the test theme needs a tagline");
        assert!(has_text(&themed, tagline), "the themed header lost its tagline {tagline:?}");
        let header = rect(&themed, "canvas-header");
        let line = rect(&themed, "canvas-tagline");
        assert!(line[0] >= header[0] - 0.75
            && line[1] >= header[1] - 0.75
            && line[0] + line[2] <= header[0] + header[2] + 0.75
            && line[1] + line[3] <= header[1] + header[3] + 0.75,
            "the tagline {:?} leaves the header {:?}", line, header);
        let reset = rect(&themed, "stage-reset");
        assert!(line[1] >= reset[1] + reset[3] - 0.75, "the tagline {:?} sits on Reset {:?}", line, reset);
        assert!(header[3] > plain_header[3] + 8.0, "the tagline line added no height: themed {:?} plain {:?}", header, plain_header);

        // Outside Text mode the theme is not the ticket on show, so no tagline either.
        let codes = scene(1140.0, |s| {
            s.drawer_open = false;
            s.set_theme(render::Theme::Receipt);
            s.mode = Mode::Codes;
            s.refresh();
        });
        assert!(!has_key(&codes, "canvas-tagline"), "Codes grew a tagline line");
    }

    #[test]
    fn action_dock_disables_print_and_feed_offline_without_the_press_the_pill_line() {
        let mut rt = scene(1140.0, |s| {
            s.drawer_open = false;
        });
        assert!(matches!(rt.state.link, Link::Offline));
        assert!(!has_text(&rt, crate::voice::no_printer()), "the old press-the-pill line is rendered");
        assert!(!has_text(&rt, "PRINTERS"), "the embedded printers panel is rendered");
        let els = rt.elements();
        let print = els.iter().find(|e| e.key.as_deref() == Some("print")).expect("the hero Print key is missing");
        assert_eq!(print.help.as_deref(), Some(OFFLINE_HELP), "offline Print points at the top bar");
        let feed_wrap = els.iter().find(|e| e.key.as_deref() == Some("feed-button")).expect("the Feed key is missing");
        let feed_prefix = format!("{}/", feed_wrap.path);
        let feed = els.iter().find(|e| e.path.starts_with(&feed_prefix) && e.role == "button").expect("the Feed button is missing");
        assert_eq!(feed.help.as_deref(), Some(OFFLINE_HELP), "offline Feed points at the top bar");

        // Both keys are inert offline: a click changes neither the job state nor the error.
        let at = center_of(&rt, "print");
        click_at(&mut rt, at);
        let at = center_of(&rt, "feed-button");
        click_at(&mut rt, at);
        assert!(rt.state.error.is_none(), "an offline click produced an error: {:?}", rt.state.error);
        assert_eq!(rt.state.printing, Printing::Idle, "an offline click started a job");
        assert!(!rt.state.printing.is_busy());
    }

    #[test]
    fn action_dock_print_shows_ctrl_p_and_printing_while_busy() {
        let rt = scene(1140.0, |s| {
            s.drawer_open = false;
            s.link = Link::Online("Mini Pocket Printer_BLE".into());
            s.text = rune::TextEdit::new("Hello");
            s.refresh();
        });
        let els = rt.elements();
        let print = els.iter().find(|e| e.key.as_deref() == Some("print")).expect("the hero Print key is missing");
        assert!(print.help.as_deref().is_some_and(|h| h.contains(App::print_shortcut_label())), "the Print hint is missing: {:?}", print.help);

        let busy = scene(1140.0, |s| {
            s.drawer_open = false;
            s.link = Link::Online("Mini Pocket Printer_BLE".into());
            s.printing = Printing::Running { progress: 0.4 };
        });
        assert!(has_text(&busy, BUSY_LABEL), "a busy Print key does not say Printing…");
        assert!(!has_text(&busy, crate::voice::no_printer()));
    }

    #[test]
    fn action_dock_copies_stepper_clamps_between_one_and_five() {
        let mut rt = scene(1140.0, |s| {
            s.drawer_open = false;
        });
        assert_eq!(rt.state.copies, 1);
        for _ in 0..8 {
            let at = center_of(&rt, "copies-plus");
            click_at(&mut rt, at);
        }
        assert_eq!(rt.state.copies, 5, "the dock stepper must stop at five copies");
        for _ in 0..8 {
            let at = center_of(&rt, "copies-minus");
            click_at(&mut rt, at);
        }
        assert_eq!(rt.state.copies, 1, "the dock stepper must stop at one copy");
    }

    #[test]
    fn action_dock_feed_sends_the_feed_command_when_online() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut rt = scene(1140.0, |s| {
            s.drawer_open = false;
            s.link = Link::Online("Mini Pocket Printer_BLE".into());
            s.cmd = Some(tx);
            s.text = rune::TextEdit::new("Hello");
            s.refresh();
        });
        let at = center_of(&rt, "feed-button");
        click_at(&mut rt, at);
        let Ok(crate::ble::Cmd::Print(job)) = rx.try_recv() else { panic!("the Feed key sent no job") };
        assert_eq!(job, protocol::feed_only(protocol::TEAR_OFF_DOTS), "the Feed key must send protocol::feed_only");
        assert!(rt.state.printing.is_busy(), "a feed job is tracked like a print");
    }

    #[test]
    fn label_write_bar_sits_between_the_scene_and_the_action_dock() {
        let rt = scene(1140.0, |s| {
            s.drawer_open = false;
            s.preferred_kind = Some(protocol::Kind::Label);
            s.link = Link::Online("DP-L13".into());
            s.set_theme(render::Theme::LabelName);
            s.text = rune::TextEdit::new("Label");
            s.refresh();
            // A label theme whose parts have no box on the 30 × 14 mm tag: the write bar shows.
            s.regions.clear();
        });
        let named = named(&rt);
        assert!(named.contains_key("write-bar"), "the label scene needs a write bar here");
        let group = *named.get("stage-group").expect("the label scene has no stage group");
        let dock = *named.get("stage-footer").expect("the label scene has no action dock");
        let bar = *named.get("write-bar").expect("the label scene has no write bar");
        assert!(bar[2] > 0.0 && bar[3] > 0.0, "the write bar has no box: {:?}", bar);
        // The flow order is scene, then write bar, then the Print Action Dock: the bar clears the
        // turned case and its tag above it and stays above the dock rather than under the Print key.
        assert!(bar[1] >= group[1] + group[3] - 1.0, "the write bar overlaps the case/label: bar {:?} group {:?}", bar, group);
        assert!(bar[1] + bar[3] <= dock[1] + 1.0, "the write bar sits below the dock: bar {:?} dock {:?}", bar, dock);
        assert!(dock[1] >= group[1] + group[3] - 1.0, "the dock overlaps the printer/ticket: dock {:?} group {:?}", dock, group);
        assert!(has_key(&rt, "copies-stepper") == false, "the label dock still shows copies");
    }

    #[test]
    fn short_plain_ticket_keeps_the_canvas_header_close_above_the_paper() {
        // The header travels with the scene now: on a short plain ticket the bare stage between
        // the header's foot and the paper's top edge must stay a tight gap, not the tall hole a
        // header glued to the top of the stage used to leave. Measured on the laid-out rects.
        for width in [1140.0, 1280.0] {
            let rt = scene(width, |s| {
                s.drawer_open = false;
                s.text = rune::TextEdit::new("First line\nSecond line\nThird line");
                s.refresh();
            });
            assert_eq!(rt.state.theme, render::Theme::Plain, "@{width}: the test ticket must be Plain");
            assert!(!has_key(&rt, "canvas-tagline"), "@{width}: Plain must not grow a tagline line");
            let header = rect(&rt, "canvas-header");
            let paper = rect(&rt, "paper");
            assert!(header[2] > 0.0 && header[3] > 0.0, "@{width}: the canvas header has no box: {:?}", header);
            assert!(paper[2] > 0.0 && paper[3] > 0.0, "@{width}: the paper has no box: {:?}", paper);
            let gap = paper[1] - (header[1] + header[3]);
            assert!(gap >= -0.75, "@{width}: the paper {:?} climbs into the header {:?}", paper, header);
            assert!(gap <= 24.0, "@{width}: {gap:.1} pt of bare stage separates the header {:?} from the paper {:?}", header, paper);
        }
    }

    #[test]
    fn canvas_header_height_matches_canvas_header_h_in_every_mode() {
        // `canvas_header_h` reserves the header's room inside the drop zone and shifts TK's rect,
        // so it must match what `title_card` really lays out: the 32 pt export tiles set the head
        // row in every mode (44 pt with its padding), beside the Text-only star, and only a themed
        // Text ticket adds the tagline line. A padding or row change in `title_card` must fail
        // here instead of silently moving the ticket's room.
        let cases: [(&str, fn(&mut App), bool); 5] = [
            ("Text Plain", |s| {
                s.text = rune::TextEdit::new("Hello");
                s.refresh();
            }, false),
            ("Text themed with tagline", |s| {
                s.set_theme(render::Theme::Receipt);
            }, true),
            ("Image", |s| {
                s.mode = Mode::Image;
                s.refresh();
            }, false),
            ("Codes", |s| {
                s.mode = Mode::Codes;
                s.refresh();
            }, false),
            ("Terminal", |s| {
                s.mode = Mode::Terminal;
                s.refresh();
            }, false),
        ];
        for (name, setup, tagline) in cases {
            let mut app = App::default();
            let waker: rune::Waker = std::sync::Arc::new(|| {});
            app.images = Some(rune::ImageCache::new(waker));
            app.drawer_open = false;
            setup(&mut app);
            let want = canvas_header_h(&app);
            let mut rt = Runtime::new(app, crate::ui::view, (1140.0, 940.0), rune::Env::new(false, 1.0));
            for _ in 0..3 {
                rt.invalidate();
                rt.frame(1.0 / 60.0);
            }
            assert_eq!(has_key(&rt, "canvas-tagline"), tagline, "{name}: tagline presence");
            let header = rect(&rt, "canvas-header");
            assert!((header[3] - want).abs() <= 1.0, "{name}: the laid-out header is {} pt tall, canvas_header_h says {want}", header[3]);
        }
        // The named bases behind the helper: both modes 44 (the export tiles set the row), tagline line 17.
        let mut plain = App::default();
        assert_eq!(canvas_header_h(&plain), CANVAS_HEADER_H);
        plain.set_theme(render::Theme::Receipt);
        assert_eq!(canvas_header_h(&plain), CANVAS_HEADER_H + CANVAS_TAGLINE_H);
        for mode in [Mode::Image, Mode::Codes, Mode::Terminal] {
            plain.mode = mode;
            assert_eq!(canvas_header_h(&plain), CANVAS_HEADER_NO_STAR_H, "{mode:?}: no star tile outside Text");
        }
    }

    #[test]
    fn beside_ghost_hangs_from_the_centred_scene_foot_not_the_drop_zone_bottom() {
        // A wide empty stage stands the ghost bubble beside the case. The machine's foot is the
        // bottom of the centred scene, lifted off the drop zone's bottom by half the zone's spare
        // height, so the bubble's lift must be measured from that foot: it stays clear of the
        // foot and beside the case on a short window and a tall one alike, and the foot-to-bubble
        // distance is the same at both heights while the zone-bottom distance is not.
        let mut lifts = Vec::new();
        let mut zone_gaps = Vec::new();
        for height in [700.0, 940.0] {
            let rt = scene_sized(1600.0, height, |s| {
                s.drawer_open = false;
            });
            assert!(rt.state.preview.is_none(), "@{height}: the empty stage has no ticket");
            assert!(has_key(&rt, "ghost-beside"), "@{height}: a wide empty stage must stand the ghost beside the case");
            let stage = rect(&rt, "stage");
            let header = rect(&rt, "canvas-header");
            let group = rect(&rt, "stage-group");
            let case = rect(&rt, "printer-silhouette");
            let bubble = rect(&rt, "ghost-beside");
            assert!(bubble[2] > 0.0 && bubble[3] > 0.0, "@{height}: the beside bubble has no box: {bubble:?}");
            // The pinned ghost is out of flow: it adds no gap or row to the centred column.
            let col_gap = group[1] - (header[1] + header[3]);
            assert!((col_gap - HEADER_SCENE_GAP).abs() <= 1.0, "@{height}: the centred column gap is {col_gap}, expected {HEADER_SCENE_GAP}");
            let foot = case[1] + case[3];
            let bottom = bubble[1] + bubble[3];
            let lift = foot - bottom;
            assert!(lift >= 24.0 && lift <= 90.0, "@{height}: the bubble's bottom {bottom} is not just above the machine foot {foot} (lift {lift})");
            assert!(bottom <= foot + 0.75, "@{height}: the bubble's bottom {bottom} hangs below the machine foot {foot}");
            // Vertically it sits on the case (its middle near the case's middle), not under it.
            let bubble_mid = bubble[1] + bubble[3] / 2.0;
            let case_mid = case[1] + case[3] / 2.0;
            assert!((bubble_mid - case_mid).abs() <= 60.0, "@{height}: the bubble's middle {bubble_mid} is far from the case's middle {case_mid}");
            lifts.push(lift);
            zone_gaps.push((stage[1] + stage[3]) - bottom);
        }
        // The foot-to-bubble lift is the same on a tall and a short window (absolute pin against
        // the centred column), whereas the old drop-zone-bottom pin would have moved it with the
        // zone's spare height, which differs by over a hundred points between these two windows.
        assert!((lifts[0] - lifts[1]).abs() <= 1.0, "the bubble does not track the machine foot: lifts {lifts:?}");
        assert!((zone_gaps[0] - zone_gaps[1]).abs() >= 40.0, "the two windows should differ in spare height: zone gaps {zone_gaps:?}");
    }

    #[test]
    fn label_online_with_pocket_theme_shows_mismatch_banner_and_switches_to_label() {
        let mut rt = scene(1140.0, |s| {
            // No popover open in the scene: its full-window backdrop would rightly take
            // the press first. The popover closing is asserted on the switch itself below.
            s.drawer_open = false;
            s.preferred_kind = Some(protocol::Kind::Label);
            s.link = Link::Online("DP-L13".into());
            s.set_theme(render::Theme::Receipt);
            s.text = rune::TextEdit::new("Hello");
            s.refresh();
        });
        assert!(rt.state.on_a_label_printer(), "the scene is a label printer");
        assert_eq!(printer_mismatch(&rt.state), Some(PrinterMismatch::LabelPrinterPocketTicket));
        assert!(has_key(&rt, "printer-mismatch-banner"), "the mismatch banner is missing");
        assert!(has_key(&rt, "switch-to-label-themes"), "the switch-to-label key is missing");
        assert!(has_text(&rt, "Label printer (DP-L13) connected — this ticket is for the 58mm Pocket roll."),
            "the label mismatch wording is missing");
        assert!(has_text(&rt, "Switch to Label themes"), "the switch button label is missing");
        // The banner sits directly above the action dock.
        let banner = rect(&rt, "printer-mismatch-banner");
        let dock = rect(&rt, "stage-footer");
        assert!(banner[1] + banner[3] <= dock[1] + 1.0, "the banner is not above the dock: banner {:?} dock {:?}", banner, dock);

        let first_label = render::Theme::BUILTIN
            .into_iter()
            .find(|t| t.target() == render::Target::Label)
            .expect("a built-in label theme");
        let at = center_of(&rt, "switch-to-label-themes");
        click_at(&mut rt, at);
        assert_eq!(rt.state.mode, Mode::Text);
        assert!(rt.state.drawer_open, "switching to label themes must open the drawer");
        assert_eq!(rt.state.active_popover, None, "switching must close the popover");
        // The switch the button calls also puts any open popover away.
        let mut app = App::default();
        app.active_popover = Some(crate::app::Popover::Printers);
        app.switch_to_target_themes(true);
        assert_eq!(app.active_popover, None);
        assert!(app.drawer_open);
        assert_eq!(rt.state.theme, first_label);
        assert_eq!(rt.state.theme.target(), render::Target::Label);
        assert_eq!(printer_mismatch(&rt.state), None, "the ticket matches the printer after switching");
    }

    #[test]
    fn mismatch_is_none_when_the_ticket_matches_the_printer_or_offline() {
        // Label online with a label theme: matched.
        let mut label = App::default();
        label.preferred_kind = Some(protocol::Kind::Label);
        label.link = Link::Online("DP-L13".into());
        label.set_theme(render::Theme::LabelOpened);
        assert!(label.on_a_label_printer());
        assert_eq!(printer_mismatch(&label), None, "a label theme on a label printer mismatches");

        // Offline: nothing to switch to, whatever the theme.
        let mut offline = App::default();
        offline.set_theme(render::Theme::LabelOpened);
        assert!(matches!(offline.link, Link::Offline));
        assert_eq!(printer_mismatch(&offline), None, "offline must show no mismatch banner");

        // Pocket online with a pocket theme: matched.
        let mut pocket = App::default();
        pocket.preferred_kind = Some(protocol::Kind::Pocket);
        pocket.link = Link::Online("Mini Pocket Printer_BLE".into());
        pocket.set_theme(render::Theme::Receipt);
        assert!(!pocket.on_a_label_printer());
        assert_eq!(printer_mismatch(&pocket), None, "a pocket theme on a pocket printer mismatches");

        // And the matched label scene really builds no banner above its dock.
        let rt = scene(1140.0, |s| {
            s.drawer_open = false;
            s.preferred_kind = Some(protocol::Kind::Label);
            s.link = Link::Online("DP-L13".into());
            s.set_theme(render::Theme::LabelOpened);
            s.text = rune::TextEdit::new("Label");
            s.refresh();
        });
        assert!(!has_key(&rt, "printer-mismatch-banner"), "a matched label ticket grew a banner");
        assert!(has_key(&rt, "stage-footer"), "the matched label scene lost its dock");
    }

    #[test]
    fn pocket_online_with_label_theme_shows_mismatch_banner_and_switches_to_plain() {
        let mut rt = scene(1140.0, |s| {
            // No popover open in the scene (its backdrop would take the press); the
            // switch's own popover closing is asserted on the switch itself below.
            s.drawer_open = false;
            s.preferred_kind = Some(protocol::Kind::Pocket);
            s.link = Link::Online("Mini Pocket Printer_BLE".into());
            s.set_theme(render::Theme::LabelOpened);
            s.text = rune::TextEdit::new("Label");
            s.refresh();
        });
        assert!(!rt.state.on_a_label_printer(), "the scene is a pocket printer");
        assert_eq!(printer_mismatch(&rt.state), Some(PrinterMismatch::PocketPrinterLabelTicket));
        assert!(has_key(&rt, "printer-mismatch-banner"), "the mismatch banner is missing");
        assert!(has_key(&rt, "switch-to-pocket-themes"), "the switch-to-pocket key is missing");
        assert!(has_text(&rt, "Pocket printer connected — this ticket is for the Label (DP-L13) tag."),
            "the pocket mismatch wording is missing");
        assert!(has_text(&rt, "Switch to Pocket themes"), "the switch button label is missing");

        let at = center_of(&rt, "switch-to-pocket-themes");
        click_at(&mut rt, at);
        assert_eq!(rt.state.mode, Mode::Text);
        assert!(rt.state.drawer_open, "switching to pocket themes must open the drawer");
        assert_eq!(rt.state.active_popover, None, "switching must close the popover");
        let mut app = App::default();
        app.active_popover = Some(crate::app::Popover::App);
        app.switch_to_target_themes(false);
        assert_eq!(app.active_popover, None);
        assert!(app.drawer_open);
        assert_eq!(rt.state.theme, render::Theme::Plain);
        assert_eq!(printer_mismatch(&rt.state), None, "the ticket matches the printer after switching");
    }

    #[test]
    fn label_online_codes_and_terminal_mismatch_but_image_does_not() {
        // Pure decision over every tab on a label printer.
        for (mode, want) in [
            (Mode::Codes, Some(PrinterMismatch::LabelPrinterPocketTicket)),
            (Mode::Terminal, Some(PrinterMismatch::LabelPrinterPocketTicket)),
            (Mode::Image, None),
        ] {
            let mut app = App::default();
            app.preferred_kind = Some(protocol::Kind::Label);
            app.link = Link::Online("DP-L13".into());
            app.mode = mode;
            assert_eq!(printer_mismatch(&app), want, "{mode:?} on a label printer");
        }

        // The Codes scene carries the banner; the Image scene (which prints on a label) does not.
        let codes = scene(1140.0, |s| {
            s.drawer_open = false;
            s.preferred_kind = Some(protocol::Kind::Label);
            s.link = Link::Online("DP-L13".into());
            s.mode = Mode::Codes;
            s.code_text = rune::TextEdit::new("12345678");
            s.refresh();
        });
        assert!(has_key(&codes, "printer-mismatch-banner"), "Codes on a label printer lost its banner");
        assert!(has_key(&codes, "switch-to-label-themes"), "Codes lost its switch key");

        let image = scene(1140.0, |s| {
            s.drawer_open = false;
            s.preferred_kind = Some(protocol::Kind::Label);
            s.link = Link::Online("DP-L13".into());
            s.mode = Mode::Image;
            s.refresh();
        });
        assert!(has_key(&image, "stage-footer"), "the Image label scene lost its dock");
        assert!(!has_key(&image, "printer-mismatch-banner"), "Image on a label printer grew a banner");
    }

    #[test]
    fn copies_stepper_shows_times_count_with_its_caption_and_steps() {
        let mut rt = scene(1140.0, |s| {
            s.drawer_open = false;
        });
        assert_eq!(rt.state.copies, 1);
        assert!(has_text(&rt, "Copies"), "the copies caption is missing");
        assert!(has_key(&rt, "copies-caption"), "the copies caption lost its key");
        assert!(has_text(&rt, "×1"), "the stepper does not read ×1");
        let count = element_with(&rt, "copies-count");
        assert_eq!(count.text.as_deref(), Some("×1"));
        assert!(count.help.as_deref().is_some_and(|h| h.contains("Copies")), "the count tooltip lost its meaning: {:?}", count.help);
        assert!(count.label.as_deref().is_some_and(|l| l.contains("Copies")), "the count a11y label lost its meaning: {:?}", count.label);

        let at = center_of(&rt, "copies-plus");
        click_at(&mut rt, at);
        assert_eq!(rt.state.copies, 2);
        assert!(has_text(&rt, "×2"), "the stepper does not read ×2 after +");

        let at = center_of(&rt, "copies-minus");
        click_at(&mut rt, at);
        assert_eq!(rt.state.copies, 1);
        assert!(has_text(&rt, "×1"), "the stepper does not read ×1 after −");
    }

    #[test]
    fn print_shortcut_hint_shows_only_when_print_is_enabled() {
        let rt = scene(1140.0, |s| {
            s.drawer_open = false;
            s.link = Link::Online("Mini Pocket Printer_BLE".into());
            s.text = rune::TextEdit::new("Hello");
            s.refresh();
        });
        assert!(rt.state.can_print(), "the scene must be able to print");
        let hint = element_with(&rt, "print-shortcut-hint");
        assert_eq!(hint.text.as_deref(), Some(App::print_shortcut_label()));
        // The hint lives inside the pill and the word Print is drawn whole beside it.
        let print = rect(&rt, "print");
        assert!(hint.rect[0] >= print[0] && hint.rect[0] + hint.rect[2] <= print[0] + print[2] + 0.75,
            "the hint {:?} leaves the Print pill {:?}", hint.rect, print);
        let els = rt.elements();
        let word = els.iter().find(|e| !e.exiting && e.text.as_deref() == Some("Print")).expect("the Print word is missing");
        assert!(word.visible[2] >= word.rect[2] - 0.75, "Print is clipped by its hint: visible {:?} of {:?}", word.visible, word.rect);
        assert!(word.rect[0] >= print[0] - 0.75 && word.rect[0] + word.rect[2] <= print[0] + print[2] + 0.75,
            "the Print word {:?} leaves its pill {:?}", word.rect, print);

        // Offline: no hint. Busy: no hint either, the key says Printing… there.
        let offline = scene(1140.0, |s| {
            s.drawer_open = false;
        });
        assert!(!has_key(&offline, "print-shortcut-hint"), "an offline Print key shows a shortcut hint");

        let busy = scene(1140.0, |s| {
            s.drawer_open = false;
            s.link = Link::Online("Mini Pocket Printer_BLE".into());
            s.printing = Printing::Running { progress: 0.4 };
        });
        assert!(!has_key(&busy, "print-shortcut-hint"), "a busy Print key shows a shortcut hint");
    }

    #[test]
    fn copies_keys_and_favourite_star_answer_hover_and_press() {
        // (point, hover, press): the star's hover washes its visual tile while its press
        // lands on the clickable hit overlay, so each is read on the element that wears it.
        for (point_key, hover_key, press_key) in [
            ("copies-minus", "copies-minus", "copies-minus"),
            ("copies-plus", "copies-plus", "copies-plus"),
            ("stage-fav", "stage-fav", "stage-fav-hit"),
        ] {
            let mut rt = scene(1140.0, |s| {
                s.drawer_open = false;
                s.text = rune::TextEdit::new("Hello");
                s.refresh();
            });
            let at = center_of(&rt, point_key);
            rt.pointer_move(at.0, at.1);
            settle(&mut rt);
            let hovered = element_with(&rt, hover_key);
            assert!(hovered.hover > 0.0, "{hover_key} does not answer hover: hover={}", hovered.hover);
            rt.pointer_down(at.0, at.1);
            rt.frame(1.0 / 60.0);
            settle(&mut rt);
            let pressed = element_with(&rt, press_key);
            assert!(pressed.press > 0.0, "{press_key} does not answer press: press={}", pressed.press);
            rt.pointer_up(at.0, at.1);
            rt.frame(1.0 / 60.0);
            settle(&mut rt);
        }
        // The star's 36 pt press target survived the wash on its visual tile.
        let rt = scene(1140.0, |s| {
            s.drawer_open = false;
        });
        let hit = element_with(&rt, "stage-fav-hit");
        assert!(hit.rect[2] >= HIT && hit.rect[3] >= HIT, "the star hit box shrank: {:?}", hit.rect);
    }

    #[test]
    fn stage_zoom_toggle_clicks_between_fit_and_actual_size() {
        let mut rt = scene(1140.0, |s| {
            s.drawer_open = false;
            s.text = rune::TextEdit::new("Write me");
            s.refresh();
        });
        assert!(!rt.state.on_a_label_printer(), "the scene is a pocket printer");
        assert!(!rt.state.zoom_actual, "actual size is off at startup");
        assert!(has_key(&rt, "stage-zoom-toggle"), "the pocket header lost its zoom toggle");
        let toggle = element_with(&rt, "stage-zoom-toggle");
        assert_eq!(toggle.role, "button");
        assert_eq!(toggle.help.as_deref(), Some("Toggle actual size (100%) / fit to window"));

        let at = center_of(&rt, "stage-zoom-toggle");
        click_at(&mut rt, at);
        assert!(rt.state.zoom_actual, "clicking the badge did not turn actual size on");
        let badge = measurement_badge(&rt.state, 0.5);
        assert!(badge.ends_with("· 100%"), "the badge does not read actual size: {badge:?}");
        assert!(has_text(&rt, &badge), "the header did not redraw to {badge:?} after the click");

        let at = center_of(&rt, "stage-zoom-toggle");
        click_at(&mut rt, at);
        assert!(!rt.state.zoom_actual, "clicking again did not go back to fit");
    }

    #[test]
    fn stage_fit_is_actual_size_when_zoom_actual_is_on_a_long_pocket_ticket() {
        // A long pocket ticket (1200 dots) standing in a short drop zone with no paper on
        // the preview image itself: only its size matters to `stage_fit`.
        let mut app = App::default();
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        app.images = Some(rune::ImageCache::new(waker));
        app.preview = Some(app.images.as_ref().unwrap().rgba(1, 1, vec![0, 0, 0, 255]));
        app.composed = Ok(protocol::Bitmap::blank_at(protocol::WIDTH_DOTS, 1200));
        assert!(!app.on_a_label_printer() && !app.preview_turned(), "the fixture is an unturned pocket ticket");

        let (fit_off, group_k, frame_h) = stage_fit(&app, Some(600.0), Some(700.0));
        assert!(fit_off < 1.0, "a 1200 pt ticket in a 600 pt drop must fit down first: {fit_off}");

        app.zoom_actual = true;
        let (fit_on, group_k_on, frame_h_on) = stage_fit(&app, Some(600.0), Some(700.0));
        assert_eq!(fit_on, 1.0, "actual size must render the pocket ticket 1:1");
        assert_eq!((group_k_on, frame_h_on), (group_k, frame_h), "actual size must not move the group geometry");
        let cm = render::length_cm(app.composed.as_ref().unwrap());
        assert_eq!(measurement_badge(&app, fit_on), format!("{cm:.1} cm · 100%"));
    }

    #[test]
    fn label_header_badge_is_plain_text_without_a_zoom_toggle() {
        let rt = scene(1140.0, |s| {
            s.drawer_open = false;
            s.preferred_kind = Some(protocol::Kind::Label);
            s.set_theme(render::Theme::LabelName);
            s.text = rune::TextEdit::new("Label");
            s.refresh();
        });
        assert!(rt.state.on_a_label_printer(), "the scene is a label printer");
        assert!(!has_key(&rt, "stage-zoom-toggle"), "a label badge must not offer the zoom toggle");
        assert!(has_text(&rt, "30×14 mm · 100%"), "the label header lost its millimetre badge");
        let badge = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some("30×14 mm · 100%"))
            .expect("the label badge text is missing");
        assert_ne!(badge.role, "button", "the label badge became a button");
    }

    #[test]
    fn export_png_tiles_sit_inside_the_header_at_label_and_pocket_widths() {
        let inside = |inner: [f32; 4], outer: [f32; 4]| {
            inner[0] >= outer[0] - 0.75
                && inner[1] >= outer[1] - 0.75
                && inner[0] + inner[2] <= outer[0] + outer[2] + 0.75
                && inner[1] + inner[3] <= outer[1] + outer[3] + 0.75
        };
        // Pocket: the header is the 400 pt preview wide, and both tiles are whole inside it.
        let pocket = scene(1140.0, |s| {
            s.drawer_open = false;
            s.text = rune::TextEdit::new("Write me");
            s.refresh();
        });
        assert!(!pocket.state.on_a_label_printer(), "the scene is a pocket printer");
        assert!(!pocket.state.composed.is_err(), "the pocket scene must have a composed preview");
        let header = rect(&pocket, "canvas-header");
        assert!(header[2] >= 400.0 - 0.75, "pocket header is {} pt wide, under 400: {:?}", header[2], header);
        for (key, label) in [("export-copy-png", EXPORT_COPY_PNG_LABEL), ("export-save-png", EXPORT_SAVE_PNG_LABEL)] {
            assert!(has_key(&pocket, key), "the pocket header lost {key}");
            let tile = element_with(&pocket, key);
            assert_eq!(tile.role, "button", "{key} is not a button");
            assert_eq!(tile.label.as_deref(), Some(label), "{key} lost its accessible name");
            assert_eq!(tile.help.as_deref(), Some(label), "{key} lost its tooltip");
            assert!(tile.focusable, "{key} must be focusable while a preview is composed");
            assert!((tile.rect[2] - 32.0).abs() <= 1.0 && (tile.rect[3] - 32.0).abs() <= 1.0, "{key} is not the compact 32 pt tile: {:?}", tile.rect);
            assert!(inside(tile.rect, header), "{key} {:?} leaves the pocket header {:?}", tile.rect, header);
            assert!(tile.visible[2] >= tile.rect[2] - 0.75 && tile.visible[3] >= tile.rect[3] - 0.75,
                "{key} is clipped inside the pocket header: visible {:?} of {:?}", tile.visible, tile.rect);
        }
        let copy = rect(&pocket, "export-copy-png");
        let save = rect(&pocket, "export-save-png");
        let reset = rect(&pocket, "stage-reset");
        assert!(copy[0] + copy[2] <= save[0] + 0.75, "Copy PNG {:?} crowds Save PNG {:?}", copy, save);
        assert!(save[0] + save[2] <= reset[0] + 0.75, "Save PNG {:?} crowds Reset {:?}", save, reset);

        // Label: the preview is only 252 pt, so the header holds its 380 pt minimum — and both
        // tiles still sit whole inside it, left of Reset.
        let label = scene(1140.0, |s| {
            s.drawer_open = false;
            s.preferred_kind = Some(protocol::Kind::Label);
            s.set_theme(render::Theme::LabelName);
            s.text = rune::TextEdit::new("Label");
            s.refresh();
        });
        assert!(label.state.on_a_label_printer(), "the scene is a label printer");
        assert!(!label.state.composed.is_err(), "the label scene must have a composed preview");
        let header = rect(&label, "canvas-header");
        assert!(header[2] >= 380.0 - 0.75, "label header is {} pt wide, under the 380 minimum: {:?}", header[2], header);
        for key in ["export-copy-png", "export-save-png"] {
            assert!(has_key(&label, key), "the label header lost {key}");
            let tile = rect(&label, key);
            assert!(inside(tile, header), "{key} {:?} leaves the label header {:?}", tile, header);
        }
        let save = rect(&label, "export-save-png");
        let reset = rect(&label, "stage-reset");
        assert!(save[0] + save[2] <= reset[0] + 0.75, "label Save PNG {:?} crowds Reset {:?}", save, reset);
    }

    #[test]
    fn export_png_tiles_are_disabled_and_inert_without_a_composed_preview() {
        let mut rt = scene(1140.0, |s| {
            s.drawer_open = false;
            s.text = rune::TextEdit::new("Write me");
            s.refresh();
            s.composed = Err("nothing composed".to_string());
            s.status = "before".to_string();
        });
        assert!(rt.state.composed.is_err(), "the fixture must have nothing composed");
        for key in ["export-copy-png", "export-save-png"] {
            assert!(has_key(&rt, key), "the header lost {key} entirely instead of disabling it");
            let tile = element_with(&rt, key);
            assert_eq!(tile.role, "button", "{key} is not a button");
            assert!(!tile.focusable, "{key} stays focusable while nothing is composed");
        }
        // A press on either disabled tile changes nothing: no status, no error, no dialog.
        for key in ["export-copy-png", "export-save-png"] {
            let at = center_of(&rt, key);
            click_at(&mut rt, at);
            assert_eq!(rt.state.status, "before", "clicking disabled {key} changed the status");
            assert!(rt.state.error.is_none(), "clicking disabled {key} raised an error: {:?}", rt.state.error);
            assert!(rt.file_dialog().is_none(), "clicking disabled {key} opened a dialog");
        }
    }

    #[test]
    fn export_copy_png_tile_copies_the_preview_and_sets_the_status() {
        let mut rt = scene(1140.0, |s| {
            s.drawer_open = false;
            s.text = rune::TextEdit::new("Write me");
            s.refresh();
        });
        assert!(!rt.state.composed.is_err(), "the scene must have a composed preview");
        let at = center_of(&rt, "export-copy-png");
        click_at(&mut rt, at);
        assert_eq!(rt.state.status, EXPORT_COPY_PNG_DONE, "copying the preview did not say so");
        assert!(rt.state.error.is_none(), "copying the preview raised an error: {:?}", rt.state.error);
    }

    #[test]
    fn export_save_png_tile_asks_for_a_png_file_and_writes_the_preview_there() {
        let mut rt = scene(1140.0, |s| {
            s.drawer_open = false;
            s.text = rune::TextEdit::new("Write me");
            s.refresh();
        });
        assert!(!rt.state.composed.is_err(), "the scene must have a composed preview");
        let path = std::env::temp_dir().join(format!("tronic-tp308-preview-{}.png", std::process::id()));
        let _ = std::fs::remove_file(&path);

        let at = center_of(&rt, "export-save-png");
        click_at(&mut rt, at);
        let (kind, options) = rt.file_dialog().expect("the save tile asked for no dialog");
        assert_eq!(kind, rune::FileDialogKind::Save, "the tile opened the wrong kind of dialog");
        assert_eq!(options.title, "Save ticket preview", "the dialog lost its title");
        assert!(options.filters.iter().any(|(name, exts)| name == "PNG image" && exts.len() == 1 && exts[0] == "png"),
            "the dialog lost its PNG filter: {:?}", options.filters);
        // A second press while the dialog is open is refused by Rune ("already open") and the
        // tile ignores it: no banner, and the first dialog is still the one showing.
        let at = center_of(&rt, "export-save-png");
        click_at(&mut rt, at);
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.file_dialog().is_some(), "the second press replaced the open dialog");
        assert!(rt.state.error.is_none(), "a refused second dialog raised a banner: {:?}", rt.state.error);

        rt.resolve_file_dialog(Some(path.clone())).expect("the dialog vanished before its answer");
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.file_dialog().is_none(), "the answered dialog stayed open");
        assert_eq!(rt.state.status, EXPORT_SAVE_PNG_DONE, "saving the preview did not say so");
        assert!(rt.state.error.is_none(), "saving the preview raised an error: {:?}", rt.state.error);
        let written = std::fs::read(&path).expect("the save tile wrote no file at the chosen path");
        assert!(written.starts_with(b"\x89PNG\r\n\x1a\n"), "the written file is not a PNG");
        assert_eq!(written, rt.state.encode_preview_png().expect("the preview still encodes"),
            "the written file is not the current preview");
        let _ = std::fs::remove_file(&path);

        // Cancelling the next dialog changes nothing.
        let at = center_of(&rt, "export-save-png");
        click_at(&mut rt, at);
        assert!(rt.file_dialog().is_some(), "the save tile asked for no second dialog");
        rt.resolve_file_dialog(None).expect("the second dialog vanished");
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.status, EXPORT_SAVE_PNG_DONE, "cancelling changed the status");
        assert!(rt.state.error.is_none(), "cancelling raised an error: {:?}", rt.state.error);
    }

    #[test]
    fn export_png_helpers_encode_the_preview_or_report_why_not() {
        // Nothing composed yet: both helpers refuse with the compose error, and write nothing.
        let mut bare = App::default();
        let refused = preview_png_clipboard(&bare);
        assert!(refused.is_err(), "an uncomposed app must refuse the copy");
        let path = std::env::temp_dir().join(format!("tronic-tp308-helper-{}.png", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert_eq!(write_preview_png_to(&bare, &path), Err(bare.composed.as_ref().unwrap_err().clone()));
        assert!(!path.exists(), "a refused write left a file behind");

        // Composed: the clipboard content carries exactly the encoded preview PNG, and the
        // write helper puts the same bytes on disk.
        bare.text = rune::TextEdit::new("Write me");
        bare.refresh();
        assert!(!bare.composed.is_err(), "the fixture must compose");
        let content = preview_png_clipboard(&bare).expect("a composed preview copies");
        let image = content.image().expect("the copied content carries no image");
        assert!(image.png().starts_with(b"\x89PNG\r\n\x1a\n"), "the copied image is not a PNG");
        assert_eq!(image.png(), bare.encode_preview_png().expect("the preview encodes").as_slice());
        write_preview_png_to(&bare, &path).expect("writing the composed preview failed");
        let written = std::fs::read(&path).expect("the helper wrote no file");
        assert_eq!(written.as_slice(), image.png(), "the written file differs from the copied preview");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn turned_ticket_keeps_its_fit_reading_even_with_zoom_actual_on() {
        // A turned theme (Flight) with paper on the stage: `preview_turned` is what makes
        // `stage_fit` keep the group fit, so actual size must claim neither 1:1 nor 100%
        // there — the badge, the pill's active styling and `stage_fit` share `zoomed_actual`.
        let mut turned = App::default();
        turned.set_theme(render::Theme::Flight);
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        turned.images = Some(rune::ImageCache::new(waker));
        turned.preview = Some(turned.images.as_ref().unwrap().rgba(1, 1, vec![0, 0, 0, 255]));
        turned.composed = Ok(protocol::Bitmap::blank_at(protocol::WIDTH_DOTS, 1200));
        assert!(turned.preview_turned(), "the fixture is a turned ticket");

        let fit_off = stage_fit(&turned, Some(600.0), Some(700.0)).0;
        turned.zoom_actual = true;
        assert!(!zoomed_actual(&turned), "a turned ticket is never at actual size");
        let fit_on = stage_fit(&turned, Some(600.0), Some(700.0)).0;
        assert_eq!(fit_on, fit_off, "zoom must not change a turned ticket's fit: {fit_on} vs {fit_off}");
        let badge = measurement_badge(&turned, fit_on);
        assert!(badge.contains("· fit "), "a turned ticket must keep its fit reading: {badge:?}");
        assert!(!badge.contains("100%"), "a turned ticket must not claim actual size: {badge:?}");

        // The same flag on the unturned pocket ticket next to it still reads 100%.
        turned.set_theme(render::Theme::Plain);
        assert!(!turned.preview_turned(), "the fixture is unturned again");
        assert!(zoomed_actual(&turned), "an unturned ticket at actual size is zoomed");
        let badge = measurement_badge(&turned, stage_fit(&turned, Some(600.0), Some(700.0)).0);
        assert!(badge.ends_with("· 100%"), "an unturned ticket at actual size must read 100%: {badge:?}");
    }

    #[test]
    fn the_offline_silhouette_is_dim_but_readable_with_an_unlit_lamp() {
        // #348: offline keeps a recessed, lamp-less case (no `printer-case`, no blue lamp) but
        // not the old 0.30 melt into the floor: the silhouette opacity sits in the readable
        // band, and its grounding edge and unlit lamp ride inside its box.
        assert!(
            SILHOUETTE_OPACITY > 0.4 && SILHOUETTE_OPACITY < 0.6,
            "the offline silhouette opacity {SILHOUETTE_OPACITY} is outside the readable-but-dimmed band"
        );
        let offline = scene(1140.0, |s| {
            s.drawer_open = false;
            s.text = rune::TextEdit::new("Write me");
            s.refresh();
        });
        assert!(!has_key(&offline, "printer-case"), "the offline stage draws a full printer case");
        let sil = element_with(&offline, "printer-silhouette");
        assert!(
            (sil.opacity - SILHOUETTE_OPACITY).abs() <= 0.01,
            "the offline silhouette opacity {} is not the pinned {SILHOUETTE_OPACITY}",
            sil.opacity
        );
        // This test app never decodes the printer picture, so the pre-decode fallback block
        // (not the art) is the branch drawn here — the same branch a real run would show only
        // before `setup` has set `printer_art`.
        assert!(has_key(&offline, "printer-silhouette-fallback"), "the offline silhouette lost its pre-decode fallback block");
        // The edge sits inside the silhouette, under its foot: horizontally within it and in
        // its lowest band, wherever the machine scale put the group.
        let edge = element_with(&offline, "printer-silhouette-edge");
        assert!(
            edge.rect[0] >= sil.rect[0] - 0.75 && edge.rect[0] + edge.rect[2] <= sil.rect[0] + sil.rect[2] + 0.75,
            "the silhouette edge {:?} leaves the silhouette {:?}",
            edge.rect,
            sil.rect
        );
        let edge_rel_y = (edge.rect[1] - sil.rect[1]) / sil.rect[3].max(1.0);
        assert!(edge_rel_y > 0.8, "the silhouette edge {:?} is not under the foot of {:?}", edge.rect, sil.rect);
        // The unlit lamp rides at the online lamp's spot (278,200 of 600x290), centred in the case.
        let lamp = element_with(&offline, "printer-silhouette-lamp-off");
        let lamp_rel_x = (lamp.rect[0] + lamp.rect[2] * 0.5 - sil.rect[0]) / sil.rect[2].max(1.0);
        let lamp_rel_y = (lamp.rect[1] + lamp.rect[3] * 0.5 - sil.rect[1]) / sil.rect[3].max(1.0);
        assert!((lamp_rel_x - 0.5).abs() <= 0.06, "the unlit lamp {:?} is not centred in the silhouette {:?}", lamp.rect, sil.rect);
        assert!((lamp_rel_y - 0.71).abs() <= 0.06, "the unlit lamp {:?} is not at lamp height in the silhouette {:?}", lamp.rect, sil.rect);

        // Online swaps the whole representation: full case, no silhouette (and no unlit lamp).
        let online = scene(1140.0, |s| {
            s.drawer_open = false;
            s.link = Link::Online("Mini Pocket Printer_BLE".into());
            s.text = rune::TextEdit::new("Write me");
            s.refresh();
        });
        assert!(has_key(&online, "printer-case"), "the online stage lost its printer case");
        assert!(!has_key(&online, "printer-silhouette"), "the online stage still draws the offline silhouette");
        assert!(!has_key(&online, "printer-silhouette-lamp-off"), "the online stage still draws the unlit lamp");
    }

    /// Contrast of `fg` as actually rendered: `fg` at `fg_alpha`, inside a group at
    /// `group_opacity`, over opaque `bg`. Rune multiplies a child's alpha by its group's
    /// opacity, and the window blends in sRGB space by default (`srgb_blend`), so the effective
    /// alpha is `fg_alpha * group_opacity` and channels blend as authored bytes; the composited
    /// colour is then measured with `style::contrast`, which decodes to linear light the way
    /// WCAG luminance does. For a light token on a dark floor sRGB-space blending is also the
    /// stricter model, so passing here passes linear-light blending too. Measuring the opaque
    /// token instead (the old test) proved nothing about the rendered line.
    fn composited_contrast(fg: u32, fg_alpha: f32, group_opacity: f32, bg: u32) -> f32 {
        let a = fg_alpha * group_opacity;
        let chan = |shift: u32| {
            let f = ((fg >> shift) & 255) as f32;
            let b = ((bg >> shift) & 255) as f32;
            (a * f + (1.0 - a) * b).round() as u32
        };
        let composited = (chan(16) << 16) | (chan(8) << 8) | chan(0);
        style::contrast(composited, bg)
    }

    #[test]
    fn the_silhouette_edge_contrasts_as_rendered_on_the_dark_palettes() {
        // `silhouette_edge()` is the palette's main ink at `SILHOUETTE_EDGE_ALPHA`, drawn inside
        // the silhouette group at `SILHOUETTE_OPACITY`; the pre-decode fallback block's border is
        // the same token, so this one arithmetic covers both. The stage frame has no fill of its
        // own (unless a drag arms it), so the backdrop behind the silhouette is the window
        // gradient `bg_top` to `bg_bottom`: assert both ends, so the edge reads wherever on that
        // gradient the machine's foot lands. The foot is pinned low in the stage, nearer
        // `bg_bottom`, but no position between the ends may fail. Pure token arithmetic over the
        // palette table — no palette switch, so parallel scenes keep theirs.
        for id in [style::PaletteId::Discount, style::PaletteId::Night, style::PaletteId::Professional] {
            let p = id.palette();
            for (what, bg) in [("bg_top", p.bg_top), ("bg_bottom", p.bg_bottom)] {
                // Helper sanity: at full effective alpha it must reproduce the opaque token.
                let full = composited_contrast(p.text, 1.0, 1.0, bg);
                let opaque = style::contrast(p.text, bg);
                assert!((full - opaque).abs() < 0.01, "{}: the compositing helper disagrees with the opaque token on {what}: {full:.2} vs {opaque:.2}", p.name);
                let c = composited_contrast(p.text, SILHOUETTE_EDGE_ALPHA, SILHOUETTE_OPACITY, bg);
                assert!(c >= 3.0, "{}: the silhouette edge/border as rendered is only {c:.1}:1 on {what}, it would vanish", p.name);
            }
        }
    }
}
