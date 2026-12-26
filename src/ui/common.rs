//! Shared constants and the small building blocks every panel draws with.

use rune::tok::type_;
use rune::{Color, El, Tx, col, el, icon, row, text};
use rune_kit::{Kit, Switch, glyphs};
use crate::app::App;
use crate::style::{self, coral, dim, ink, on_accent, panel};

/// Width of the galleries column on the left, in points, when the gallery is open. Wider than the
/// settings column: the panel leaves 308 pt of inner width, enough for three theme thumbnails in a
/// row (92 pt each, 10 apart, 296 in all) where the narrower settings column left 268 and wrapped
/// them two by two.
pub(crate) const SIDE_PANEL_W: f32 = 340.0;

/// Width of the mode rail on the left, in points, when the gallery is shut: four square tiles and
/// a caret, and nothing else. It takes the old left spacer's place — the stage is no longer centred
/// while it stands, it is as wide as the window leaves it.
pub(crate) const RAIL_W: f32 = 72.0;

/// The rail's padding: a tile is `RAIL_W - 2 * RAIL_PAD` on a side, so the tiles are squares with
/// a little of the rail's fill showing either side of them.
pub(crate) const RAIL_PAD: f32 = 6.0;

/// Width of the printer/settings column on the right, in points. 280, not 300: its controls wrap
/// (the density and the copies on one line, the Scan key beside its caption), so the extra 20 pt
/// bought it nothing, and at 300 the row asked for more than the smallest window holds — the Scan
/// key was cut off at the right edge. Every point given back here goes to the stage.
pub(crate) const SETTINGS_PANEL_W: f32 = 320.0;

/// The room the galleries column takes from the stage beyond what the right one does, given back to
/// the stage on its right (a child of the row, see `view`) so the printer and its ticket stay in the
/// middle of the window instead of drifting 60 pt towards the galleries. Only the open gallery has
/// this counterpart: the shut rail is 64 pt and leaves the stage the whole middle of the window.
pub(crate) const SCENE_SPACER_W: f32 = SIDE_PANEL_W - SETTINGS_PANEL_W;

/// Size of the Print key on the printer's case, and width of the four mode tabs in the gallery's
/// head (they left the top bar for the panel they belong to).
pub(crate) const PRINT_W: f32 = 140.0;

pub(crate) const PRINT_H: f32 = 42.0;

pub(crate) const TABS_W: f32 = 252.0;

/// The fold caret's box: 40 pt across, so the panel's head (308 pt of inner width, 252 of it the
/// tabs) still holds it with room to spare, and 32 pt tall — the tabs' own buttons. In the rail the
/// caret takes the tile's width instead (`fold_button`), so the rail reads as one column.
pub(crate) const FOLD_W: f32 = 40.0;

pub(crate) const FOLD_H: f32 = 32.0;

/// The drawer's rhythm, in points: its own padding, the gap between two sections, the gap between
/// two rows of a section, and the room left under the last card so it is not glued to the edge.
pub(crate) const PAD: f32 = 16.0;

pub(crate) const SECTION_GAP: f32 = 16.0;

pub(crate) const ROW_GAP: f32 = 10.0;

pub(crate) const SCROLL_FOOT: f32 = 28.0;

/// The width a card had in the old drawer, kept for the layout tests that still measure against it.
#[cfg(test)]
pub(crate) const DRAWER: f32 = 360.0;

/// The width a control may draw on inside a card: the old drawer's padding and the card's, twice.
/// Only the layout tests measure against it now that the controls sit on the strip.
#[cfg(test)]
pub(crate) const COL_W: f32 = DRAWER - 4.0 * PAD;

/// The gap between two settings of the strip under the paper.
pub(crate) const STRIP_GAP: f32 = 16.0;

/// A pictogram chip in the Text settings card: a square paper swatch holding the icon preview.
/// 24 pt with a 4 pt gap fits nine chips across the settings card's 264 pt inner width
/// (9 × 24 + 8 × 4 = 248), so the twenty-five chips (none + twenty-four icons) wrap onto three
/// lines (9 / 9 / 7) instead of four — the fourth row used to be clipped by the bottom of the card.
pub(crate) const ICON_CHIP: f32 = 24.0;

pub(crate) const ICON_CHIP_GAP: f32 = 4.0;

/// A font chip: two fit the card's 264 pt inner width with 6 pt between them
/// (2 × 126 + 6 = 258). The chip carries an "Aa" paper swatch and the face's plain name.
pub(crate) const FONT_CHIP_W: f32 = 126.0;

pub(crate) const FONT_CHIP_H: f32 = 30.0;

pub(crate) const FONT_CHIP_GAP: f32 = 6.0;

