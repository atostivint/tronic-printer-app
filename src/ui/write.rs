//! Writing straight on the preview: the outlines, the boxes on the paper, and the bar under it.

use rune::tok::type_;
use rune::{Color, Drag, El, Phase, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant};

use crate::app::App;
use crate::render;
use crate::style::{self, coral};

use super::print_key;


/// What lets you write straight on the preview: a faint outline round each part of the ticket
/// you can write on (not printed), a press on it starts typing there, in a text box right on the
/// paper, and a press on the paper elsewhere stops.
pub(crate) fn write_layer(s: &App, full: f32, turned: bool) -> El {
    let (ox, oy) = (render::PAPER_MARGIN as f32, render::TEETH as f32);
    let mut layer = col().absolute(0.0, 0.0).size(render::PREVIEW_WIDTH as f32, full);
    if s.editing.is_some() {
        layer = layer.on_press(|s: &mut App| s.stop_editing());
    }
    for r in &s.regions {
        let (x, y, w, h) = (ox + r.x0 as f32, oy + r.y0 as f32, (r.x1 - r.x0) as f32, (r.y1 - r.y0) as f32);
        if s.editing.as_deref() == Some(r.key.as_str()) {
            // What this part of the ticket is called: the field's own label, "Text" for the body.
            // A caption just above the box says it, so the writer knows which part they are typing.
            let label = if r.key == "body" {
                "Text"
            } else {
                s.theme.fields().iter().find(|f| f.key == r.key).map(|f| f.label).unwrap_or("Text")
            };
            if turned {
                // The ticket is shown turned a quarter, so the box is made in the size it has on
                // screen (width and height swapped), centred on the part, and turned back upright.
                let (cx, cy) = (x + w / 2.0, y + h / 2.0);
                if let Some(chip) = box_chip(cx, cy, w, h, label) {
                    layer = layer.child(chip);
                }
                layer = layer.child(write_box(s, &r.key, cx - h / 2.0, cy - w / 2.0, h, w).rotate(std::f32::consts::FRAC_PI_2));
            } else {
                if let Some(chip) = box_chip(x, y, w, h, label) {
                    layer = layer.child(chip);
                }
                layer = layer.child(write_box(s, &r.key, x, y, w, h));
            }
        } else {
            let label = if r.key == "body" {
                "Text"
            } else {
                s.theme.fields().iter().find(|f| f.key == r.key).map(|f| f.label).unwrap_or("Text")
            };
            let key = r.key.clone();
            // The frame sits outside the part, so it never crosses what the ticket printed there:
            // grown past the glyphs. It is the press target itself: press it to start writing there.
            let (bx, by, bw, bh) = outline_rect(x, y, w, h, full);
            // The frame is the press target itself: a bigger, visible outline you press to start
            // writing there, lit up under the pointer. No separate invisible box anymore.
            layer = layer.child(
                el().key(format!("outline-{}", r.key))
                    .role("button")
                    .label(format!("Edit {label}"))
                    .absolute(bx, by)
                    .size(bw, bh)
                    .radius(7.0)
                    .border(1.5, coral().alpha(0.12))
                    .hover(coral().alpha(0.9))
                    .on_press_tx(move |s: &mut App, tx| {
                        seed_box(s, &key);
                        s.edit_region(&key);
                        tx.scroll_into_view(format!("region-{key}"));
                    }),
            );
        }
    }
    layer
}

/// Size of a pictogram's drag handle on the preview, in paper points (one dot is one point, so 40
/// matches the 40-dot glyph drawn underneath).
const ICON_HANDLE: f32 = 40.0;

/// Where a placement's handle sits on the preview: the same paper offsets the bitmap uses, so the
/// frame lands exactly on the drawn glyph. Pure so the geometry can be tested on its own.
fn icon_handle_xy(x: i32, y: i32) -> (f32, f32) {
    (render::PAPER_MARGIN as f32 + x as f32, render::TEETH as f32 + y as f32)
}

/// A faint frame round each pictogram pinned to the ticket, dragging it to a new spot. The frames
/// are added *after* the field outlines (see `paper`), so a handle over a writable part wins the
/// press; elsewhere clicking a field still opens its box. `fit` turns the pointer's screen delta
/// into paper dots, because the stage the frames live in is scaled to fit the window.
pub(crate) fn icon_layer(s: &App, full: f32, fit: f32) -> El {
    let mut layer = col().absolute(0.0, 0.0).size(render::PREVIEW_WIDTH as f32, full);
    for (index, p) in s.placements.iter().enumerate() {
        let (x, y) = icon_handle_xy(p.x, p.y);
        layer = layer.child(
            el()
                .key(format!("icon-handle-{index}"))
                .role("button")
                .label(format!("Move {}", p.name))
                .focusable(true)
                .absolute(x, y)
                .size(ICON_HANDLE, ICON_HANDLE)
                .radius(6.0)
                .border(1.5, coral().alpha(0.18))
                .hover(coral().alpha(0.9))
                .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                    if d.cancelled() {
                        s.end_icon_drag();
                        return;
                    }
                    match d.phase {
                        Phase::Down => s.begin_icon_drag(index, d.dx, d.dy),
                        // A still pointer fires Move every frame with a zero delta: no state change
                        // and no repaint then, so dragging one icon does not redraw the whole ticket.
                        Phase::Move if d.dx != 0.0 || d.dy != 0.0 => {
                            // `dx`/`dy` are total travel since the press, not a per-frame step.
                            s.drag_icon_to(d.dx, d.dy, fit);
                            tx.instant();
                        }
                        Phase::Up => s.end_icon_drag(),
                        _ => {}
                    }
                }),
        );
    }
    layer
}