pub(crate) const FONT_SWATCH: f32 = 20.0;

/// DESIGN.md: a control's hit area is at least this wide and tall, even when its glyph is smaller.
pub(crate) const HIT: f32 = 36.0;

/// The picker's chip pitch: 24 pt of swatch plus a 4 pt gap. The grid is tighter than HIT pt in
/// both directions, so its hit areas stop at the pitch instead of stealing a neighbour's press.
pub(crate) const ICON_PITCH: f32 = ICON_CHIP + ICON_CHIP_GAP;

/// The build stamp is a footnote, smaller than any label.
pub(crate) const STAMP_FONT: rune::TextStyle = rune::TextStyle::new(10.5, 500.0);

pub fn kit() -> &'static Kit {
    style::kit()
}

/// A small, quiet, upper-case label naming a section or a setting.
pub(crate) fn caption(title: &str) -> El {
    text(title.to_uppercase()).font(type_::LABEL).color(dim())
}

pub(crate) fn field(title: &str, body: El) -> El {
    col().gap(8.0).child(caption(title)).child(body)
}

/// Padding inside a `card`. The right column leaves 288 pt after its own padding, so a card has
/// 264 pt of inner width — the room the strip controls, including the Ink row, must fit in.
pub(crate) const CARD_PAD: f32 = 12.0;

/// A real card: padding, rounded corners, the panel fill and a faint border. The same card the
/// gallery's tiles wear, so the right drawer reads as a stack of cards.
pub(crate) fn card(body: El) -> El {
    col().w_full().padding(CARD_PAD).radius(12.0).fill(panel()).border(1.0, Color::WHITE.alpha(0.06)).child(body)
}

/// A transparent press target centred on a visual box of `w`×`h`. The visual keeps its size, fill
/// and place; only the clickable box grows. It is absolute, so it never changes the layout, and it
/// has no fill, so Rune still hit-tests it as an invisible input area. `size` is HIT×HIT for an
/// isolated control; a control in a tight row passes that row's pitch instead, so neighbours never
/// share a press (see the measured exceptions in the TP-173 tests).
pub(crate) fn hit_area(key: String, label: String, help: Option<String>, w: f32, h: f32, size: (f32, f32), on_press: impl Fn(&mut App) + 'static) -> El {
    let mut e = el()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .absolute((w - size.0) / 2.0, (h - size.1) / 2.0)
        .size(size.0, size.1)
        .on_press(on_press);
    if let Some(help) = help {
        e = e.help(help);
    }
    e
}

/// One setting on one line: its name at the left, its control at the right. The label takes the
/// room the control leaves and wraps inside it rather than running under the control or being cut.
pub(crate) fn row_label(title: &str, tint: Color, control: El, stacked: bool) -> El {
    if stacked {
        col()
            .gap(4.0)
            .child(text(title.to_string()).font(type_::BODY).color(tint))
            .child(control.w_full())
    } else {
        row()
            .w_full()
            .gap(ROW_GAP)
            .center_y()
            .child(text(title.to_string()).font(type_::BODY).color(tint).wrap().grow(1.0).min_w(0.0))
            .child(control)
    }
}

/// A switch and its name. The kit draws the switch's own label in its small faint style, glued to
/// the track, which read as a stray caption; hidden, it stays for the screen reader and the row
/// draws the name whole in the body face.
pub(crate) fn switch_row(title: &str, checked: bool, toggle: fn(&mut App)) -> El {
    row_label(title, ink(), Switch::new(checked).label(title).hide_label().on_toggle(toggle).build(kit()), false)
}

/// The press overlay the copied segmented control uses. Rune keeps `press_over` crate-private;
/// this is the same maths (`rune-kit/src/segmented.rs`), so pressing still lands on `pressed`.
pub(crate) fn segmented_press_over(hover: Color, pressed: Color) -> Color {
    if hover.a >= 0.999 {
        return pressed;
    }
    let a = ((pressed.a - hover.a) / (1.0 - hover.a)).clamp(0.0, 1.0);
    pressed.alpha(a)
}

/// A segmented choice that takes only the room its labels need, so several of them fit on one
/// line of the settings strip. It may have nothing picked (the value lies between its choices).
pub(crate) fn choice_fit(labels: &[&str], selected: Option<usize>, pick: fn(&mut App, usize)) -> El {
    if labels.len() <= 4 {
        // Rune's SegmentedControl reads `text_base` for the picked label AND for a hovered
        // unpicked one (`segmented.rs`: `on || st == Hover`, then the label's `group_color`).
        // Recolouring the whole kit would paint a hovered unpicked label in on-accent ink —
        // near-black on a dark cell in five palettes. Build the same Fit geometry here so only
        // the picked label takes that ink: unpicked cells keep `text_muted` at rest and the
        // kit's normal `text_base` on hover. Longer label lists still use the kit's own control.
        let k = kit();
        let c = &k.c;
        let n = labels.len().max(1);
        let font = rune::TextStyle { line_height: 13.0, ..k.ty.ui };
        let mut root = row()
            .role("radiogroup")
            .focus_group()
            .h(28.0)
            .center_y()
            .radius(6.0)
            .fill(c.layer_01)
            .box_shadow(rune::Shadow { spread: 0.5, color: c.border_base, ..Default::default() })
            .equal_columns(n);
        if let Some(sel) = selected {
            root = root.child(
                el().key("indicator")
                    .h(28.0)
                    .radius(6.0)
                    .fill(coral())
                    .box_shadow(rune::Shadow { spread: 0.5, color: c.border_strong, ..Default::default() })
                    .token_motion(k.motion.control)
                    .a11y_hidden()
                    .grid_cell(sel),
            );
        }
        for (i, l) in labels.iter().enumerate() {
            let on = selected == Some(i);
            let mut label = text((*l).to_string())
                .key("label")
                .font(font)
                .color(if on { on_accent() } else { c.text_muted })
                .truncate()
                .a11y_hidden();
            if !on {
                // The kit's own hover ink: never the accent we gave the picked label.
                label = label.group_color(c.text_base);
            }
            let mut segment = row()
                .key(format!("segment{i}"))
                .role("radio")
                .focusable(true)
                .focus_selected(on)
                .focus_ring(2.0, 1.0, c.border_focus)
                .label(l.to_string())
                .position_in_set(i + 1, n)
                .grow(1.0)
                .shrink()
                .h(28.0)
                .px(12.0)
                .center()
                .radius(6.0)
                .grid_cell(i)
                .child(label);
            // Rune's kit only sets hover/press when `st == Rest && !on`. Keep the same: the
            // hover/press fill on the picked cell would paint over the coral indicator, since
            // segments draw after it in the same grid_cell. The handler stays on every cell.
            if !on {
                segment = segment
                    .hover(c.hover)
                    .press(segmented_press_over(c.hover, c.pressed));
            }
            root = root.child(segment.on_press_tx(move |s: &mut App, _: &mut Tx| pick(s, i)));
        }
        return root;
    }
    let mut r = row().w_full().flex_wrap().gap(6.0);
    for (i, l) in labels.iter().enumerate() {
        let on = selected == Some(i);
        let chip = row()
            .key(format!("choice-{}", i))
            .role("button")
            .label(l.to_string())
            .focusable(true)
            .px(10.0)
            .py(4.0)
            .radius(10.0)
            .center()
            .fill(if on { coral() } else { panel() })
            .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { Color::WHITE.alpha(0.08) })
            .child(text(l.to_string()).font(if on { rune::TextStyle::new(12.0, 600.0) } else { type_::LABEL }).color(if on { style::on_accent() } else { dim() }))
            .on_press(move |s: &mut App| pick(s, i));
        r = r.child(chip);
    }
    r
}

/// One setting of the strip: its name in the small label face, its control right beside it. The
/// strip is narrow now (it lives in the settings column), so a control wider than the room its
/// name leaves wraps under the name rather than running off the column's right edge.
pub(crate) fn strip_item(title: &str, control: El, stacked: bool) -> El {
    if stacked {
        // Fill the card's inner width: without this the column is content-sized and a control
        // as wide as the Font chips (274 pt) pushes its label 10 pt past the 264 pt card edge.
        // With a fixed width the chips and captions wrap inside the card instead.
        col()
            .w_full()
            .gap(4.0)
            .child(text(title.to_string()).font(type_::LABEL).color(dim()))
            .child(control.w_full())
    } else {
        row()
            .gap(8.0)
            .center_y()
            .flex_wrap()
            .child(text(title.to_string()).font(type_::LABEL).color(dim()))
            .child(control)
    }
}

/// A switch and its name on one line of the strip, without the row growing to the stage's width.
pub(crate) fn strip_switch(title: &str, checked: bool, toggle: fn(&mut App)) -> El {
    strip_item(title, Switch::new(checked).label(title).hide_label().on_toggle(toggle).build(kit()), false)
}