/// The faint frame round a part that can be written on: `GROW` points outside the part on every
/// side, so it clears the glyphs, and kept on the paper (`full` is the sheet's height in points).
fn outline_rect(x: f32, y: f32, w: f32, h: f32, full: f32) -> (f32, f32, f32, f32) {
    const GROW: f32 = 3.0;
    let (x0, y0) = ((x - GROW).max(0.0), (y - GROW).max(0.0));
    let (x1, y1) = ((x + w + GROW).min(render::PREVIEW_WIDTH as f32), (y + h + GROW).min(full));
    (x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
}

/// A box opening on a part starts from what the ticket printed there: a generated default, or a
/// hint the theme used as ink (a shop's name), is on the paper and must not turn grey when it is
/// written on. Rune copies the app's `TextEdit` into the field at every commit, so the seed has to
/// go into the state, at the press that opens the box; a field the theme drew nothing on (a blank
/// line) keeps its placeholder.
fn seed_box(s: &mut App, key: &str) {
    let Some(f) = s.theme.fields().iter().find(|f| f.key == key) else { return };
    let empty = s.theme_edits.get(f.key).is_none_or(|e| e.display().0.trim().is_empty());
    if !empty {
        // Field already has text: place the caret at the end so the user can continue writing
        // instead of having the whole text selected.
        let edit = s.edit_for(f.key);
        edit.set_caret(edit.display().0.len());
    } else if let Some(value) = s.theme.drawn_value(f.key) {
        s.edit_for(f.key).replace_text(value);
    }
}

/// The text box for a part of the ticket: it carries the value and takes the keys. On the paper
/// (`on_paper`) the ink is visible (the theme's ink underneath is hidden by the box's fill): the
/// typed text appears in the input's own typeface and the caret lands on real glyphs. The coral
/// frame around the box is the affordance saying "you are writing here". The bar under the ticket
/// keeps its visible field: there is nothing else to read there. The text is `multiline`; Enter
/// ends a one-line field.
fn edit_input(s: &App, key: &str, size: f32, multiline: bool, on_paper: bool) -> El {
    let k = style::paper_kit();
    // The box this part writes into: its own for a field, the text itself for the body.
    let field = s.theme.fields().iter().find(|f| f.key == key);
    let edit = field.and_then(|f| s.theme_edits.get(f.key)).unwrap_or(&s.text);
    let mut style = k.ty.ui_compact;
    style.size = size;
    style.line_height = size + 8.0;
    // The ink is visible on the paper so the caret lands on real glyphs; hint stays transparent.
    let ink = k.c.text_base;
    let caret = if on_paper { coral() } else { k.c.text_base };
    let selection = if on_paper { Color::TRANSPARENT } else { k.selection() };
    let mut input = rune::text_input(edit, style)
        .on_input_key(print_key)
        .key("input")
        .w_full()
        .color(ink)
        .caret(caret, selection);
    // An empty box over printed ink shows that ink, not a grey hint: it is what the ticket says
    // there (the press that opens the box also seeds the text, see `seed_box`).
    let hint = if on_paper { Color::TRANSPARENT } else { k.c.text_faint };
    input = match s.theme.drawn_value(key).filter(|_| edit.display().0.trim().is_empty()) {
        Some(value) => input.placeholder(value, ink),
        None => input.placeholder(field.map_or("Type something to print", |f| f.hint), hint),
    };
    if !multiline {
        input = input.single_line().on_submit(|s: &mut App, _| s.stop_editing());
    }
    // Only keys the theme still has reach here (a region or a chip of the bar), so writing lands
    // in that field's box, or in the text for the body.
    let own = field.map_or("body", |f| f.key);
    input.on_edit(move |s: &mut App| s.region_edit_mut(own)).on_input_change(|s: &mut App, _| s.touch())
}

/// Text size for the write box, matching the print job's `s.text_opts.px` for Plain, a fixed size
/// for the themed body, and the field rule otherwise.
fn box_text_size(s: &App, key: &str, h: f32) -> f32 {
    let body = key == "body";
    if body && s.theme == crate::render::Theme::Plain {
        s.text_opts.px
    } else if body {
        // The region's height says nothing reliable about the theme's own type size, and a guess
        // bigger than the printed line makes the input spill over the ticket's other ink.
        22.0
    } else {
        (h * 0.62).clamp(15.0, 26.0)
    }
}

/// The frame round the part of the ticket being written on. It fills with the paper colour so the
/// theme's ink is hidden while writing. The thin coral frame is the affordance saying "you are
/// writing here".
fn write_box(s: &App, key: &str, x: f32, y: f32, w: f32, h: f32) -> El {
    let size = box_text_size(s, key, h);
    el().key(format!("region-{key}")).absolute(x, y).size(w, h).radius(4.0).clip_rounded(4.0).fill(style::paper()).border(1.0, coral()).child(edit_input(s, key, size, key == "body", true))
}

/// Ink for small text sitting on the cream paper, chip or write bar alike. The palette's dim ink
/// and accent are picked for the dark panels and miss the 4.5:1 small-text floor on cream paper
/// in every palette, so these labels take the paper's own brown instead; the coral stays on the
/// chip's border and the box frame, where it is decoration, not reading matter.
fn paper_label_ink() -> Color {
    style::paper_brown()
}

/// A chip above the box right edge showing which part of the ticket it is. One line, sized to its
/// label so it never spills past 110 pt. When there is room above the box it sits outside it;
/// otherwise it slides just inside the top-right. Only drawn when the box is wide enough.
fn box_chip(x: f32, y: f32, w: f32, h: f32, label: &str) -> Option<El> {
    const CHIP_H: f32 = 14.0;
    let chip_w = (label.chars().count() as f32 * 6.5 + 16.0).clamp(40.0, 110.0);
    if w >= 96.0 && h >= 18.0 {
        // When the box sits too close to the top edge for a chip above it, place it just inside.
        let (cx, cy) = if y < CHIP_H + 6.0 {
            (x + w - chip_w, y + 2.0)
        } else {
            (x + w - chip_w, y - CHIP_H - 4.0)
        };
        Some(el().key("box-label").absolute(cx, cy).size(chip_w, CHIP_H).radius(7.0).fill(Color::WHITE.alpha(0.92)).border(1.0, coral().alpha(0.5)).child(
            text(label.to_string()).font(type_::LABEL).color(paper_label_ink()).inert().truncate()
        ))
    } else {
        None
    }
}

/// For a part a theme draws in a way that cannot be read back (so it has no place on the paper):
/// a slim bar over the printer, under the ticket, with one chip for each such part and the text
/// box for the one picked. The ticket stays fully in view.
pub(crate) fn write_bar(s: &App) -> Option<El> {
    // The profile picture has its own picker in the Text panel; it is not a line to type on the paper.
    let unmapped: Vec<_> = s.unmapped().into_iter().filter(|(k, _)| *k != "avatar").collect();
    if unmapped.is_empty() {
        return None;
    }
    let k = style::paper_kit();
    let editing = s.editing.as_deref();
    // The part being written on right now, named in its own words ("Text" for the body).
    let now = editing.and_then(|key| unmapped.iter().find(|(k, _)| *k == key).map(|(_, l)| *l));
    let mut chips = row().gap(6.0).center_y().child(text(now.map_or("Write on".to_string(), |l| l.to_string())).font(type_::LABEL).color(style::paper_brown()));
    for (key, label) in &unmapped {
        let key = key.to_string();
        let on = editing == Some(key.as_str());
        chips = chips.child(Button::new(label.to_string()).variant(if on { ButtonVariant::Contrast } else { ButtonVariant::Ghost }).on_press(move |s: &mut App| {
            seed_box(s, &key);
            s.edit_region(&key);
        }).build(k));
    }
    let mut bar = col().gap(6.0).px(12.0).py(8.0).radius(12.0).fill(style::paper()).border(1.0, coral().alpha(0.6)).shadow(4.0, 16.0, Color::BLACK.alpha(0.4));
    // A line above the chips explains what they are, in the on-paper label ink: the palette dim
    // ink is tuned for the dark panels and is unreadable on this cream bar.
    bar = bar.child(text("These parts are drawn where a box cannot sit on the paper.".to_string()).font(type_::LABEL).color(paper_label_ink()));
    bar = bar.child(chips);
    if let Some(key) = unmapped.iter().map(|(k, _)| *k).find(|k| editing == Some(*k)) {
        let body = key == "body";
        bar = bar.child(col().w_full().px(8.0).py(4.0).radius(8.0).border(1.0, Color::BLACK.alpha(0.16)).min_h(if body { 56.0 } else { 34.0 }).child(edit_input(s, key, 18.0, body, false)));
    }
    Some(col().key("write-bar").w_full().items_center().child(bar.w(430.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Theme;

    #[test]
    fn an_icon_handle_sits_on_the_drawn_glyph() {
        // The handle uses the same paper offsets as the bitmap: the pictogram's top-left corner
        // lands at (PAPER_MARGIN + x, TEETH + y), here 40 + 24 and 12 + 24.
        assert_eq!(icon_handle_xy(24, 24), (64.0, 36.0));
        assert_eq!(icon_handle_xy(200, 120), (240.0, 132.0));
    }

    #[test]
    fn the_writable_frame_clears_its_glyphs_and_stays_on_the_paper() {
        // Three points outside the part on each side: the frame never sits on the ink.
        assert_eq!(outline_rect(20.0, 40.0, 100.0, 30.0, 800.0), (17.0, 37.0, 106.0, 36.0));
        // A part on the paper's edge grows inward only, so the frame cannot leave the sheet.
        let (x, y, w, h) = outline_rect(0.0, 0.0, render::PREVIEW_WIDTH as f32, 800.0, 800.0);
        assert_eq!((x, y, w, h), (0.0, 0.0, render::PREVIEW_WIDTH as f32, 800.0));
        // The right and bottom edges stop on the paper too.
        let (_, _, w, h) = outline_rect(450.0, 780.0, 20.0, 30.0, 800.0);
        assert_eq!((w, h), (17.0, 23.0));
    }

    #[test]
    fn a_box_on_a_generated_default_starts_from_its_value() {
        let mut app = App::default();
        app.set_theme(Theme::Train);
        app.text = rune::TextEdit::new(Theme::Train.sample());
        app.refresh();
        // The e-ticket prints its generated class: the box over it starts from that ink.
        seed_box(&mut app, "class");
        assert_eq!(app.edit_for("class").display().0, "2de");
        // A hint the theme printed is a value too: the receipt's default shop name.
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        app.refresh();
        seed_box(&mut app, "store");
        assert_eq!(app.edit_for("store").display().0, "FRESH MART");
        // A blank line the theme drew nothing on keeps its placeholder.
        let mut app = App::default();
        app.set_theme(Theme::Complaint);
        app.text = rune::TextEdit::new(Theme::Complaint.sample());
        app.refresh();
        seed_box(&mut app, "dept");
        assert_eq!(app.theme_edits.get("dept").map(|e| e.display().0.clone()), Some(String::new()));
    }

    #[test]
    fn box_text_size_matches_print_on_plain_body() {
        let app = App::default();
        assert_eq!(box_text_size(&app, "body", 40.0), app.text_opts.px);
    }

    #[test]
    fn box_text_size_clamps_for_themed_body() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        // The themed body has a fixed size, whatever the region's height.
        assert_eq!(box_text_size(&app, "body", 20.0), 22.0_f32);
        assert_eq!(box_text_size(&app, "body", 200.0), 22.0_f32);
    }

    #[test]
    fn box_text_size_is_field_rule_for_non_body() {
        let mut app = App::default();
        app.set_theme(Theme::Receipt);
        // The field size follows the actual rule at different heights: change the formula or a
        // constant and this fails (low clamps to the floor, high is proportional).
        let expected = |h: f32| (h * 0.62_f32).clamp(15.0, 26.0);
        assert_eq!(box_text_size(&app, "store", 20.0), expected(20.0));
        assert_eq!(box_text_size(&app, "store", 80.0), expected(80.0));
    }

    #[test]
    fn a_full_drag_gesture_on_a_handle_moves_only_the_placement() {
        // The same state calls as the `on_drag` closure in `icon_layer`, not Rune's pointer delivery.
        let mut app = App::default();
        app.add_icon("star-fill");
        assert_eq!(app.editing, None);
        app.begin_icon_drag(0, 0.0, 0.0);
        for travel in [10.0_f32, 20.0, 30.0] {
            app.drag_icon_to(travel, travel, 0.87);
        }
        let landed = 24 + (30.0_f32 / 0.87_f32) as i32;
        assert_eq!((app.placements[0].x, app.placements[0].y), (landed, landed));
        // Repeating the same travel reports the same absolute position: nothing moves further.
        app.drag_icon_to(30.0, 30.0, 0.87);
        assert_eq!((app.placements[0].x, app.placements[0].y), (landed, landed));
        app.end_icon_drag();
        assert_eq!(app.editing, None);
        assert_eq!(app.placements.len(), 1);
    }

    /// Holds the palette test lock while a test wears each palette in turn, and puts the palette
    /// that was worn back afterwards, so a failure cannot leak into other tests.
    struct PaletteGuard {
        _lock: std::sync::MutexGuard<'static, ()>,
        old: style::PaletteId,
    }

    impl PaletteGuard {
        fn new() -> Self {
            let lock = crate::settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let old = style::palette_id();
            Self { _lock: lock, old }
        }
    }

    impl Drop for PaletteGuard {
        fn drop(&mut self) {
            style::set_palette(self.old);
        }
    }

    /// WCAG contrast ratio of two linear-light colours: the lighter over the darker, both lifted
    /// by the 0.05 flare term.
    fn contrast_ratio(fg: Color, bg: Color) -> f32 {
        let (hi, lo) = (fg.luminance().max(bg.luminance()), fg.luminance().min(bg.luminance()));
        (hi + 0.05) / (lo + 0.05)
    }

    /// Source-over of a translucent fill onto an opaque surface, the way Rune actually paints it.
    /// Rune defaults to `srgb_blend` on (the app never turns it off), which composites in
    /// sRGB-encoded space: each colour is encoded, premultiplied by its alpha, composited, then
    /// here decoded back to linear so `contrast_ratio` measures WCAG luminance. Blending in
    /// linear light instead would be a different (slightly optimistic) guard.
    fn over(fill: Color, surface: Color) -> Color {
        let out = rune::color::over(fill.premul_srgb(1.0), surface.premul_srgb(1.0));
        let a = out[3];
        if a <= 0.0 {
            return Color::TRANSPARENT;
        }
        let straight = |c: f32| rune::color::srgb_decode((c / a).clamp(0.0, 1.0));
        Color { r: straight(out[0]), g: straight(out[1]), b: straight(out[2]), a }
    }

    #[test]
    fn the_write_bar_line_clears_wcag_aa_on_paper_in_every_palette() {
        let _guard = PaletteGuard::new();
        for id in style::PaletteId::ALL {
            style::set_palette(id);
            let ratio = contrast_ratio(paper_label_ink(), style::paper());
            assert!(
                ratio >= 4.5,
                "{}: the write-bar line is {ratio:.2}:1 on the paper, under the 4.5:1 small-text floor",
                id.name()
            );
        }
    }

    #[test]
    fn the_box_chip_label_clears_wcag_aa_on_its_fill_in_every_palette() {
        let _guard = PaletteGuard::new();
        for id in style::PaletteId::ALL {
            style::set_palette(id);
            // The chip fill is translucent white over the cream paper, not plain white: measure
            // the label against the composite Rune paints (sRGB-encoded premultiplied
            // source-over, its `srgb_blend` default), decoded back to linear for luminance.
            let chip_bg = over(Color::WHITE.alpha(0.92), style::paper());
            let ratio = contrast_ratio(paper_label_ink(), chip_bg);
            assert!(
                ratio >= 4.5,
                "{}: the box-chip label is {ratio:.2}:1 on its fill, under the 4.5:1 small-text floor",
                id.name()
            );
        }
    }
}