/// The Ink control: one caption and two paper swatches, cream with dark ink and dark with cream
/// ink, the chosen polarity outlined in the palette accent. Shared by Text and Image so both tabs
/// pick their polarity the same way. `setter` receives `true` for white on black. The box keeps
/// its size across the selection: only the outline and label colours change, never the type or
/// the border width, so toggling it cannot grow the settings card. The swatches show the polarity,
/// so the visible names can be short; the full phrase lives in the tooltip and accessible label.
pub(crate) fn ink_control(s: &App, inverted: bool, setter: fn(&mut App, bool)) -> El {
    // The two samples are fixed paper colours, the same in every palette; `s` keeps the call sites
    // uniform with the other strip builders.
    let _ = s;
    let paper = style::paper();
    let letter = style::paper_ink();
    let mut choices = row().gap(6.0).center_y();
    for (key, short, full, bg, fg, white_on_black) in [
        ("ink-black-on-white", "Black ink", "Black on white", paper, letter, false),
        ("ink-white-on-black", "White ink", "White on black", letter, paper, true),
    ] {
        let on = inverted == white_on_black;
        choices = choices.child(
            row()
                .key(key)
                .role("button")
                .label(full.to_string())
                .focusable(true)
                .gap(6.0)
                .center_y()
                .px(8.0)
                .py(4.0)
                .radius(10.0)
                .border(2.0, if on { coral() } else { Color::WHITE.alpha(0.08) })
                .help(full)
                .on_press(move |s: &mut App| setter(s, white_on_black))
                .child(
                    el()
                        .key(format!("{key}-swatch"))
                        .size(16.0, 16.0)
                        .radius(4.0)
                        .center()
                        .fill(bg)
                        // The glyph owns the ink colour; the swatch wrapper owns only the paper.
                        // Keying it lets the UI test read each sample's ink through `ElementInfo::text_color`.
                        .child(text("A".to_string()).key(format!("{key}-glyph")).font(rune::TextStyle::new(11.0, 700.0)).color(fg)),
                )
                .child(text(short.to_string()).key(format!("{key}-label")).font(type_::LABEL).color(if on { ink() } else { dim() })),
        );
    }
    row().gap(STRIP_GAP).center_y().child(caption("Ink")).child(choices)
}

/// Ctrl+P / Cmd+P prints, also while a text box has the focus and would otherwise keep the key.
pub(crate) fn print_key(s: &mut App, e: &rune::KeyEvent, _: &mut Tx) -> bool {
    // Escape leaves the box you are writing on: stop editing and show the ticket's ink again.
    if matches!(e.key, rune::Key::Escape) && s.editing.is_some() {
        s.stop_editing();
        return true;
    }
    s.key_shortcut(e)
}

/// The caret that opens or closes the gallery: a rotated chevron in a small box. Closing turns it
/// towards the edge it folds to (`rotate` reads a positive angle as clockwise).
pub(crate) fn fold_button(closing: bool, w: f32) -> El {
    let say = if closing { "Close the gallery" } else { "Open the gallery" };
    row()
        .size(w, FOLD_H)
        .center()
        .radius(10.0)
        .fill(panel())
        .border(1.0, Color::WHITE.alpha(0.08))
        .child(icon(&glyphs::CHEVRON_DOWN, 16.0).color(dim()).rotate(if closing { std::f32::consts::FRAC_PI_2 } else { -std::f32::consts::FRAC_PI_2 }).a11y_hidden())
        .child(hit_area(
            if closing { "fold-shut".to_string() } else { "fold-open".to_string() },
            say.to_string(), Some(say.to_string()),
            w, FOLD_H, (HIT, HIT),
            move |s: &mut App| if closing { s.close_drawer() } else { s.toggle_drawer() },
        ))
}

pub(crate) fn caret(open: bool, key: &'static str, toggle: impl Fn(&mut App) + 'static) -> El {
    row()
        .size(32.0, 26.0)
        .center()
        .radius(8.0)
        .child(icon(&glyphs::CHEVRON_DOWN, 14.0).color(dim()).rotate(if open { std::f32::consts::PI } else { 0.0 }).a11y_hidden())
        // The visual's right edge is the card's inner edge. Passing 28 (not 32) puts the 36 pt
        // box's offset at −4, right-aligning it with the 32 pt glyph so it stays inside the card.
        .child(hit_area(
            key.to_string(),
            if open { "Collapse" } else { "Expand" }.to_string(),
            None,
            28.0, 26.0, (HIT, HIT),
            move |s: &mut App| toggle(s),
        ))
}

pub(crate) fn fold_panel(title: &str, open: bool, key: &'static str, toggle: fn(&mut App), body: El) -> El {
    let mut panel = col().w_full().gap(ROW_GAP).child(row().w_full().center_y().gap(8.0)
        .child(caption(title).grow(1.0).min_w(0.0))
        .child(caret(open, key, toggle)));
    if open { panel = panel.child(body); }
    panel
}
