//! The window: a top bar, the stage (the printer and its ticket), and the gallery — a panel of
//! themes when it is open, a slim rail of modes down the left edge when it is shut.

mod ghost;
mod write;

pub(crate) use ghost::*;
pub(crate) use write::*;

use rune::tok::{motion, type_};
use rune::{Color, Cx, Drag, El, FileDialogOptions, Phase, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Progress, ScrollBar, SegmentedControl, Switch, TextInput, glyphs};

use crate::app::{App, Link, Mode, RightSection};
use crate::fx;
use crate::jobs::clamp_copies;
use crate::protocol;
use crate::render::{self, Align, CodeKind, Dither, EcLevel, Family, FontChoice, FrameId, Theme};
use crate::style::{self, amber, coral, dim, ink, mint, on_accent, panel, pink, red};
use crate::update::{self, Update};
use crate::version;
use crate::voice;

/// Width of the galleries column on the left, in points, when the gallery is open. Wider than the
/// settings column: the panel leaves 308 pt of inner width, enough for three theme thumbnails in a
/// row (92 pt each, 10 apart, 296 in all) where the narrower settings column left 268 and wrapped
/// them two by two.
const SIDE_PANEL_W: f32 = 340.0;
/// Width of the mode rail on the left, in points, when the gallery is shut: four square tiles and
/// a caret, and nothing else. It takes the old left spacer's place — the stage is no longer centred
/// while it stands, it is as wide as the window leaves it.
const RAIL_W: f32 = 72.0;
/// The rail's padding: a tile is `RAIL_W - 2 * RAIL_PAD` on a side, so the tiles are squares with
/// a little of the rail's fill showing either side of them.
const RAIL_PAD: f32 = 6.0;
/// Width of the printer/settings column on the right, in points. 280, not 300: its controls wrap
/// (the density and the copies on one line, the Scan key beside its caption), so the extra 20 pt
/// bought it nothing, and at 300 the row asked for more than the smallest window holds — the Scan
/// key was cut off at the right edge. Every point given back here goes to the stage.
const SETTINGS_PANEL_W: f32 = 320.0;
/// The room the galleries column takes from the stage beyond what the right one does, given back to
/// the stage on its right (a child of the row, see `view`) so the printer and its ticket stay in the
/// middle of the window instead of drifting 60 pt towards the galleries. Only the open gallery has
/// this counterpart: the shut rail is 64 pt and leaves the stage the whole middle of the window.
const SCENE_SPACER_W: f32 = SIDE_PANEL_W - SETTINGS_PANEL_W;
/// Size of the Print key on the printer's case, and width of the four mode tabs in the gallery's
/// head (they left the top bar for the panel they belong to).
const PRINT_W: f32 = 140.0;
const PRINT_H: f32 = 42.0;
const TABS_W: f32 = 252.0;
/// The fold caret's box: 40 pt across, so the panel's head (308 pt of inner width, 252 of it the
/// tabs) still holds it with room to spare, and 32 pt tall — the tabs' own buttons. In the rail the
/// caret takes the tile's width instead (`fold_button`), so the rail reads as one column.
const FOLD_W: f32 = 40.0;
const FOLD_H: f32 = 32.0;
/// The drawer's rhythm, in points: its own padding, the gap between two sections, the gap between
/// two rows of a section, and the room left under the last card so it is not glued to the edge.
const PAD: f32 = 16.0;
const SECTION_GAP: f32 = 16.0;
const ROW_GAP: f32 = 10.0;
const SCROLL_FOOT: f32 = 28.0;
/// The width a card had in the old drawer, kept for the layout tests that still measure against it.
#[cfg(test)]
const DRAWER: f32 = 360.0;
/// The width a control may draw on inside a card: the old drawer's padding and the card's, twice.
/// Only the layout tests measure against it now that the controls sit on the strip.
#[cfg(test)]
const COL_W: f32 = DRAWER - 4.0 * PAD;
/// The gap between two settings of the strip under the paper.
const STRIP_GAP: f32 = 16.0;
/// A pictogram chip in the Text settings card: a square paper swatch holding the icon preview.
/// 24 pt with a 4 pt gap fits nine chips across the settings card's 264 pt inner width
/// (9 × 24 + 8 × 4 = 248), so the twenty-five chips (none + twenty-four icons) wrap onto three
/// lines (9 / 9 / 7) instead of four — the fourth row used to be clipped by the bottom of the card.
const ICON_CHIP: f32 = 24.0;
const ICON_CHIP_GAP: f32 = 4.0;
/// A font chip: two fit the card's 264 pt inner width with 6 pt between them
/// (2 × 126 + 6 = 258). The chip carries an "Aa" paper swatch and the face's plain name.
const FONT_CHIP_W: f32 = 126.0;
const FONT_CHIP_H: f32 = 30.0;
const FONT_CHIP_GAP: f32 = 6.0;
const FONT_SWATCH: f32 = 20.0;
/// DESIGN.md: a control's hit area is at least this wide and tall, even when its glyph is smaller.
const HIT: f32 = 36.0;
/// The picker's chip pitch: 24 pt of swatch plus a 4 pt gap. The grid is tighter than HIT pt in
/// both directions, so its hit areas stop at the pitch instead of stealing a neighbour's press.
const ICON_PITCH: f32 = ICON_CHIP + ICON_CHIP_GAP;
/// The build stamp is a footnote, smaller than any label.
const STAMP_FONT: rune::TextStyle = rune::TextStyle::new(10.5, 500.0);

/// The width of the left column: the gallery's panel when it is open, the rail when it is shut.
fn left_column_w(open: bool) -> f32 {
    if open { SIDE_PANEL_W } else { RAIL_W }
}

/// A mode tile's side: the rail's width minus its padding on either side, so the tiles are squares.
fn rail_tile_side() -> f32 {
    RAIL_W - 2.0 * RAIL_PAD
}

pub fn kit() -> &'static Kit {
    style::kit()
}

/// A small, quiet, upper-case label naming a section or a setting.
fn caption(title: &str) -> El {
    text(title.to_uppercase()).font(type_::LABEL).color(dim())
}

fn field(title: &str, body: El) -> El {
    col().gap(8.0).child(caption(title)).child(body)
}

/// Padding inside a `card`. The right column leaves 288 pt after its own padding, so a card has
/// 264 pt of inner width — the room the strip controls, including the Ink row, must fit in.
const CARD_PAD: f32 = 12.0;

/// A real card: padding, rounded corners, the panel fill and a faint border. The same card the
/// gallery's tiles wear, so the right drawer reads as a stack of cards.
fn card(body: El) -> El {
    col().w_full().padding(CARD_PAD).radius(12.0).fill(panel()).border(1.0, Color::WHITE.alpha(0.06)).child(body)
}

/// A transparent press target centred on a visual box of `w`×`h`. The visual keeps its size, fill
/// and place; only the clickable box grows. It is absolute, so it never changes the layout, and it
/// has no fill, so Rune still hit-tests it as an invisible input area. `size` is HIT×HIT for an
/// isolated control; a control in a tight row passes that row's pitch instead, so neighbours never
/// share a press (see the measured exceptions in the TP-173 tests).
fn hit_area(key: String, label: String, help: Option<String>, w: f32, h: f32, size: (f32, f32), on_press: impl Fn(&mut App) + 'static) -> El {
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
fn row_label(title: &str, tint: Color, control: El, stacked: bool) -> El {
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
fn switch_row(title: &str, checked: bool, toggle: fn(&mut App)) -> El {
    row_label(title, ink(), Switch::new(checked).label(title).hide_label().on_toggle(toggle).build(kit()), false)
}

/// The press overlay the copied segmented control uses. Rune keeps `press_over` crate-private;
/// this is the same maths (`rune-kit/src/segmented.rs`), so pressing still lands on `pressed`.
fn segmented_press_over(hover: Color, pressed: Color) -> Color {
    if hover.a >= 0.999 {
        return pressed;
    }
    let a = ((pressed.a - hover.a) / (1.0 - hover.a)).clamp(0.0, 1.0);
    pressed.alpha(a)
}

/// A segmented choice that takes only the room its labels need, so several of them fit on one
/// line of the settings strip. It may have nothing picked (the value lies between its choices).
fn choice_fit(labels: &[&str], selected: Option<usize>, pick: fn(&mut App, usize)) -> El {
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
fn strip_item(title: &str, control: El, stacked: bool) -> El {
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
fn strip_switch(title: &str, checked: bool, toggle: fn(&mut App)) -> El {
    strip_item(title, Switch::new(checked).label(title).hide_label().on_toggle(toggle).build(kit()), false)
}

/// The Ink control: one caption and two paper swatches, cream with dark ink and dark with cream
/// ink, the chosen polarity outlined in the palette accent. Shared by Text and Image so both tabs
/// pick their polarity the same way. `setter` receives `true` for white on black. The box keeps
/// its size across the selection: only the outline and label colours change, never the type or
/// the border width, so toggling it cannot grow the settings card. The swatches show the polarity,
/// so the visible names can be short; the full phrase lives in the tooltip and accessible label.
fn ink_control(s: &App, inverted: bool, setter: fn(&mut App, bool)) -> El {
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

/// Size of a theme's picture in the gallery, in points.
const THEME_W: f32 = 92.0;
const THEME_H: f32 = 118.0;
/// Size of a picture in the Image gallery: landscape, so a photo is not squashed.
const PIC_W: f32 = 118.0;
const PIC_H: f32 = 92.0;

/// The name under a tile: small, over two lines at most. A file name has no spaces to break on,
/// so it wraps anywhere rather than losing its end to an ellipsis on a single line.
const TILE_NAME: rune::TextStyle = rune::TextStyle::new(11.0, 500.0).lh(14.0);
/// The picked tile's name: the same face at weight 600, so selection is not colour alone.
const TILE_NAME_PICKED: rune::TextStyle = rune::TextStyle { weight: 600.0, ..TILE_NAME };

/// What both pickers show for one choice: its picture in a box (lit coral when picked), a star in
/// the corner to favorite it, and its name underneath. `picture` is the box itself, already set up
/// to be clicked and dragged; the star sits beside it, not inside, so pressing it never starts a drag.
fn pick_tile(w: f32, h: f32, key: &str, name: &str, picked: bool, fav: bool, picture: El, on_star: impl Fn(&mut App) + 'static) -> El {
    // The dark 20 pt circle stays exactly where it was; an invisible 36 pt box over it takes the
    // press, so the star is easy to hit without covering more of the thumbnail than before.
    let star = el()
        .absolute(w - 24.0, 4.0)
        .size(20.0, 20.0)
        .child(
            col()
                .size(20.0, 20.0)
                .radius(10.0)
                .center()
                .fill(Color::BLACK.alpha(if fav { 0.6 } else { 0.4 }))
                .child(text(if fav { "★" } else { "☆" }.to_string()).font(type_::LABEL).color(if fav { amber() } else { Color::WHITE.alpha(0.7) })),
        )
        .child(hit_area(
            format!("{key}-star"),
            if fav { format!("Remove {name} from favorites") } else { format!("Add {name} to favorites") },
            None,
            20.0, 20.0, (HIT, HIT),
            on_star,
        ));
    let mut frame = col().w(w).h(h).child(picture).child(star);
    if picked {
        // A 2 pt rule under the picture: the same coral as the border, and a shape the
        // headless tree can measure, so the picked tile carries more than an ink change.
        frame = frame.child(
            el()
                .key(format!("{key}-picked"))
                .absolute(0.0, h - 2.0)
                .size(w, 2.0)
                .radius(1.0)
                .fill(coral())
                .a11y_hidden(),
        );
    }
    col()
        .gap(4.0)
        .w(w)
        .child(frame)
        .child(text(name.to_string()).font(if picked { TILE_NAME_PICKED } else { TILE_NAME }).color(if picked { ink() } else { dim() }).wrap_anywhere().max_lines(2).w_full())
}

/// Whether `family` has a theme in `themes` (the gallery's list for one printer).
fn family_has_themes(themes: &[Theme], family: Family) -> bool {
    themes.iter().any(|t| t.family() == Some(family))
}

/// Whether the gallery draws `family`'s header at all: a group with nothing on this printer is
/// left out whole instead of naming itself over an empty row. "My themes" is the folder's own
/// panel and stays even empty — but only on the roll, since a custom theme is a pocket ticket.
fn family_is_shown(themes: &[Theme], family: Family, target: render::Target) -> bool {
    family_has_themes(themes, family) || (family == Family::Mine && target == render::Target::Pocket)
}

/// One tile of the theme gallery: the ticket's small picture in a box, lit coral when picked,
/// with its star in the corner and its drag toward the printer. The gallery's filter draws a
/// starred theme only once, and `scope` keeps Favorites keys apart from family keys.
fn theme_tile(s: &App, theme: Theme, scope: &str) -> El {
    let picked = s.theme == theme;
    let dragging = s.drag.as_ref().is_some_and(|d| d.theme == Some(theme) && d.travel >= crate::app::DRAG_MIN);
    let key = format!("{scope}theme-{}", theme.id());
    let picture = el()
        .key(key.clone())
        .role("button")
        .label(theme.name().to_string())
        .focusable(true)
        .focus_selected(picked)
        .size(THEME_W, THEME_H)
        .radius(10.0)
        .fill(Color::BLACK.alpha(0.35))
        .border(if picked { 2.0 } else { 1.0 }, if picked { coral() } else { Color::WHITE.alpha(0.08) })
        .opacity(if dragging { 0.35 } else { 1.0 })
        .on_drag(move |s: &mut App, d: &mut Drag, _: &mut Tx| match d.phase {
            Phase::Down => s.theme_drag_start(theme),
            Phase::Move => s.drag_move(d.dx, d.dy),
            Phase::Up => s.drag_end(d.cancelled()),
        });
    let picture = match s.theme_thumbs.get(&theme) {
        Some(image) => picture.pixels_fit(image.pixels(), SurfaceFit::Fit),
        None => picture,
    };
    pick_tile(THEME_W, THEME_H, &key, theme.name(), picked, s.is_fav_theme(theme), picture, move |s: &mut App| s.toggle_fav_theme(theme))
}

/// The drawer's grid of the writing themes: a small picture of each ticket, grouped, with family
/// captions, the favourites header and the user folder's controls. It is the Text mode's whole
/// gallery, shown again in the left panel after the horizontal strip above the stage was turned
/// down.
fn theme_gallery(s: &App) -> El {
    let label_target = s.on_a_label_printer();
    let target = if label_target { render::Target::Label } else { render::Target::Pocket };
    let available = render::themes_for(target);
    if available.is_empty() && label_target {
        return col()
            .w_full()
            .gap(8.0)
            .child(caption("Themes"))
            .child(text("No label themes yet. Use Image for now.".to_string()).font(type_::LABEL).color(dim()).wrap());
    }
    let mut grid = col().w_full().gap(12.0);
    let favorites: Vec<Theme> = s.favorite_themes().into_iter().filter(|t| t.target() == target).collect();
    // A starred ticket lives in Favorites only: drawing it again under its family gave the same
    // theme two tiles and two stars. Compare ids, not Theme values: a reloaded custom theme can
    // have a different index while its saved favourite id is unchanged.
    let favorite_ids: std::collections::HashSet<&str> = favorites.iter().map(|t| t.id()).collect();
    if !favorites.is_empty() {
        let mut tiles = row().w_full().flex_wrap().gap(10.0);
        for theme in &favorites {
            tiles = tiles.child(theme_tile(s, *theme, "fav-"));
        }
        grid = grid.child(text("★  Favorites".to_string()).font(type_::LABEL).color(amber())).child(tiles);
    }
    // Plain has no family: it leads the gallery under its own short caption, instead of being
    // fused into a group's header (a group emptied by favorites would say "Plain · Shops" over
    // nothing but Plain). A starred Plain is already above and is not drawn twice here.
    if available.contains(&Theme::Plain) && !favorite_ids.contains(Theme::Plain.id()) {
        let tiles = row().w_full().flex_wrap().gap(10.0).child(theme_tile(s, Theme::Plain, ""));
        grid = grid.child(text("Plain".to_string()).font(type_::LABEL).color(dim())).child(tiles);
    }
    for family in Family::ALL {
        let themes: Vec<Theme> = available.iter().copied()
            .filter(|t| t.family() == Some(family))
            .filter(|t| !favorite_ids.contains(t.id()))
            .collect();
        // A family with nothing left for this printer keeps no header: a label printer was being
        // shown every empty pocket group, and the roll printer a "Labels" one. The check runs on
        // the filtered list, so favouriting a whole group no longer leaves an empty caption.
        if !family_is_shown(&themes, family, target) {
            continue;
        }
        let mut tiles = row().w_full().flex_wrap().gap(10.0);
        let label = family.label().to_string();
        for theme in &themes {
            tiles = tiles.child(theme_tile(s, *theme, ""));
        }
        if family == Family::Mine {
            // The user's own themes: files in a folder, added and removed without recompiling.
            let header = row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text(label).font(type_::LABEL).color(dim()))
                .child(row().grow(1.0))
                .child(Button::new("Open folder").variant(ButtonVariant::Ghost).on_press(|s: &mut App| s.open_themes_folder()).build(kit()))
                .child(Button::new("Reload").variant(ButtonVariant::Ghost).on_press(|s: &mut App| s.reload_themes()).build(kit()));
            grid = grid.child(header);
            if themes.is_empty() {
                grid = grid.child(text("Drop a .json theme file in the folder to add your own; delete it to remove it.".to_string()).font(type_::LABEL).color(dim()).wrap());
            } else {
                grid = grid.child(tiles);
            }
            for problem in s.theme_report.errors.iter().take(3) {
                grid = grid.child(text(problem.clone()).font(type_::LABEL).color(coral()).wrap());
            }
            continue;
        }
        grid = grid.child(text(label).font(type_::LABEL).color(dim())).child(tiles);
    }
    // Plain content, no window of its own: the drawer scrolls it with the rest of its column, and
    // two nested scroll bars would fight for the wheel.
    col().w_full().gap(8.0).child(caption("Themes")).child(grid)
}

/// The profile picture of a theme that shows one (the tweet): a file, not a line on the paper, so
/// it keeps a picker of its own in the settings strip.
fn avatar_pick(s: &App) -> Option<El> {
    let label = s.theme.fields().iter().find(|f| f.key == "avatar")?.label;
    let path = s.theme_edits.get("avatar").map(|e| e.display().0.trim().to_string()).unwrap_or_default();
    let name = path.rsplit(['\\', '/']).next().unwrap_or("").to_string();
    let choose = if path.is_empty() { "Choose…" } else { "Change…" };
    Some(
        strip_item(
            label,
            row()
                .gap(8.0)
                .center_y()
                .child(
                    Button::new(choose)
                        .on_press_tx(move |_s: &mut App, tx: &mut Tx| {
                            let dialog = FileDialogOptions { title: "Choose a profile picture".into(), ..Default::default() }
                                .filter("Pictures", &["png", "jpg", "jpeg", "bmp", "gif", "webp"]);
                            tx.open_file(dialog, move |s: &mut App, result, _| {
                                // Errors are dropped here, so a dialog already showing (Rune's
                                // "already open") is a no-op already, and a picker that cannot
                                // open leaves the avatar as it was.
                                if let Ok(Some(path)) = result {
                                    s.edit_for("avatar").replace_text(path.to_string_lossy().to_string());
                                    s.touch();
                                }
                            });
                        })
                        .build(kit()),
                )
                .child(
                    Button::new("Clear")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut App| {
                            s.edit_for("avatar").replace_text("");
                            s.touch();
                        })
                        .build(kit()),
                )
                .child(
                    text(if name.is_empty() { "a ring with the initials".to_string() } else { name })
                        .font(type_::LABEL)
                        .color(dim())
                        .max_w(120.0)
                        .truncate(),
                ),
        false,
        ),
    )
}

/// What the panel still holds of a theme's little form: the switches that change how a silly form
/// is drawn (Shuffle, Blank form, the closing line). They are not text on the ticket, so they have
/// no place on the paper. Every field itself is written on the ticket now (the bar catches the few
/// parts a theme cannot say where they are).
fn form_switches(s: &App) -> Option<El> {
    let mut out = col().gap(ROW_GAP);
    let mut any = false;
    if s.theme.shuffles() {
        let mut buttons = row().gap(8.0).center_y().child(Button::new("Shuffle").variant(ButtonVariant::Ghost).on_press(|s: &mut App| s.shuffle_form()).build(kit()));
        if s.theme.is_form() {
            buttons = buttons.child(Button::new("Blank form").variant(ButtonVariant::Ghost).on_press(|s: &mut App| s.blank_form()).build(kit()));
        }
        out = out.child(buttons);
        any = true;
    }
    if s.theme.is_form() {
        out = out.child(switch_row("Closing line", s.closing_line, |s: &mut App| {
            s.closing_line = !s.closing_line;
            s.touch();
        }));
        any = true;
    }
    any.then_some(out)
}

// One "Aa" raster per face. The bytes are cached here so rebuilding the view does not rasterize
// fifteen samples each frame; ImageCache::rgba deduplicates the handle by content, so asking for
// it again is cheap and the same picture is reused.
thread_local! {
    static FONT_SAMPLES: std::cell::RefCell<std::collections::HashMap<FontChoice, (u32, u32, std::sync::Arc<[u8]>)>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

fn font_preview(s: &App, choice: FontChoice) -> Option<rune::Image> {
    let cache = s.images.as_ref()?;
    let (w, h, bytes) = FONT_SAMPLES.with(|samples| {
        let mut samples = samples.borrow_mut();
        if let Some(seen) = samples.get(&choice) { return Some(seen.clone()); }
        let bitmap = choice.sample_bitmap().ok()?;
        let (w, h, rgba) = render::icon_rgba(&bitmap);
        let seen = (w, h, std::sync::Arc::from(rgba));
        samples.insert(choice, seen.clone());
        Some(seen)
    })?;
    let image = cache.rgba(w, h, bytes);
    if rune::is_headless() { let _ = image.wait(); }
    Some(image)
}

/// The full font list as wrapped chips, each with its "Aa" sample and its plain name. Unlike the
/// old five-label segmented row this does not guess the face from the label: the line under the
/// chips names the file fontdue actually opened, so a missing display face reads "Arial (fallback)"
/// instead of pretending to be "Old English". The marker is the same as every other choice: a
/// 2 pt accent border and a heavier name, never colour alone (TP-84b).
fn font_picker(s: &App) -> El {
    let current = s.text_opts.font;
    let mut chips = row().key("font-chips").w_full().gap(FONT_CHIP_GAP).flex_wrap();
    for choice in FontChoice::ALL {
        let on = choice == current;
        let mut chip = row()
            .key(format!("font-chip-{}", choice.id()))
            .role("button")
            .label(choice.display_name().to_string())
            .help(format!("{} · {}", choice.display_name(), choice.label()))
            .focusable(true)
            .focus_selected(on)
            .w(FONT_CHIP_W)
            .h(FONT_CHIP_H)
            .px(6.0)
            .gap(FONT_CHIP_GAP)
            .center_y()
            .radius(10.0)
            .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { Color::WHITE.alpha(0.08) });
        if let Some(image) = font_preview(s, choice) {
            chip = chip.child(
                el()
                    .key(format!("font-sample-{}", choice.id()))
                    .size(FONT_SWATCH, FONT_SWATCH)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit),
            );
        }
        chip = chip.child(
            text(choice.display_name().to_string())
                .key(format!("font-name-{}", choice.id()))
                .font(if on { rune::TextStyle::new(12.0, 600.0) } else { type_::LABEL })
                .color(ink()),
        );
        chips = chips.child(chip.on_press(move |s: &mut App| {
            s.text_opts.font = choice;
            s.touch();
        }));
    }
    col()
        .w_full()
        .gap(8.0)
        .child(chips)
        .child(
            text(format!("Rendered with: {}", current.resolved_face()))
                .key("font-resolved-face")
                .font(type_::LABEL)
                .color(dim()),
        )
}

/// The Text settings, on the strip under the paper. Font, size, alignment and white on black
/// only dress a plain sheet; a themed ticket draws its own type, so its line is a reminder of
/// what the theme is for instead. The profile picture a theme asks for (the tweet) rides along.
fn text_settings(s: &App) -> El {
    let o = s.text_opts;
    let mut out = row().w_full().gap(STRIP_GAP).center_y().flex_wrap();
    if s.theme == Theme::Plain {
        let size_ix = [22.0, 32.0, 48.0, 72.0].iter().position(|p| *p == o.px).unwrap_or(1);
        let align_ix = [Align::Left, Align::Center, Align::Right].iter().position(|a| *a == o.align).unwrap_or(0);
        out = out
            .child(strip_item("Font", font_picker(s), true))
            .child(strip_item(
                "Size",
                choice_fit(&["S", "M", "L", "XL"], Some(size_ix), |s, i| {
                    s.text_opts.px = [22.0, 32.0, 48.0, 72.0][i];
                    s.touch();
                }),
                true,
            ))
            .child(strip_item(
                "Align",
                choice_fit(&["Left", "Center", "Right"], Some(align_ix), |s, i| {
                    s.text_opts.align = [Align::Left, Align::Center, Align::Right][i];
                    s.touch();
                }),
                true,
            ))
            .child(ink_control(s, o.invert, |s: &mut App, white_on_black| {
                s.text_opts.invert = white_on_black;
                s.touch();
            }));
    } else {
        out = out.child(text(s.theme.tagline().to_string()).font(type_::LABEL).color(dim()).truncate());
    }
    if let Some(pick) = avatar_pick(s) {
        out = out.child(pick);
    }
    out
}

/// The Text-mode pictogram picker, under the strip in the Theme settings card: a "none" chip that
/// removes every pictogram, then every vendored icon in alphabetical order, each a small paper
/// swatch with its preview fitted in. Promoting the last-picked chip keeps its coral border in the
/// first line however far down the list it sits. The icon's name is the tooltip, not a visible
/// caption. A press *adds* that pictogram to the ticket — `add_icon` appends a placement and
/// touches the app, so the preview rebuilds on the next frame.
///
/// With forty-two icons the chips wrap onto five lines. They live in a viewport fixed at three
/// lines (80 pt): the overflow scrolls instead of growing the card, so adding an icon no longer
/// pushes the card's bottom down — the defect the old three-line row used to guard against. A
/// quiet caption and a down chevron under the viewport say that more icons wait below, since the
/// scroll bar follows the system preference and hides at rest.
///
/// Under the caption, the pictograms actually on the ticket are listed as compact chips, each with
/// a cross to remove just that one. The row is one chip tall and clipped, so pinning a dozen icons
/// never grows the card. Every pocket theme can hold them now (Plain, Fine, Receipt — all of them),
/// so the picker is shown on every Text-mode ticket.
fn pictogram_section(s: &App) -> El {
    let paper = style::paper();
    let chosen = s.icon.trim();
    let mut tiles = row().w_full().gap(ICON_CHIP_GAP).flex_wrap();

    // The first chip removes every pictogram. A small close cross stands in for the icon preview.
    let none_on = chosen.is_empty();
    tiles = tiles.child(
        el()
            .size(ICON_CHIP, ICON_CHIP)
            .radius(6.0)
            .center()
            .fill(paper)
            .border(if none_on { 2.0 } else { 1.0 }, if none_on { coral() } else { ink().alpha(0.12) })
            // Paper swatch: draw with the paper kit's own ink, which is dark in every palette.
            // `ink()` is white in the default palette and vanished against the cream fill.
            .child(icon(&glyphs::CLOSE, 16.0).color(style::paper_kit().c.text_base))
            .child(hit_area(
                "icon-none".to_string(),
                "Remove all pictograms".to_string(),
                Some("Remove all pictograms".to_string()),
                ICON_CHIP, ICON_CHIP, (ICON_PITCH, ICON_PITCH),
                |s: &mut App| {
                    s.placements.clear();
                    s.set_icon("");
                },
            )),
    );

    // The chosen pictogram leads the alphabetical list so its coral border is always on screen.
    // It is skipped in the main pass below, so no chip is duplicated, and a stale or unknown name
    // in state simply adds no chip — every vendored icon still appears exactly once.
    let mut names: Vec<&'static str> = Vec::with_capacity(render::svg::ICONS.len());
    if let Some(&(name, _)) = render::svg::ICONS.iter().find(|(name, _)| *name == chosen) {
        names.push(name);
    }
    names.extend(render::svg::ICONS.iter().map(|(name, _)| *name).filter(|name| *name != chosen));

    for name in names {
        let on = chosen == name;
        let mut chip = el()
            .size(ICON_CHIP, ICON_CHIP)
            .radius(6.0)
            .center()
            .fill(paper)
            .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { ink().alpha(0.12) });
        if let Some(image) = s.icon_thumbs.get(name) {
            // Fit the preview inside a square inset of the paper swatch. Painting the pixels on
            // the chip itself cropped a wide glyph at the swatch's edge; a centred child keeps the
            // picture, the paper fill underneath and the chip's border, press and tooltip intact.
            chip = chip.child(
                el()
                    .size(ICON_CHIP - 4.0, ICON_CHIP - 4.0)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit),
            );
        }
        // The press lives on a transparent overlay, not on the swatch: a 28 pt box covers the
        // 24 pt chip and meets its neighbours exactly (pitch = chip + gap), so no press is stolen.
        chip = chip.child(hit_area(
            format!("icon-{name}"), name.to_string(), Some(name.to_string()),
            ICON_CHIP, ICON_CHIP, (ICON_PITCH, ICON_PITCH),
            move |s: &mut App| s.add_icon(name),
        ));
        tiles = tiles.child(chip);
    }
    // Three lines tall and clipped: `scroll` overflows the row's wrapped lines inside the fixed
    // height, and `scroll_bar` overlays a wheel/drag thumb. `take_box_placement` (called by
    // `scroll_bar`) moves this fixed height onto the scroll bar's wrapper, so the viewport fills
    // exactly 80 pt and the card keeps its height however many icons there are.
    const VIEW_H: f32 = ICON_CHIP * 3.0 + ICON_CHIP_GAP * 2.0;
    let viewport = col()
        .key("pictogram-scroll")
        .w_full()
        .h(VIEW_H)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(tiles);
    // A scroll bar only follows the system preference and fades out at rest, so on its own it
    // cannot tell a user that the three visible lines are not the whole set. This hint does. It
    // uses the palette's own secondary ink — the same as the other disclosure rows — so it reads
    // on the card in every palette, and one line at 14 pt adds no noticeable height to the card.
    let more = row()
        .gap(4.0)
        .center_y()
        .h(14.0)
        .child(caption("Scroll for more"))
        .child(icon(&glyphs::CHEVRON_DOWN, 14.0).color(dim()).a11y_hidden());
    let mut out = col().w_full().gap(ROW_GAP).child(caption("Pictogram"));
    if !s.placements.is_empty() {
        // The pictograms on the ticket, one compact chip each. Rebuilt every frame, so the index
        // captured by each cross always matches the placement it removes, even after earlier ones
        // go. Fixed at one chip tall and clipped, so the card never grows however many are pinned.
        let mut placed = row().w_full().gap(ICON_CHIP_GAP).flex_wrap().h(ICON_CHIP).clip_rounded(0.0);
        for (index, p) in s.placements.iter().enumerate() {
            let mut chip = col()
                .key(format!("placed-icon-{index}"))
                .size(34.0, ICON_CHIP)
                .radius(6.0)
                .fill(paper)
                .border(1.0, ink().alpha(0.12))
                .help(format!("{} ({}, {})", p.name, p.x, p.y));
            if let Some(image) = s.icon_thumbs.get(p.name.as_str()) {
                chip = chip.child(el().key("preview").absolute(2.0, 2.0).size(20.0, 20.0).pixels_fit(image.pixels(), SurfaceFit::Fit));
            }
            // The cross sits at the chip's right edge. Paper-kit ink is dark, so it reads on the
            // cream swatch in every palette; its own label names the pictogram it removes.
            let cross = el()
                .key(format!("placed-icon-close-{index}"))
                .role("button")
                .label(format!("Remove {}", p.name))
                .focusable(true)
                .absolute(22.0, 6.0)
                .size(12.0, 12.0)
                .center()
                .on_press(move |s: &mut App| s.remove_icon(index))
                .child(icon(&glyphs::CLOSE, 11.0).color(style::paper_kit().c.text_base));
            placed = placed.child(chip.child(cross));
        }
        out = out.child(placed);
    }
    out.child(viewport.scroll_bar(kit())).child(more)
}

/// The named tickets in the right column: type a name, press Save, then press a chip to put that
/// ticket back or its little cross to forget it. The row is one chip tall and clipped, like the
/// pictograms pinned to the ticket above it, so saving a dozen names never grows the card. Bad or
/// empty names set `App::error`, which the window already shows in its error banner.
fn preset_section(s: &App) -> El {
    const CHIP_H: f32 = 24.0;
    const CHIP_GAP: f32 = 4.0;
    const CROSS: f32 = 14.0;

    let name = row()
        .w_full()
        .gap(ROW_GAP)
        .center_y()
        .child(
            TextInput::new(&s.preset_name)
                .placeholder("Preset name")
                .width(None)
                .on_key(print_key)
                .on_edit(|s: &mut App| &mut s.preset_name)
                .build(kit())
                .grow(1.0)
                .min_w(0.0),
        )
        .child(Button::new("Save").on_press(|s: &mut App| {
            // Read the box at press time: the closure cannot hold a borrow of `s` across `save_preset`.
            let name = s.preset_name.display().0.trim().to_string();
            s.save_preset(&name);
        }).build(kit()));

    let out = col().w_full().gap(ROW_GAP).child(caption("Presets")).child(name);
    if s.presets().is_empty() {
        return out.child(text("Save a ticket to pin it here.".to_string()).font(type_::LABEL).color(dim()).wrap());
    }
    let mut chips = row().key("preset-chips").w_full().gap(CHIP_GAP).flex_wrap().h(CHIP_H).clip_rounded(0.0);
    for preset in s.presets() {
        let pname = preset.name.clone();
        let apply_name = pname.clone();
        let del_name = pname.clone();
        // The name and the cross are siblings, not nested press targets: a press on the cross must
        // delete, never also apply the ticket the chip names.
        chips = chips.child(
            row()
                .h(CHIP_H)
                .gap(4.0)
                .center_y()
                .px(6.0)
                .radius(6.0)
                .fill(panel())
                .border(1.0, Color::WHITE.alpha(0.08))
                .child(
                    el()
                        .key(format!("preset-{pname}"))
                        .role("button")
                        .label(pname.clone())
                        .focusable(true)
                        .on_press(move |s: &mut App| s.apply_preset(&apply_name))
                        .child(text(pname.clone()).font(type_::LABEL).color(ink()).max_w(140.0).truncate()),
                )
                .child(
                    el()
                        .key(format!("preset-del-{del_name}"))
                        .role("button")
                        .label(format!("Remove preset {del_name}"))
                        .focusable(true)
                        .size(CROSS, CROSS)
                        .center()
                        .radius(CROSS / 2.0)
                        .on_press(move |s: &mut App| s.delete_preset(&del_name))
                        .child(icon(&glyphs::CLOSE, 11.0).color(dim())),
                ),
        );
    }
    out.child(chips)
}

/// Thumbnails per row in the gallery, and their size in points.
const THUMB: f32 = 80.0;

/// Whether a file dialog error only means one was already showing. Rune allows a single dialog
/// and answers a second request with this error instead of queueing it, so a slow native dialog
/// (or a second click on the button) is not a failure: it deserves no banner.
fn is_busy_dialog(message: &str) -> bool {
    message.contains("already open")
}

/// A folder of pictures to pick from, and the switch that prints new arrivals by itself.
fn gallery_section(s: &App) -> El {
    let g = &s.gallery;
    let folder = g.folder_name().unwrap_or_else(|| "No folder yet".into());
    let head = row()
        .gap(8.0)
        .center_y()
        .child(text(folder).font(type_::BODY).color(if g.dir.is_some() { ink() } else { dim() }).grow(1.0).min_w(0.0).truncate())
        .child(
            Button::new("File…")
                .on_press_tx(|_: &mut App, tx: &mut Tx| {
                    let options = FileDialogOptions { title: "Choose a picture".into(), ..Default::default() }
                        .filter("Pictures", &["png", "jpg", "jpeg", "bmp", "gif", "webp"]);
                    tx.open_file(options, |s: &mut App, result, _| match result {
                        Ok(Some(path)) => s.choose_picture(path),
                        Ok(None) => {}
                        Err(e) => {
                            let why = e.to_string();
                            if !is_busy_dialog(&why) {
                                s.error = Some(why);
                            }
                        }
                    });
                })
                .build(kit()),
        )
        .child(
            Button::new(if g.dir.is_some() { "Folder…" } else { "Choose folder…" })
                .on_press_tx(|_: &mut App, tx: &mut Tx| {
                    let options = FileDialogOptions { title: "Choose your picture folder".into(), ..Default::default() };
                    tx.open_folder(options, |s: &mut App, result, _| match result {
                        Ok(Some(dir)) => s.set_gallery_dir(dir),
                        Ok(None) => {}
                        Err(e) => {
                            let why = e.to_string();
                            if !is_busy_dialog(&why) {
                                s.error = Some(why);
                            }
                        }
                    });
                })
                .build(kit()),
        );
    let mut body = col().w_full().gap(ROW_GAP).child(head);
    if g.dir.is_none() {
        body = body.child(
            col().w_full().h(84.0).center().radius(12.0).border_dash(6.0, 5.0).border(1.0, Color::WHITE.alpha(0.16)).gap(2.0)
                .child(text("Point me at your meme folder".to_string()).font(type_::BODY).color(ink()))
                .child(text("or drop a picture on the window to preview it".to_string()).font(type_::LABEL).color(dim())),
        );
    } else if g.entries.is_empty() {
        body = body.child(text("No pictures in this folder yet.".to_string()).font(type_::LABEL).color(dim()));
    } else {
        // The same tiles as the theme picker: picture, star, name. The groups come from the
        // gallery: Favourites first, then the newest days (or one "Newest" list when date
        // grouping is switched off in App settings).
        let tile = |e: &crate::gallery::Entry, scope: &str| {
            let picked = g.selected.as_ref() == Some(&e.path);
            let path = e.path.clone();
            let key = format!("{scope}thumb-{}", e.name);
            let picture = el()
                .key(key.clone())
                .role("button")
                .label(e.name.clone())
                .focusable(true)
                .size(PIC_W, PIC_H)
                .radius(10.0)
                .fill(Color::BLACK.alpha(0.35))
                .border(if picked { 2.0 } else { 1.0 }, if picked { coral() } else { Color::WHITE.alpha(0.08) })
                .opacity(if s.drag.as_ref().is_some_and(|d| d.path == e.path && d.travel >= crate::app::DRAG_MIN) { 0.35 } else { 1.0 })
                // A short press picks the picture; pulling it toward the printer prints it.
                .on_drag(move |s: &mut App, d: &mut Drag, _: &mut Tx| match d.phase {
                    Phase::Down => s.drag_start(path.clone()),
                    Phase::Move => s.drag_move(d.dx, d.dy),
                    Phase::Up => s.drag_end(d.cancelled()),
                });
            let picture = match g.thumbs.get(&e.path) {
                Some(image) => picture.pixels_fit(image.pixels(), SurfaceFit::Fit),
                None => picture,
            };
            let path = e.path.clone();
            pick_tile(PIC_W, PIC_H, &key, &e.name, picked, g.is_favorite(&e.path), picture, move |s: &mut App| s.toggle_fav_picture(path.clone()))
        };
        let groups = g.groups();
        let mut grid = col().w_full().gap(14.0);
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                grid = grid.child(el().key(format!("gallery-sep-{i}")).w_full().h(1.0).fill(Color::WHITE.alpha(0.08)));
            }
            let favourites = group.label == "Favourites";
            grid = grid.child(
                text(group.label.clone())
                    .key(format!("gallery-group-{i}"))
                    .font(type_::LABEL)
                    .color(if favourites { amber() } else { dim() }),
            );
            let mut tiles = row().w_full().flex_wrap().gap(12.0);
            for e in &group.entries {
                tiles = tiles.child(tile(e, if favourites { "fav-" } else { "" }));
            }
            grid = grid.child(tiles);
        }
        // Plain content, no window of its own: the drawer scrolls the gallery with the settings.
        body = body.child(grid);
        let more = g.entries.len().saturating_sub(g.shown().count());
        if more > 0 {
            body = body.child(text(format!("+ {more} older pictures in the folder, newest shown first")).font(type_::LABEL).color(dim()));
        }
    }
    if g.dir.is_some() {
        let waiting = g.queue.len();
        let note = match (g.auto, waiting, g.auto_printed) {
            (false, _, _) => "Pictures you add to the folder are left alone.".to_string(),
            (true, 0, 0) => "Watching. Drop a picture in the folder and it prints.".to_string(),
            (true, 0, n) => format!("Watching. {n} printed so far."),
            (true, w, _) => format!("{w} waiting for the printer…"),
        };
        body = body
            .child(switch_row("Print new pictures automatically", g.auto, |s: &mut App| s.set_auto_print(!s.gallery.auto)))
            .child(text(note).font(type_::LABEL).color(if g.auto { coral() } else { dim() }).truncate());
    }
    col().w_full().gap(8.0).child(caption("Gallery")).child(body)
}

/// A horizontal slider from -1 to +1, shown as a percentage. Drag it, click on the track, or use
/// the arrow keys when it has focus. `w` is the whole track, knob included.
fn slider_track(key: &'static str, title: &str, value: f32, set: fn(&mut App, f32), w: f32) -> El {
    const H: f32 = 22.0;
    const KNOB: f32 = 16.0;
    const BAR: f32 = 4.0;
    let travel = w - KNOB;
    let u = ((value + 1.0) / 2.0).clamp(0.0, 1.0);
    let at = move |x: f32| (((x - KNOB / 2.0) / travel).clamp(0.0, 1.0) * 2.0 - 1.0).clamp(-1.0, 1.0);
    let snap = |v: f32| (v * 100.0).round() / 100.0;
    el()
        .key(key)
        .role("slider")
        .label(title.to_string())
        .focusable(true)
        .size(w, H)
        .motion(motion::SNAPPY)
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
            match d.phase {
                Phase::Down | Phase::Move => {
                    set(s, snap(at(d.x)));
                    tx.instant();
                }
                Phase::Up => {}
            }
        })
        .on_step(move |s: &mut App, dir: i32, _: &mut Tx| set(s, snap((value + dir as f32 * 0.05).clamp(-1.0, 1.0))))
        .child(el().key("track").size(w, BAR).absolute(0.0, (H - BAR) / 2.0).radius(BAR / 2.0).fill(Color::WHITE.alpha(0.12)))
        .child(el().key("fill").size(KNOB / 2.0 + u * travel, BAR).absolute(0.0, (H - BAR) / 2.0).radius(BAR / 2.0).gradient(coral(), pink()))
        .child(el().key("knob").size(KNOB, KNOB).absolute(u * travel, (H - KNOB) / 2.0).radius(KNOB / 2.0).fill(Color::WHITE).shadow(1.0, 4.0, Color::BLACK.alpha(0.5)))
}

/// A slider on one line of the strip: its name, the track, and the value it holds.
fn slider_inline(key: &'static str, title: &str, value: f32, set: fn(&mut App, f32)) -> El {
    const W: f32 = 80.0;
    strip_item(
        title,
        row()
            .gap(8.0)
            .center_y()
            .child(slider_track(key, title, value, set, W))
            .child(text(format!("{:+.0}%", value * 100.0)).font(type_::LABEL).color(dim()).w(32.0).truncate()),
        true,
    )
}

/// The three looks most pictures want, so the dithering names stay out of the way.
const LOOKS: [(&str, Dither); 4] = [("Photo", Dither::FloydSteinberg), ("Meme", Dither::Atkinson), ("Line art", Dither::Threshold), ("Soft", Dither::Ordered)];

/// The Image settings, on the strip under the paper. The look, the two tones sliders, the white
/// space before the picture, and the four ways to turn it.
///
/// A label printer has no paper to space before the picture, and its 14:30 window is always
/// applied by the render: those two controls would only lie there, so they stay off its strip.
fn image_settings(s: &App) -> El {
    let o = s.pic_opts;
    let on_label = s.on_a_label_printer();
    let look_ix = LOOKS.iter().position(|(_, d)| *d == o.dither).unwrap_or(0);
    let crop_on = o.crop.is_some();
    let (cx, cy) = o.crop.map(|c| (c.x, c.y)).unwrap_or((0.5, 0.5));
    // Three visible decisions, always in sight.
    let mut out = row()
        .w_full()
        .gap(STRIP_GAP)
        .center_y()
        .flex_wrap()
        .child(strip_item(
            "Look",
            choice_fit(&LOOKS.map(|(n, _)| n), Some(look_ix), |s, i| {
                s.pic_opts.dither = LOOKS[i].1;
                s.touch();
            }),
            true,
        ))
        .child(slider_inline("brightness", "Brightness", o.brightness, |s, v| {
            s.pic_opts.brightness = v;
            s.touch();
        }))
        .child(slider_inline("contrast", "Contrast", o.contrast, |s, v| {
            s.pic_opts.contrast = v;
            s.touch();
        }))
        .child(ink_control(s, o.invert, |s: &mut App, white_on_black| {
            s.pic_opts.invert = white_on_black;
            s.touch();
        }));
    // Everything else goes behind a single "More" fold row.
    let mut fold_body = col().w_full().gap(ROW_GAP);
    if !on_label {
        fold_body = fold_body.child(strip_item(
            "Space",
            row()
                .gap(8.0)
                .center_y()
                .child(Button::new("−").on_press(|s: &mut App| {
                    s.pic_opts.space_before = s.pic_opts.space_before.saturating_sub(1);
                    s.touch();
                }).build(kit()))
                .child(text(format!("{} mm", o.space_before)).font(type_::LABEL).color(ink()).w(50.0).truncate())
                .child(Button::new("+").on_press(|s: &mut App| {
                    s.pic_opts.space_before = (s.pic_opts.space_before + 1).min(render::MAX_SPACE_MM);
                    s.touch();
                }).build(kit()))
                .child(choice_fit(&["0", "5", "10", "20"], [0u8, 5, 10, 20].iter().position(|v| *v == o.space_before), |s, i| {
                    s.pic_opts.space_before = [0u8, 5, 10, 20][i];
                    s.touch();
                })),
            true,
        ));
    }
    fold_body = fold_body.child(row()
        .w_full()
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .child(Button::new("Rotate").on_press(|s: &mut App| {
            s.pic_opts.rotate = (s.pic_opts.rotate + 1) % 4;
            s.touch();
        }).build(kit()))
        .child(Button::new("Flip").on_press(|s: &mut App| {
            s.pic_opts.flip_h = !s.pic_opts.flip_h;
            s.touch();
        }).build(kit()))
        .child(Button::new("Reset").variant(ButtonVariant::Ghost).on_press(|s: &mut App| {
            s.pic_opts = Default::default();
            s.touch();
        }).build(kit())),
    );
    if !on_label {
        fold_body = fold_body.child(strip_switch("Label 30×14", crop_on, |s: &mut App| {
            if s.pic_opts.crop.is_some() {
                s.pic_opts.crop = None;
            } else {
                s.pic_opts.crop = Some(render::Crop::centered(30.0 / 14.0));
            }
            s.touch();
        }));
    }
    if crop_on {
        fold_body = fold_body.child(slider_inline("crop_x", "Crop X", cx * 2.0 - 1.0, |s, v| {
            let prev = s.pic_opts.crop.unwrap_or_else(|| render::Crop::centered(30.0 / 14.0));
            s.pic_opts.crop = Some(render::Crop {
                aspect: prev.aspect,
                x: ((v + 1.0) / 2.0).clamp(0.0, 1.0),
                y: prev.y,
            });
            s.touch();
        }));
        fold_body = fold_body.child(slider_inline("crop_y", "Crop Y", cy * 2.0 - 1.0, |s, v| {
            let prev = s.pic_opts.crop.unwrap_or_else(|| render::Crop::centered(30.0 / 14.0));
            s.pic_opts.crop = Some(render::Crop {
                aspect: prev.aspect,
                x: prev.x,
                y: ((v + 1.0) / 2.0).clamp(0.0, 1.0),
            });
            s.touch();
        }));
    }
    if s.on_a_label_printer() && s.mode == Mode::Image {
        fold_body = fold_body.child(strip_item(
            "Place",
            text("Drag the picture on the paper to place it").font(type_::LABEL).color(dim()).wrap(),
            false,
        ));
    }
    out = out.child(fold_panel("More", s.image_more_open, "image-more", App::toggle_image_more, fold_body));
    out
}

/// The Codes settings, on the strip under the paper. The code itself is typed on its sheet.
fn code_settings(s: &App) -> El {
    let o = s.code_opts;
    let kind_ix = CodeKind::ALL.iter().position(|k| *k == o.kind).unwrap_or(0);
    let ec_ix = EcLevel::ALL.iter().position(|e| *e == o.ec).unwrap_or(1);
    let mut out = row()
        .w_full()
        .gap(STRIP_GAP)
        .center_y()
        .flex_wrap()
        .child(strip_item(
            "Type",
            choice_fit(&CodeKind::ALL.map(CodeKind::label), Some(kind_ix), |s, i| {
                s.code_opts.kind = CodeKind::ALL[i];
                s.touch();
            }),
            true,
        ));
    if o.kind == CodeKind::Qr {
        out = out.child(strip_item(
            "Correction",
            choice_fit(&EcLevel::ALL.map(EcLevel::label), Some(ec_ix), |s, i| {
                s.code_opts.ec = EcLevel::ALL[i];
                s.touch();
            }),
            true,
        ));
    }
    out.child(strip_switch("Text underneath", o.caption, |s: &mut App| {
        s.code_opts.caption = !s.code_opts.caption;
        s.touch();
    }))
}

/// The Terminal settings, on the strip under the paper: how big its lines print, and whether a
/// live command prints as it runs.
fn terminal_settings(s: &App) -> El {
    row()
        .w_full()
        .gap(STRIP_GAP)
        .center_y()
        .flex_wrap()
        .child(strip_item(
            "Text size",
            choice_fit(&["Small", "Medium", "Large"], Some(s.term.size), |s, i| {
                s.term.size = i;
                s.touch();
            }),
            true,
        ))
        .child(strip_switch("Print live output", s.term.auto, |s: &mut App| {
            s.term.auto = !s.term.auto;
            s.touch();
        }))
}

/// The frame picker, a row of five pills under the text strip. The frame is applied after the
/// theme, so it is a property of the ticket rather than of Plain's font settings; Plain itself
/// keeps its whole sheet writable, which leaves a frame nothing to draw on, so the picker is not
/// shown there. Pressing the chosen pill again clears it — no sixth "none" pill to fit in.
fn frame_picker(s: &App) -> Option<El> {
    if s.theme == Theme::Plain {
        return None;
    }
    let labels = FrameId::ALL.map(FrameId::label);
    let picked = s.frame.and_then(|id| FrameId::ALL.iter().position(|f| *f == id));
    Some(field(
        "Frame",
        choice_fit(&labels, picked, |s: &mut App, i| s.set_frame(FrameId::ALL[i])),
    ))
}

/// The settings of the mode, on one line under the paper (two when the window is narrow): they
/// belong to the page, not to the drawer of galleries. Built in the same widgets and handlers the
/// drawer used, only laid out beside their names instead of in a card.
fn settings_strip(s: &App) -> El {
    match s.mode {
        // The strip stays exactly where it was; the frame and pictogram chips sit under it in the
        // same card. The other tabs keep the card they have today.
        Mode::Text => {
            let mut out = col().w_full().gap(ROW_GAP).child(text_settings(s));
            if let Some(pick) = frame_picker(s) {
                out = out.child(pick);
            }
            out.child(pictogram_section(s)).child(preset_section(s))
        },
        Mode::Image => image_settings(s),
        Mode::Codes => code_settings(s),
        Mode::Terminal => terminal_settings(s),
    }
}

/// How to let an AI assistant print: copy the command for Claude Code, or the JSON for Claude
/// Desktop, Cursor and the others. The paths are those of the program that is running.
fn mcp_section(s: &App) -> El {
    let listening = crate::mcp_http::LISTENING.load(std::sync::atomic::Ordering::Relaxed);
    let (state, state_color) = if listening { ("Listening", dim()) } else { ("Port busy: pick another", coral()) };
    let exe = crate::mcp_setup::mcp_exe();
    let (code_cmd, json) = (crate::mcp_setup::claude_code_command(&exe), crate::mcp_setup::json_config(&exe));
    let (http_url, http_cmd, http_json) = (crate::mcp_setup::http_url(), crate::mcp_setup::claude_code_http_command(), crate::mcp_setup::json_http_config());
    let copy = |label: &'static str, what: String, note: &'static str| {
        Button::new(label)
            .on_press_tx(move |s: &mut App, tx: &mut Tx| {
                tx.copy(what.clone());
                s.status = note.into();
                s.touch();
            })
            .build(kit())
    };
    field(
        "From an AI assistant (MCP)",
        col()
            .gap(8.0)
            .child(text("Let Claude or another assistant print: tools to print text, QR codes, pictures and check the printer.".to_string()).font(type_::LABEL).color(dim()).wrap())
            .child(text(format!("While the app is open it is an MCP server at {http_url} (this computer only).")).font(type_::LABEL).color(dim()).wrap())
            .child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(text("Port".to_string()).font(type_::LABEL).color(dim()))
                    .child(
                        TextInput::new(&s.mcp_port)
                            .placeholder("7391")
                            .width(None)
                            .on_key(print_key)
                            .on_edit(|s: &mut App| &mut s.mcp_port)
                            .build(kit())
                            .w(110.0),
                    )
                    .child(Button::new("Apply").on_press(|s: &mut App| s.apply_mcp_port()).build(kit())),
            )
            // The state line used to end the row above and run past the card: it gets a line of
            // its own, whole ("Port busy: pick another" was cut to "pick a").
            .child(text(state.to_string()).font(type_::LABEL).color(state_color).wrap())
            .child(
                row()
                    .gap(8.0)
                    .child(copy("Copy URL", http_url, "MCP URL copied: paste it in any app that takes an MCP server URL"))
                    .child(copy("Copy command", http_cmd, "Claude Code command copied: paste it in a terminal"))
                    .child(copy("Copy JSON", http_json, "JSON config copied: paste it in your assistant's MCP settings")),
            )
            .child(text("Or run it through the helper program (stdio):".to_string()).font(type_::LABEL).color(dim()))
            .child(
                row()
                    .gap(8.0)
                    .child(copy("Copy stdio command", code_cmd, "Claude Code command copied: paste it in a terminal"))
                    .child(copy("Copy stdio JSON", json, "JSON config copied: paste it in your assistant's MCP settings")),
            )
            .child(text("Claude Desktop, Cursor and others take the JSON. Run tronic-mcp --config for the full steps.".to_string()).font(type_::LABEL).color(dim()).wrap()),
    )
}

/// What the Terminal drawer still holds: how to feed it from a command line and from an assistant,
/// and what the live session is doing. The size and the live switch moved to the strip.
fn terminal_info(s: &App) -> El {
    let usage = |line: &str| {
        row().px(10.0).h(30.0).center_y().radius(8.0).fill(Color::BLACK.alpha(0.35)).child(text(line.to_string()).font(type_::BODY).color(coral()))
    };
    let state = if s.term.live { "Live session connected" } else { "No live session" };
    col()
        .gap(SECTION_GAP)
        .child(field(
            "From a terminal",
            col()
                .gap(4.0)
                .child(usage("dir | tronic-print"))
                .child(usage("tronic-print -- git log --oneline -5"))
                .child(usage("tronic-print --live -- cargo build"))
                .child(text("Keep the app open and connected.".to_string()).font(type_::LABEL).color(dim())),
        ))
        .child(mcp_section(s))
        .child(row_label(
            &format!("{state}  ·  {} lines, {} not printed", s.term.total(), s.term.unprinted()),
            dim(),
            Button::new("Clear").variant(ButtonVariant::Ghost).on_press(|s: &mut App| {
                s.term.clear();
                s.touch();
            }).build(kit()),
            false,
        ))
}

/// The big glowing button. Disabled, it fades into the panel; ready, it crackles with plasma, and
/// pressing it sends a shockwave through the button. The ticket's family picks the colour of the
/// halo and the lightning.
/// How far the Print button's glow reaches past its edge, in points. Small on purpose: on the case
/// it may not spill onto the ticket above, and beside the case it may not reach the settings strip.
const HALO: f32 = 4.0;

/// The family of the ticket on the paper, when a ticket is what is being printed. The other tabs
/// keep the palette's weather: their theme is not on screen.
fn ticket_family(s: &App) -> Option<Family> {
    if s.mode == Mode::Text { s.theme.family() } else { None }
}

/// The connection pill: the battery gauge, its percentage and the four signal bars.
const PILL_W: f32 = 158.0;
const PILL_H: f32 = 28.0;

/// The gap between the pill and the key inside that row.
const CONTROLS_GAP: f32 = 10.0;

/// The Print key. On the case its disabled face is a light grey with dark lettering (the palette's
/// dim is made for dark panels and vanishes on the white shell); beside the case, on the stage's
/// dark floor, it keeps the faint light face.
fn hero_button(s: &App, label: String, on_case: bool) -> El {
    // A label printer takes a picture, and one of its own label themes typed on the Text tab:
    // the key stays dark for the pocket themes and for the other tabs.
    let label_blocked = label_online(s)
        && !((s.mode == Mode::Image && s.source.is_some()) || (s.mode == Mode::Text && s.theme.target() == render::Target::Label));
    let enabled = s.can_print() && !label_blocked;
    // The tooltip explains the greyed key: offline it names the reason (the fix lives at the top
    // right), otherwise it is the key's own name.
    let help = if !matches!(s.link, Link::Online(_)) {
        voice::no_printer().to_string()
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
    let b = row()
        .key("print")
        .role("button")
        .label(label.clone())
        .focusable(true)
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
fn print_glyph(color: Color) -> El {
    el().size(16.0, 15.0)
        .child(el().absolute(4.0, 0.0).size(8.0, 5.0).radius(1.0).fill(color))
        .child(el().absolute(0.0, 4.0).size(16.0, 8.0).radius(2.0).fill(color))
        .child(el().absolute(3.0, 11.0).size(10.0, 4.0).radius(1.0).fill(color.alpha(0.75)))
}

/// Ctrl+P / Cmd+P prints, also while a text box has the focus and would otherwise keep the key.
fn print_key(s: &mut App, e: &rune::KeyEvent, _: &mut Tx) -> bool {
    // Escape leaves the box you are writing on: stop editing and show the ticket's ink again.
    if matches!(e.key, rune::Key::Escape) && s.editing.is_some() {
        s.stop_editing();
        return true;
    }
    s.key_shortcut(e)
}

/// True when the Print space offers a copies count. One print is one label, so the count would
/// only lie on a label printer; the pocket printer still prints a series.
fn print_space_shows_copies(label: bool) -> bool {
    !label
}

/// Darkness, the number of copies and the blank paper below the ticket: the whole Print space of
/// the drawer. The density fits its three words whole instead of a fixed share of the drawer that
/// cut "Medium" to "Medi…".
///
/// The density and the copies share a line only while they fit in the card: together they ask for
/// more than a card gives, so the row wraps rather than pushing the "+" out of the panel. On a
/// label printer there are no copies to count, and the line holds the density alone.
fn print_options(s: &App) -> El {
    let k = kit();
    let density = SegmentedControl::new(&["Light", "Medium", "Dark"], Some(s.density)).fit().on_pick(|s: &mut App, i, _| {
        s.density = i;
        s.touch();
    }).build(k);
    let copies = row()
        .gap(6.0)
        .center_y()
        .child(Button::new("−").on_press(|s: &mut App| {
            s.copies = clamp_copies(s.copies.saturating_sub(1));
            s.touch();
        }).build(k))
        .child(text(format!("×{}", s.copies)).font(type_::BODY).color(ink()).w(26.0))
        .child(Button::new("+").on_press(|s: &mut App| {
            s.copies = clamp_copies(s.copies + 1);
            s.touch();
        }).build(k));
    let mut line = row().w_full().gap(ROW_GAP).center_y().flex_wrap().child(density);
    if print_space_shows_copies(s.on_a_label_printer()) {
        line = line.child(copies);
    }
    let mut body = col().w_full().gap(ROW_GAP).child(caption("Print")).child(line);
    // A label is cut at its edge, so there is no paper to leave below it: the row is the pocket
    // printer's alone.
    if !s.on_a_label_printer() {
        body = body.child(row_label("Space after", dim(), space_after_control(s), false));
    }
body
}

/// Blank paper below the pocket ticket, 0 to [`render::MAX_SPACE_MM`], in 5 mm steps: enough to
/// tear the sheet off without cutting into the next one.
fn space_after_control(s: &App) -> El {
    let k = kit();
    row()
        .gap(6.0)
        .center_y()
        .child(Button::new("−").on_press(|s: &mut App| {
            s.set_space_after(s.space_after.saturating_sub(5));
        }).build(k))
        .child(text(format!("{} mm", s.space_after)).font(type_::LABEL).color(ink()).w(50.0).truncate())
        .child(Button::new("+").on_press(|s: &mut App| {
            s.set_space_after(s.space_after.saturating_add(5));
        }).build(k))
}

/// A joke headline when we have one, the real reason always underneath. A fresh error shakes and
/// throws a red zap.
fn error_banner(s: &App, reason: String) -> El {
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

/// The battery as a gauge: a rounded body with a cap on its right, filled from the left by the
/// charge — mint above 30 %, amber down to 15 %, red below. Only the outline when the printer has
/// not said.
fn battery_gauge(battery: Option<u8>) -> El {
    const W: f32 = 22.0;
    const H: f32 = 11.0;
    let color = match battery {
        Some(b) if b > 30 => mint(),
        Some(b) if b >= 15 => amber(),
        Some(_) => red(),
        None => dim(),
    };
    let mut body = el().size(W, H).radius(3.0).border(1.0, color.alpha(if battery.is_some() { 0.9 } else { 0.45 }));
    if let Some(b) = battery {
        // Inside the 1 pt border: 18 pt of room for the charge to fill.
        let fill = (18.0 * b.min(100) as f32 / 100.0).max(1.0);
        body = body.child(el().absolute(2.0, 2.0).size(fill, H - 4.0).radius(1.5).fill(color));
    }
    row()
        .gap(1.5)
        .center_y()
        .child(body)
        .child(el().size(2.0, 4.5).radius(1.0).fill(color.alpha(if battery.is_some() { 0.8 } else { 0.3 })))
}

/// How many bars of signal `rssi` is worth, out of four: good from −55 dBm, fair from −70, weak
/// from −82, one bar below that, none when the printer has not said.
fn signal_bars(rssi: Option<i16>) -> u8 {
    match rssi {
        None => 0,
        Some(r) if r >= -55 => 4,
        Some(r) if r >= -70 => 3,
        Some(r) if r >= -82 => 2,
        Some(_) => 1,
    }
}

/// Four bars of reception, growing to the right; the one not earned stay drawn, dimmed, so the
/// gauge always has its scale. The dBm itself stays in the pill's tooltip.
fn signal(rssi: Option<i16>) -> El {
    let lit = signal_bars(rssi);
    let hue = match lit {
        4 | 3 => mint(),
        2 => amber(),
        1 => red(),
        _ => dim(),
    };
    let mut r = row().gap(1.5).center_y().h(12.0);
    for i in 0..4u8 {
        let h = 4.0 + 2.4 * i as f32;
        r = r.child(el().size(2.5, h).radius(1.0).fill(if i < lit { hue } else { Color::WHITE.alpha(0.18) }));
    }
    r
}

/// True when the connected device is the label printer: the app can see it and talk to it, but
/// pocket tickets cannot be printed on it. One source of truth: the same check the print path
/// uses (`on_a_label_printer`), plus the link being actually up.
fn label_online(s: &App) -> bool {
    matches!(s.link, Link::Online(_)) && s.on_a_label_printer()
}

/// The connection pill: the battery gauge, its percentage and the signal's bars, or the link's
/// state when there is nothing to show yet. Pressing it looks for the printer, or lets it go. The
/// tooltip keeps what the bar's chip used to say: model, firmware and signal.
fn status_pill(s: &App, bare: bool) -> El {
    let label = match &s.link {
        Link::Offline => "Offline".to_string(),
        Link::Connecting => "Connecting…".to_string(),
        // The label printer's battery is never read: a dash would read like a dead machine.
        Link::Online(_) if label_online(s) => "label".to_string(),
        Link::Online(_) => match s.battery {
            Some(b) => format!("{b}%"),
            None => "—".to_string(),
        },
    };
    let help = match &s.link {
        Link::Offline => "Press to look for the printer".to_string(),
        Link::Connecting => "Looking for the printer".to_string(),
        // A label printer shows its device line too, so the user keeps the model, firmware and
        // signal even though this app cannot print on it.
        Link::Online(_) if label_online(s) => match device_line(s) {
            Some(line) => format!("{line}\n{}", voice::label_unprintable()),
            None => voice::label_unprintable().to_string(),
        },
        Link::Online(_) => device_line(s).unwrap_or_else(|| "Press to disconnect".into()),
    };
    row()
        .key("status-pill")
        .role("button")
        .label(format!("Printer: {label}"))
        .focusable(true)
        .w(PILL_W)
        .h(PILL_H)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(PILL_H / 2.0)
        .fill(if bare { Color::TRANSPARENT } else { Color::BLACK.alpha(0.55) })
        .border(if bare { 0.0 } else { 1.0 }, Color::WHITE.alpha(if bare { 0.0 } else { 0.2 }))
        .child(battery_gauge(if matches!(s.link, Link::Online(_)) { s.battery } else { None }))
        .child(text(label).font(type_::LABEL).color(ink()).truncate().grow(1.0).min_w(0.0))
        .child(signal(s.rssi))
        .on_press(|s: &mut App| {
            match s.link.clone() {
                // Offline, the pill is the shortcut to the fix: open the printers panel and look
                // for printers, like the Scan key — not a blind connect that stops at "Choose a
                // printer" when none is picked yet.
                Link::Offline => {
                    s.printers_open = true;
                    s.scan_printers();
                }
                Link::Online(_) if !s.printing.is_busy() => s.disconnect(),
                _ => {}
            }
            s.touch();
        })
        .help(help)
}


/// The connection pill and the Print key as a plain footer row under the stage: pill on the left,
/// key on the right. No absolute placement, no scaling with the case.
fn print_footer(s: &App) -> El {
    let label = if s.printing.is_busy() { "Printing." } else { "Print" };
    let caret_label = if s.printers_open { "Close the printers" } else { "Open the printers" };
    let mut out = col().w_full().gap(8.0);
    // Nothing to print with: say why the key is greyed out, and where the fix lives, on one dim
    // line above the row — the picker sits far away at the top right.
    if matches!(s.link, Link::Offline) {
        out = out.child(text(voice::no_printer().to_string()).font(type_::LABEL).color(dim()).wrap());
    }
    out = out.child(
        row()
            .key("stage-footer")
            .w_full()
            .gap(CONTROLS_GAP)
            .center_y()
            .child(
                row()
                    .gap(0.0)
                    .radius(999.0)
                    .fill(panel())
                    .border(1.0, Color::WHITE.alpha(0.08))
                    .child(status_pill(s, true))
                    .child(
                        row()
                            .size(FOLD_W, FOLD_H)
                            .center()
                            .child(icon(&glyphs::CHEVRON_DOWN, 16.0).color(dim()).rotate(if s.printers_open { std::f32::consts::PI } else { 0.0 }).a11y_hidden())
                            .child(hit_area(
                                if s.printers_open { "printer-fold-shut".to_string() } else { "printer-fold-open".to_string() },
                                caret_label.to_string(), Some(caret_label.to_string()),
                                FOLD_W, FOLD_H, (HIT, HIT),
                                |s: &mut App| s.toggle_printers(),
                            )),
                    ),
            )
            .child(row().grow(1.0))
            .child(hero_button(s, label.to_string(), false)),
    );
    if s.printers_open {
        out = out.child(printers_panel(s));
    }
    out
}

/// The machine's controls on a label stage: the connection pill and then the Print key, upright
/// and in the flow under the turned case, where nothing turns them.
fn label_controls(s: &App) -> El {
    let label = if s.printing.is_busy() { "Printing…" } else { "Print" };
    row()
        .key("stage-controls")
        .h(PRINT_H)
        .gap(CONTROLS_GAP)
        .center_y()
        .child(status_pill(s, false))
        .child(hero_button(s, label.to_string(), false))
}

/// "Version 0.2.0 is out": open the release page to get the installer, or dismiss.
fn update_banner(update: &Update) -> El {
    let url = update.url.clone();
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .padding(10.0)
        .radius(12.0)
        .fill(mint().alpha(0.12))
        .border(1.0, mint().alpha(0.35))
        .child(text(format!("Version {} is available", update.version)).font(type_::LABEL).color(mint()).grow(1.0).min_w(0.0).truncate())
        .child(Button::new("Get it").variant(ButtonVariant::Contrast).on_press(move |_: &mut App| update::open(&url)).build(kit()))
        .child(Button::new("Later").variant(ButtonVariant::Ghost).on_press(|s: &mut App| s.update = None).build(kit()))
}

/// The taglines are capped at 40 characters (`voice`), about 280 pt at LABEL size: the brand keeps
/// that much, plus the mark, so the line under the wordmark is never cut by its neighbours.
const BRAND_MIN: f32 = 300.0;

/// The mark and the wordmark, with what the printer is doing under it.
fn brand(s: &App) -> El {
    let mark = match &s.logo {
        Some(image) => el().key("logo").size(40.0, 40.0).radius(10.0).pixels(image.pixels()),
        None => el().size(40.0, 40.0).radius(10.0).gradient(coral(), pink()),
    }
    // Five taps on the mark: the ghost says boo.
    .on_press(|s: &mut App| s.logo_tap());
    // The wordmark keeps a dry line under it, coming up out of the slot like paper out of the
    // printer every minute. The box under TRONIC keeps the line's full height, so the wordmark
    // never moves; the line inside it grows from the bottom and is clipped, so the letters appear
    // from below. When something is actually happening (connecting, printing, an error, a fresh
    // result), the line says that instead, whole: the quip can wait.
    let fresh_done = s.printing.done_at().is_some_and(|t| s.clock - t < 6.0);
    let busy = s.printing.is_busy() || matches!(s.link, Link::Connecting) || s.error.is_some() || fresh_done;
    let (line, rise) = if busy { (s.status.clone(), 1.0) } else { (s.tagline().to_string(), s.tagline_reveal()) };
    let line_h = type_::LABEL.line_px();
    let slot = col().h(line_h).clip_rounded(0.0).justify_end().child(
        col()
            .h(line_h * rise)
            .clip_rounded(0.0)
            .justify_end()
            .child(text(line).font(type_::LABEL).color(dim()).truncate()),
    );
    row().grow(1.0).min_w(BRAND_MIN).gap(10.0).center_y().child(mark).child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .child(text("TRONIC".to_string()).font(type_::TITLE).color(coral()))
            .child(slot),
    )
}

/// "Mini Pocket Printer_BLE · pocket printer · A2Y · V1.06LY · -51 dBm" once the printer has
/// answered: which device it is first, then what it is, then what it said (the signal arrives
/// with the connection, the model and firmware with their queries).
fn device_line(s: &App) -> Option<String> {
    let mut parts = Vec::new();
    if let Link::Online(name) = &s.link {
        parts.push(name.clone());
        // The kind says what the machine is, so two Tronic devices never look alike.
        if let Some(kind) = protocol::kind_of(name) {
            parts.push(voice::device_kind(kind).to_string());
        }
    }
    if let Some(m) = &s.info.model {
        parts.push(m.clone());
    }
    if let Some(f) = &s.info.firmware {
        parts.push(f.clone());
    }
    if let Some(rssi) = s.rssi {
        parts.push(format!("{rssi} dBm"));
    }
    // The paper query's reply format is undocumented, so the raw hex is not user-facing; show
    // nothing until it can be read as OK/empty.
    if parts.is_empty() { None } else { Some(parts.join(" · ")) }
}



/// Short label for a printer kind, shown under the device name.
fn device_kind_short(kind: protocol::Kind) -> &'static str {
    match kind {
        protocol::Kind::Label => "label",
        protocol::Kind::Pocket => "pocket",
    }
}

/// The small meta line under a discovered printer: kind and signal.
fn printer_meta(kind: protocol::Kind, rssi: Option<i16>) -> String {
    match rssi {
        Some(r) => format!("{} · {r} dBm", device_kind_short(kind)),
        None => device_kind_short(kind).to_string(),
    }
}

/// The list of printers in the drawer's Printer space: scan, then pick a device. There is no
/// "Automatic" row: the app only ever connects to the device named here.
fn printers_panel(s: &App) -> El {
    let scan_label = if s.scanning { "Scanning…" } else { "Scan" };
    let mut scan = Button::new(scan_label).on_press(|s: &mut App| s.scan_printers());
    if s.scanning {
        scan = scan.disabled(true);
    }
    let head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(caption("Printers"))
        .child(row().grow(1.0))
        .child(scan.build(kit()));

    let connected_name = match &s.link {
        Link::Online(name) => Some(name.as_str()),
        _ => None,
    };
    let status = col()
        .w_full()
        .gap(2.0)
        .child(
            text(match connected_name {
                Some(name) => format!("Connected: {name}"),
                None => "No printer connected".to_string(),
            })
            .font(type_::LABEL)
            .color(if connected_name.is_some() { ink() } else { dim() })
            .wrap(),
        )
        .child(
            text(match &s.preferred {
                Some(name) => format!("Choice: {name}"),
                None => "No printer chosen yet".to_string(),
            })
            .font(type_::LABEL)
            .color(dim())
            .wrap(),
        );

    let mut list = col().w_full().gap(ROW_GAP).child(status);

    if s.discovered.is_empty() {
        let note = if s.scanning { "Scanning…" } else { "No printer found yet. Press Scan." };
        list = list.child(text(note.to_string()).font(type_::LABEL).color(dim()).wrap());
    } else {
        for d in &s.discovered {
            let connected = connected_name == Some(d.name.as_str());
            let chosen = s.preferred.as_deref() == Some(&d.name);
            let name = d.name.clone();
            let kind = d.kind;
            let right: El = if connected {
                text("Connected".to_string()).font(type_::LABEL).color(style::linked())
            } else if chosen {
                text("In use".to_string()).font(type_::LABEL).color(ink())
            } else {
                Button::new("Use")
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut App| s.prefer(&name, kind))
                    .build(kit())
            };
            list = list.child(
                row()
                    .w_full()
                    .gap(ROW_GAP)
                    .center_y()
                    .child(
                        col()
                            .gap(2.0)
                            .grow(1.0)
                            .min_w(0.0)
                            .child(text(d.name.clone()).font(type_::BODY).color(if connected || chosen { ink() } else { dim() }).wrap())
                            .child(text(printer_meta(d.kind, d.rssi)).font(type_::LABEL).color(dim())),
                    )
                    .child(right),
            );
        }
    }

    card(col().w_full().gap(ROW_GAP).child(head).child(list))
}

/// One tab. The lit pill is drawn separately and slides between tabs, so this only colours text.
fn tab(label: &'static str, selected: bool, mode: Mode) -> El {
    row()
        .key(format!("tab-{label}"))
        .role("tab")
        .label(label)
        .focusable(true)
        .grow(1.0)
        .h(32.0)
        .center()
        .radius(16.0)
        .border(if selected { 2.0 } else { 0.0 }, coral())
        .on_press(move |s: &mut App| s.switch_mode(mode))
        .child(text(label.to_string()).font(if selected { rune::TextStyle::new(12.0, 600.0) } else { type_::LABEL }).color(if selected { style::on_accent() } else { dim() }))
}

fn tabs(s: &App) -> El {
    const GAP: f32 = 4.0;
    let each = (TABS_W - 2.0 * GAP - (Mode::ALL.len() as f32 - 1.0) * GAP) / Mode::ALL.len() as f32;
    let at = Mode::ALL.iter().position(|m| *m == s.mode).unwrap_or(0) as f32;
    // The lit pill springs from tab to tab.
    let pill = el()
        .key("tab-pill")
        .absolute(GAP + at * (each + GAP), GAP)
        .size(each, 32.0)
        .radius(16.0)
        .gradient(style::grad_a(), style::grad_b())
        .shadow(4.0, 16.0, pink().alpha(if style::pal().glow { 0.35 } else { 0.0 }))
        .motion(motion::SNAPPY);
    let mut r = row().w(TABS_W).gap(GAP).padding(GAP).radius(20.0).fill(panel()).border(1.0, Color::WHITE.alpha(0.06)).child(pill);
    for m in Mode::ALL {
        r = r.child(tab(m.label(), m == s.mode, m));
    }
    r
}

/// The one row above the stage: the brand alone. The printer is chosen in the printer panel
/// under the scene — the Offline pill opens it and scans. The four modes live in the gallery's
/// head now; the connection pill and Print live on the case, and the palettes in the drawer,
/// so the bar stays a bar.
fn top_bar(s: &App, _drop_h: Option<f32>, _stage_w: Option<f32>) -> El {
    row()
        .key("top-bar")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(brand(s))
}

/// The caret that opens or closes the gallery: a rotated chevron in a small box. Closing turns it
/// towards the edge it folds to (`rotate` reads a positive angle as clockwise).
fn fold_button(closing: bool, w: f32) -> El {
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

fn caret(open: bool, key: &'static str, toggle: impl Fn(&mut App) + 'static) -> El {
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

fn fold_panel(title: &str, open: bool, key: &'static str, toggle: fn(&mut App), body: El) -> El {
    let mut panel = col().w_full().gap(ROW_GAP).child(row().w_full().center_y().gap(8.0)
        .child(caption(title).grow(1.0).min_w(0.0))
        .child(caret(open, key, toggle)));
    if open { panel = panel.child(body); }
    panel
}
/// One mode of the shut gallery's rail: the mode's own word in a square tile, coral when it is the
/// one on screen. Pressing it opens the gallery on that mode.
// TP-84: selection gets a heavier face + accent border, never colour-only.
fn mode_tile(mode: Mode, selected: bool) -> El {
    col()
        .key(format!("rail-mode-{}", mode.label()))
        .role("tab")
        .label(mode.label())
        .focusable(true)
        .w_full()
        .h(rail_tile_side())
        .center()
        .radius(12.0)
        .fill(if selected { coral() } else { panel() })
        .border(if selected { 2.0 } else { 0.0 }, coral())
        .child(text(mode.label().to_string()).font(if selected { rune::TextStyle::new(12.0, 600.0) } else { type_::LABEL }).color(if selected { Color::BLACK } else { dim() }).wrap_anywhere().w_full().align(rune::Align::Center))
        .on_press(move |s: &mut App| {
            if !s.drawer_open {
                s.toggle_drawer();
            }
            s.switch_mode(mode);
        })
}

/// The gallery, shut: the four modes as tiles down the left edge, and the caret that opens the panel.
fn mode_rail(s: &App) -> El {
    let mut rail = col()
        .key("mode-rail")
        .w(left_column_w(false))
        .h_full()
        .padding(RAIL_PAD)
        .gap(RAIL_PAD)
        .radius(12.0)
        .fill(style::bg_top())
        .border(1.0, Color::WHITE.alpha(0.08));
    for mode in Mode::ALL {
        rail = rail.child(mode_tile(mode, s.mode == mode));
    }
    rail.child(fold_button(false, rail_tile_side()))
}

/// The left zone of the open scene: the mode's galleries, its extras and the colour row. No head
/// and no space selector — the scene now shows its three zones at once.
fn themes_panel(s: &App) -> El {
    let k = kit();
    let body = match s.mode {
        Mode::Text => {
            // The gallery is back in the panel, whole: families, favourites and the folder's own
            // controls live in it. The switches follow, then the settings strip below the ticket.
            let mut body = col().w_full().gap(SECTION_GAP).child(theme_gallery(s));
            body = body.child(row_label(
                "Out of ideas?",
                dim(),
                Button::new("Surprise me").variant(ButtonVariant::Ghost).on_press(|s: &mut App| s.surprise_me()).build(kit()),
                false,
            ));
            if let Some(switches) = form_switches(s) {
                body = body.child(card(switches));
            }
            // The text itself is typed on the paper. The type choices and the rest of the
            // settings live on the strip under the ticket.
            body
        }
        Mode::Image => col().w_full().gap(SECTION_GAP).child(gallery_section(s)),
        Mode::Codes => col().w_full().gap(SECTION_GAP).child(text("The code is typed on its sheet.".to_string()).font(type_::LABEL).color(dim()).wrap()),
        Mode::Terminal => col().w_full().gap(SECTION_GAP).child(terminal_info(s)),
    };
    // The colour row scrolls with the galleries: pinned to the panel's edge it was cut at the
    // bottom, under a long column of thumbnails.
    let content = col()
        .w_full()
        .gap(SECTION_GAP)
        .child(body)
        .pb(SCROLL_FOOT);
    col()
        .key("themes-panel")
        .w(SIDE_PANEL_W)
        .h_full()
        .padding(PAD)
        .radius(12.0)
        .fill(style::bg_top())
        .border(1.0, Color::WHITE.alpha(0.08))
        .child(row().w_full().gap(8.0).center_y().justify_between().child(tabs(s)).child(fold_button(true, FOLD_W)))
        .child(col().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(content).scroll_bar(k))
}

/// The right zone of the scene: the mode's settings, then the printers to choose from, then
/// density, copies and paper, one under the other. Always built — the settings belong to the
/// page, not to the drawer of galleries — so the stage keeps its counterpart on the right
/// whether the drawer is open or not. No scroll: the column is short enough at the smallest
/// window, and a scrolling child of a full-height column settles at its foot instead of its top.
fn section(s: &App, title: &str, which: RightSection, body: El) -> El {
    let open = s.right_open == Some(which);
    let key = match which {
        RightSection::Theme => "right-caret-theme",
        RightSection::Print => "right-caret-print",
        RightSection::App => "right-caret-app",
    };
    card(
        col()
            .w_full()
            .gap(ROW_GAP)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.0)
                    .child(caption(title).grow(1.0).min_w(0.0))
                    .child(caret(open, key, move |s: &mut App| s.toggle_right(which))),
            )
            .child(if open { body } else { col() }),
    )
}

fn right_panels(s: &App) -> El {
    col()
        .key("right-panels")
        .w(SETTINGS_PANEL_W)
        .h_full()
        .padding(PAD)
        .gap(SECTION_GAP)
        .justify_start()
        .child(section(s, "Theme settings", RightSection::Theme, settings_strip(s)).key("settings-card"))
        .child(section(s, "Print settings", RightSection::Print, print_options(s)))
        .child(
            section(s, "App settings", RightSection::App, col().w_full().gap(ROW_GAP)
                .child(field("Colour", palette_chips(s)))
                // The row's left label names the section; the switch keeps "FX" only as its
                // accessible name (hide_label leaves that in place) so it is not written twice.
                .child(row_label("FX", ink(), Switch::new(s.fx_on).label("FX").hide_label().on_toggle(|s: &mut App| s.set_effects(!s.fx_on)).build(kit()), false))
                .child(strip_item(
                    "Gallery pictures",
                    choice_fit(&["48", "96", "240"], [48usize, 96, 240].iter().position(|&n| n == s.gallery.limit), |s, i| {
                        s.set_gallery_limit([48, 96, 240][i]);
                    })
                    .key("gallery-limit"),
                    false,
                ))
                .child(strip_switch("Group by date", s.group_by_date, |s: &mut App| s.set_group_by_date(!s.group_by_date))))
                .key("app-settings-card"),
        )
}

/// Size of the printer picture (`assets/printer.svg`) and where its parts sit in it. The live parts
/// (chrome lip, flames, lamp, lightning) are placed with these numbers, so keep them in step with
/// the picture.
const MACHINE_W: f32 = 600.0;
const MACHINE_H: f32 = 290.0;
/// The smallest the printer is drawn when a long ticket leaves it little room.
const MACHINE_MIN: f32 = 0.5;
/// The stage's padding round the preview (`stage-frame`), which the machine shares with a ghost.
const STAGE_PAD: f32 = 18.0;
/// The room between the stage frame and the footer row. The frame keeps its side and top padding
/// but none at the bottom, so this gap is the whole space between the printer's foot and its pill
/// and key. It stays within `STAGE_PAD`: what the stage has left over belongs above the ticket,
/// where a longer ticket would grow, not between the case and its own controls.
const STAGE_FOOT_GAP: f32 = 10.0;

/// A label printer gets a scene of its own (`label_stage`): the case turned, the tag coming out of
/// its slot. A pocket printer keeps its ticket standing out of the slit above the case, so the two
/// layouts are exclusive.
fn label_stage_is_side_by_side(label: bool) -> bool {
    label
}

/// Whether the label stage builds the machine's controls itself, in the flow under its turned case
/// (`label_controls`). The pair is built exactly once: a label stage draws it in the flow and the
/// footer row (`print_footer`) under the scene is skipped, or the stage is a pocket one and the
/// footer row is the pair. A label printer with no sheet yet is drawn as the pocket layout — no
/// label stage is built at all — so the footer row is then its only pair and must stay.
fn label_stage_draws_controls(label: bool, has_paper: bool) -> bool {
    label_stage_is_side_by_side(label) && has_paper
}

/// Radians the label printer's case is turned, clockwise. Its picture is 600 wide by 290 tall with
/// the slot running along the top (`SLIT_Y`), so a quarter turn stands the case up — visually
/// `LABEL_CASE_W` by `LABEL_CASE_H` — with the slot on its right flank, where the tag comes out.
/// Rune reads a positive angle as clockwise.
fn label_printer_turn() -> f32 {
    std::f32::consts::FRAC_PI_2
}

/// The turned case as it looks on the desk: `MACHINE_H` across and `MACHINE_W` tall.
const LABEL_CASE_W: f32 = MACHINE_H;
const LABEL_CASE_H: f32 = MACHINE_W;

/// Where the case's own 600 x 290 box goes inside the `LABEL_CASE_W` x `LABEL_CASE_H` it looks
/// like: a turn only draws turned (the layout box keeps its size), so the box is pushed out by
/// half the difference to put its middle on the middle of the scene.
fn label_case_origin() -> (f32, f32) {
    ((LABEL_CASE_W - MACHINE_W) / 2.0, (LABEL_CASE_H - MACHINE_H) / 2.0)
}

/// Where the tag's left edge sits from the case's left: the slot's front lip is `SLIT_FRONT` in
/// from the top of the picture, and the turn brings that edge in from the case's right edge by the
/// same amount. The tag starts there and covers the lip's band, so it reads as coming out of the
/// slot — as a pocket ticket covers the band above its slit.
fn label_tag_left() -> f32 {
    LABEL_CASE_W - SLIT_FRONT
}

/// The scene's width: the tag leaves the slot and runs on past the case's right edge.
fn label_pair_w(tag_w: f32) -> f32 {
    label_tag_left() + tag_w
}

/// The gap between the pair and the controls under it, in points.
const LABEL_CONTROLS_GAP: f32 = 12.0;

/// How much the pair is shrunk so that it and the controls under it fit the stage, both ways: the
/// controls' height under the case, and the stage's width, or the tag would run off the right edge
/// on a narrow window. Full size on the 700 pt stage the app's window gives, `MACHINE_MIN` at the
/// smallest, like the pocket case.
fn label_scene_k(drop_h: Option<f32>, stage_w: Option<f32>, pair_w: f32) -> f32 {
    let down = drop_h.map_or(1.0, |h| (h - PRINT_H - LABEL_CONTROLS_GAP - 8.0) / LABEL_CASE_H);
    let across = stage_w.map_or(1.0, |w| (w - 2.0 * STAGE_PAD) / pair_w.max(1.0));
    down.min(across).clamp(MACHINE_MIN, 1.0)
}

/// The paper slit: left edge, width, top, and the front lip where the paper enters.
const SLIT_X: f32 = 64.0;
const SLIT_W: f32 = 472.0;
const SLIT_Y: f32 = 78.0;
const SLIT_FRONT: f32 = 86.0;

/// The label case's slot, in the same 600 x 290 box (`label-printer.svg`): short — one label,
/// centred — where the pocket case's runs nearly the whole top.
const LABEL_SLIT_X: f32 = 220.0;
const LABEL_SLIT_W: f32 = 160.0;

/// Where the paper leaves the case, as left edge and width: the two pictures give their slot
/// different lengths, so the band of paper in it, the bare stub and the chrome have to follow the
/// case that is drawn or they spill past its slot. The lip and the top are shared.
fn slit_x_w(label: bool) -> (f32, f32) {
    if label { (LABEL_SLIT_X, LABEL_SLIT_W) } else { (SLIT_X, SLIT_W) }
}

/// The printer as it looks on the desk: a soft white cube with the paper leaving a slit across its
/// top, one lamp low on the front (blue when connected, amber while working or connecting, red
/// when off) and a USB-C port on the side. Its controls (the connection pill and the Print key)
/// are now a full-width footer row under the scene (`print_footer`), no longer drawn over the
/// stage on this front or beside a shrunk case. The ticket stands above it and runs into the slit.
/// The lamp's colour without a scene: linked and idle is blue, amber while working or
/// connecting, red when off. The view used to choose inline; a pure helper lets the four
/// states be asserted directly (TP-150).
fn lamp_color(link: &Link, busy: bool) -> Color {
    match link {
        Link::Online(_) if busy => amber(),
        Link::Online(_) => style::linked(),
        Link::Connecting => amber(),
        Link::Offline => red(),
    }
}

fn printer_body(s: &App, armed: bool) -> El {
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
    // No controls are built here: the pair now lives in a footer row under the scene (`print_footer`),
    // so a long ticket no longer hands it to the side. Only the lamp stays as the
    // case's live part.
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

/// What happens on top of the printer and the ticket: the chrome lip of the slit, flames and heat
/// haze, lightning. Drawn above the ticket so the flames lick the paper rather than hide behind it.
fn printer_fx(s: &App, _armed: bool) -> El {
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
fn at_machine(inner: El, k: f32) -> El {
    let inner = if k < 0.999 { inner.scale(k).origin(0.5, 1.0) } else { inner };
    col().items_center().pin(Some(0.0), None, Some(0.0), Some(0.0)).child(inner)
}

/// The label printer's stage: the case turned a quarter turn clockwise (`label_printer_turn`) so
/// the slot that runs along the top of its picture faces right, the tag coming out of that slot,
/// and the machine's controls upright under the pair. A turn only draws turned, so the case keeps
/// its 600 x 290 layout box: the pair sets up the `LABEL_CASE_W` x `LABEL_CASE_H` the case looks
/// like and pushes the box out into it (`label_case_origin`).
fn label_stage(s: &App, armed: bool, sheet: El, k: f32, case_visible: bool) -> El {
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
    col()
        .key("stage-group")
        .gap(LABEL_CONTROLS_GAP)
        .items_start()
        .child(pair)
        // Under the case rather than under the pair: the controls belong to the machine.
        .child(col().w(LABEL_CASE_W * k).items_center().child(label_controls(s)))
}

/// A small row of round chips, one for each colour palette (its background with its accent in the
/// middle). The one being worn is outlined; its accent dot is dropped, so the border is its only
/// indicator — the window already wears that palette, and a dot plus a border would be two accents
/// in one control. A press wears a palette at once.
fn palette_chips(s: &App) -> El {
    let mut r = row().gap(6.0).center_y();
    for id in style::PaletteId::ALL {
        let p = id.palette();
        let on = s.palette == id;
        let dot = col()
            .key(format!("palette-dot-{}", id.id()))
            .size(10.0, 10.0)
            .radius(5.0)
            .fill(if on { Color::TRANSPARENT } else { style::rgb(p.accent) });
        let chip = col()
            .size(22.0, 22.0)
            .radius(11.0)
            .center()
            .fill(style::rgb(p.bg_top))
            .border(if on { 2.0 } else { 1.0 }, if on { ink() } else { Color::WHITE.alpha(0.25) })
            .child(dot)
            // 22 pt swatch with a 6 pt gap: a 28 pt hit box meets its neighbour exactly, so the
            // palette row is another honest 28 pt-pitch exception to DESIGN.md's 36 pt rule.
            .child(hit_area(
                format!("palette-{}", id.id()),
                p.name.to_string(), Some(p.name.to_string()),
                22.0, 22.0, (ICON_PITCH, ICON_PITCH),
                move |s: &mut App| s.set_palette(id),
            ));
        r = r.child(chip);
    }
    r
}

/// The width of the preview sheet, in points: the composed bitmap's real width plus its paper
/// margins. A label is a wide landscape sheet (the tag lying down, 30 × 14 mm); a pocket ticket
/// keeps the usual 400 pt.
fn preview_w(s: &App) -> f32 {
    s.composed
        .as_ref()
        .ok()
        .map(|b| render::preview_width(b) as f32)
        .unwrap_or(render::PREVIEW_WIDTH as f32)
}

/// The group's own frame on the stage: the machine and the ticket are each centred in the stage,
/// so the wider of the two sets the box whose side pads have to match. The ticket is never made
/// narrower here — this only names the frame they already occupy.
fn stage_group_w(machine_w: f32, sheet_w: f32) -> f32 {
    machine_w.max(sheet_w)
}

/// Side pads of that frame inside a stage of `stage_w`, measured from the stage frame's outer edge.
/// Both come from one number, so a narrow stage centres the group exactly as a wide one does.
fn stage_pads(stage_w: f32, group_w: f32) -> (f32, f32) {
    let pad = (stage_w - group_w) / 2.0;
    (pad, pad)
}

/// How much the printer gives way: the ticket keeps its own `fit` untouched, the case shrinks to
/// the height it leaves and to the width of the stage (or it would run under the panels with
/// unequal pads). It never grows past full size or sinks below `MACHINE_MIN`.
fn machine_scale(room: f32, shown_ticket_h: f32, stage_w: f32) -> f32 {
    let by_height = ((room - shown_ticket_h) / (MACHINE_H - SLIT_FRONT)).clamp(MACHINE_MIN, 1.0);
    let by_width = ((stage_w - 2.0 * STAGE_PAD) / MACHINE_W).clamp(MACHINE_MIN, 1.0);
    by_height.min(by_width)
}

/// The room between the machine's foot and the footer row. The stage frame ends at the drop zone
/// (no bottom padding) and the column gap is all that is left, so the pair reads as one group.
fn stage_foot_gap() -> f32 {
    STAGE_FOOT_GAP
}

/// How a ticket is scaled to fit the stage whole, and (for a turned ticket) the scale and height of
/// the printer-plus-ticket group. Shared by the stage and by the top bar's `fit NN%`, so the two
/// never disagree.
fn stage_fit(s: &App, drop_h: Option<f32>, stage_w: Option<f32>) -> (f32, f32, f32) {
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
    // The drop zone's own height, not the frame's: the frame also holds the write bar and the gaps
    // under the printer, so taking it would overestimate the room and clip a long ticket. The 8 pt
    // keep its top edge clear of the frame's rounded border.
    let room = drop_h.map(|h| h - 8.0).unwrap_or(f32::MAX);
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
fn rise_height(full: f32, progress: f32) -> f32 {
    (full * progress.clamp(0.02, 1.0)).max(24.0).min(full)
}

/// TK's room in the window, read by `view` from the layouts before the scene is built: the
/// window's own rect, the top bar's bottom edge (his room starts there, so the bar's controls
/// are never his to cover) and the stage's origin (his resting spots are still measured from
/// the stage's top-left, then carried out into the room). `None` until the first frame has
/// been laid out — then the floating ghost simply does not draw yet, as it did not while the
/// stage's own size was still missing.
#[derive(Clone, Copy)]
struct WindowRoom {
    window: (f32, f32, f32, f32),
    top: f32,
    stage_at: (f32, f32),
}

/// The wording a screen reader hears for the favourite star on the stage head.
fn fav_label(fav: bool) -> &'static str {
    if fav { "Remove from favourites" } else { "Add to favourites" }
}

/// The theme's name and its readout, as a card the width of the preview, sitting directly above
/// the ticket inside the stage so it travels with it instead of spanning the whole window.
fn title_card(s: &App, fit: f32) -> El {
    let theme = s.theme;
    let fav = s.is_fav_theme(theme);
    let cm = s.composed.as_ref().map(|b| format!("{:.1} cm", render::length_cm(b))).unwrap_or_else(|_| "— cm".to_string());
    let size = text(format!("{cm} · fit {:.0}%", fit * 100.0)).font(type_::LABEL).color(if fit < 0.999 { coral() } else { ink().alpha(0.75) }).w(112.0).truncate();
    let name = if s.mode == Mode::Text { s.theme.name() } else { s.mode.label() };
    let mut head = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(text(name.to_string()).font(type_::TITLE).color(ink()).grow(1.0).min_w(0.0).truncate());
    // The favourite star only makes sense in Text mode: other modes print a ready-made ticket,
    // there is no theme to favourite there.
    if s.mode == Mode::Text {
        // No 36 pt overlay here: the Reset button is a child of this same 28 pt row and sits at
        // [629, 110, 59, 24] while the star is at [616, 114.5, 13, 15]. A centred 36 pt hit box
        // would span the Reset button and swallow its press. Measured exception, see TP-173 tests.
        head = head.child(
            row()
                .key("stage-fav")
                .role("button")
                .label(fav_label(fav))
                .focusable(true)
                .size(28.0, 28.0)
                .radius(8.0)
                .center()
                .fill(if fav { amber().alpha(0.18) } else { Color::WHITE.alpha(0.04) })
                .on_press(move |s: &mut App| s.toggle_fav_theme(theme))
                .child(text(if fav { "★" } else { "☆" }).font(type_::LABEL).color(if fav { amber() } else { dim() }))
                .child(
                    Button::new("Reset")
                        .variant(ButtonVariant::Ghost)
                        .help("Clear everything written on this ticket")
                        .on_press(move |s: &mut App| s.reset_writing())
                        .build(kit()),
                ),
        );
    }
    let sub = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(size);
    col().gap(6.0).padding(12.0).radius(12.0).w(preview_w(s)).fill(Color::TRANSPARENT).border(1.0, Color::WHITE.alpha(0.08)).child(head).child(sub)
}

/// The stage, and TK floating over the window below it (`None` while he has no room or no
/// place): the scene is one element, his layer another, so `view` can pin him over everything.
fn paper(s: &App, drop_h: Option<f32>, stage_w: Option<f32>, gaze: (f32, f32), tk_room: Option<WindowRoom>) -> (El, Option<El>) {
    let has_paper = matches!((&s.preview, &s.composed), (Some(_), Ok(_)));
    // There is no point drawing a printer when none is connected. The case (and its slit effects)
    // only appears from Online onward; while Offline or Connecting the stage keeps the ticket and
    // the ghost, so there is still something to read and write on.
    let case_visible = matches!(s.link, Link::Online(_));
    let turned = has_paper && s.preview_turned();
    // A long ticket is scaled down to fit whole on the stage, never below half size; while a part
    // is being typed on it goes back to full size, and the sheet's window keeps the size it had
    // when the box opened (`App::ticket_height`), so typing cannot move the machine.
    let ticket_h = s.ticket_height();
    let (fit, group_k, frame_h) = stage_fit(s, drop_h, stage_w);
    // How much room the printer and its ticket have, to shrink the printer when the ticket is long.
    let room = drop_h.map(|h| h - 8.0).unwrap_or(f32::MAX);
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
    let group = if side_by_side {
        label_stage(s, armed, sheet, label_scene_k(drop_h, stage_w, label_pair_w(w_px)), case_visible)
    } else {
        // The group's own frame, not the stage's full width: `drop_zone`'s `items_center` then gives
        // it a left pad equal to its right one for a plain ticket, a long one and a turned label.
        let group_w = stage_group_w(MACHINE_W * k, w_px * fit);
        let mut pocket = col().key("stage-group").w(group_w);
        // Only a connected printer has a body and slit effects. The sheet is pinned to the group's
        // foot independently of those layers, so leaving them out moves nothing the user writes on.
        if case_visible {
            pocket = pocket.child(at_machine(printer_body(s, armed), k));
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
            pocket.w(MACHINE_W).h(frame_h).scale(group_k).rotate(-std::f32::consts::FRAC_PI_2)
        } else {
            // `h_full` keeps the group's foot pinned to the drop zone: the room the stage has left
            // over stays above the ticket, never between the case and the footer. The pad comes from
            // `stage_pads` rather than from a fixed inset, so the frame is centred for real — first
            // frame (no layout yet) falls back to the stage's own padding.
            let (left, _) = stage_pads(stage_w.unwrap_or(group_w + 2.0 * STAGE_PAD), group_w);
            pocket.h_full().self_start().ml((left - STAGE_PAD).max(0.0)).scale(1.0).rotate(0.0)
        }
    };
    let mut drop_zone = col()
        .key("stage")
        .w_full()
        .grow(1.0)
        .min_h(MACHINE_H * MACHINE_MIN)
        .items_center()
        .justify_center()
        .child(group);
    if beside {
        drop_zone = drop_zone.child(ghost_beside(s, gaze));
    }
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
            let (ticket, case_right) = if side_by_side {
                // Label stage: the turned case with the tag out of its slot, centred on the stage
                // box. TK stands beside it on the same resting spots; nothing is cut out of the
                // room, so the tag and the case keep their places.
                let pair_w = label_pair_w(preview_w(s));
                let label_k = label_scene_k(drop_h, stage_w, pair_w);
                let pair_left = (w - pair_w * label_k) / 2.0;
                let ticket = (pair_left, 0.0, pair_w * label_k, LABEL_CASE_H * label_k);
                let (case_x, _case_y) = label_case_origin();
                let case_right = pair_left + (case_x + LABEL_CASE_W) * label_k;
                (ticket, case_right)
            } else {
                let shown = shown_ticket_h.min((dh - ticket_floor).max(0.0));
                let ticket = ((w - tw) / 2.0, dh - ticket_floor - shown, tw, shown);
                let case_right = w / 2.0 + MACHINE_W * k / 2.0;
                (ticket, case_right)
            };
            let (line, typing) = s.ghost_line_shown();
            // The card takes the room the stage leaves beside the paper, up to its widest: a
            // narrow window gets a taller, narrower bubble rather than a clipped one.
            let max_text = ((w - tw) / 2.0 - GHOST_GAP - GHOST_EDGE - 2.0 * GHOST_PAD_X - 1.0).min(GHOST_TEXT_W);
            let talk = Talk::new(&line, typing, max_text);
            let stack = (talk.w.max(GHOST_BODY_W), talk.h + GHOST_TAIL_GAP + GHOST_BODY_H);
            // TK's room: the window under the top bar. The Print key no longer overlays the stage
            // (it lives in the footer row `print_footer`), so no rectangle is cut out of the room;
            // it goes with the stage into window points.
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
// The pill and the key travel as one row: on the case while it can wear them, beside it once a
    // long ticket has shrunk it. The row keeps its key across both places, so Rune glides the pair
    // from one to the other instead of jumping. A label stage builds its controls in the flow under
    // the turned case (`label_controls`), where they never turn, so the overlay is not added there:
    // doing so would draw the pill and the Print key twice on the same stage.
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
        // No bottom padding: the drop zone reaches the frame's bottom edge, so the printer's foot
        // and the footer below it read as one group instead of two scenes in a tall stage.
        .pb(0.0)
        .gap(12.0)
        .items_center();
    // No frame of its own: the page is the panel now. Only a drag over the stage lights the coral
    // "armed" face, so the drop target is still unmistakable.
    if armed {
        stage = stage.gradient(coral().alpha(0.16), pink().alpha(0.10)).border(2.0, coral());
    }
    stage = stage.child(title_card(s, fit));
    stage = stage.child(drop_zone);
    if let Some(bar) = write_bar_el {
        stage = stage.child(bar);
    }
    // The printing states live under the stage now that the big Print button is a top-bar pill.
    // `min_w(0.0)`: the scene is the row's soft child. Without it its min width is its content's —
    // the 600 pt printer case, the turned label pair — and the row, which cannot shrink the three
    // fixed columns, grew past the window and had the settings column clipped at its right edge.
    let mut out = col().w_full().grow(1.0).min_h(0.0).min_w(0.0).gap(stage_foot_gap()).child(stage);
    if !side_by_side {
        out = out.child(print_footer(s));
    }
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
fn crop_drag(c: &mut render::Crop, dx: f32, dy: f32, w: f32, h: f32) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    c.x = (c.x - dx / w).clamp(0.0, 1.0);
    c.y = (c.y - dy / h).clamp(0.0, 1.0);
}

/// The empty Codes sheet is one big box for the code: a press starts the code text on the paper,
/// and the box stays up while the first characters turn the blank sheet into the real code.
fn code_write_layer(s: &App, full: f32) -> El {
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
        layer = layer.child(el().key("region-code").absolute(x, y).size(w, h).radius(4.0).border(1.0, coral().alpha(0.3)).on_press(|s: &mut App| s.edit_region("_code")));
    }
    layer
}

/// The picture being dragged out of the gallery, following the pointer. It does not take presses,
/// so the drag it belongs to carries on.
fn drag_ghost(s: &App) -> Option<El> {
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

pub fn view(s: &App, cx: &mut Cx<App>) -> El {
    // The height the printer and its ticket actually get: the drop zone (`stage`), not the stage
    // frame, which also holds the write bar and the gaps. In coarse 8 pt steps: a few points more
    // or less do not rebuild the view.
    let drop_h = cx.layout_with("stage", |r| (r[3] / 8.0).round() as i32).map(|q| q as f32 * 8.0);
    let stage_w = cx.layout_with("stage-frame", |r| (r[2] / 8.0).round() as i32).map(|q| q as f32 * 8.0);
    // TK's room: the window below the top bar, and the stage's origin to carry his resting spots
    // (measured from the stage) out into it. Read with the other layouts — never from an event,
    // where `memo` answers `None` and the move would be swallowed.
    let tk_room = match (
        cx.layout_with("window", |r| (r[0], r[1], r[2], r[3])),
        cx.layout_with("top-bar", |r| r[1] + r[3]),
        cx.layout_with("stage", |r| (r[0], r[1])),
    ) {
        (Some(window), Some(bar), Some(stage_at)) => Some(WindowRoom {
            window,
            // The room starts under the top bar, in the body's own points (the pin's origin).
            top: bar - window.1,
            stage_at,
        }),
        _ => None,
    };
    // Where the ghost's eyes should look: the pointer, from the face's centre (the rect is the
    // previous frame's, which is fine for a glance).
    let face = cx.layout_with("ghost-face", |r| (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5));
    let gaze = match (face, s.pointer_at) {
        (Some((fx, fy)), Some((px, py))) => (((px - fx) / 220.0).clamp(-1.0, 1.0), ((py - fy) / 160.0).clamp(-1.0, 1.0)),
        _ => (0.0, 0.0),
    };
    // One bar on top, then the three zones of the open scene — galleries, the stage, printer and
    // print settings — or the stage alone when the panels are shut.
    let mut body = col()
        .key("window")
        .w_full()
        .h_full()
        .padding(24.0)
        .gap(14.0)
        .gradient(style::bg_top(), style::bg_bottom());
    // Each palette has its own weather, behind every panel; a ticket's family dresses it while the
    // Text tab shows that ticket. Effects off means a flat, still window.
    if s.fx_on {
        body = body.child(fx::ambient(s.palette, ticket_family(s)).absolute(0.0, 0.0).w_full().h_full());
    }
    body = body.child(top_bar(s, drop_h, stage_w));
    if let Some(update) = &s.update {
        body = body.child(update_banner(update));
    }
    let mut middle = row().w_full().grow(1.0).min_h(0.0).gap(16.0);
    // The settings column is always on the right. When the gallery is shut the rail stands on the
    // left instead, so the stage is no longer force-centred: it keeps the middle of the window.
    if s.drawer_open {
        middle = middle.child(themes_panel(s));
    } else {
        middle = middle.child(mode_rail(s));
    }
    // The galleries column is 60 pt wider than the settings one, so the stage gets that 60 pt back
    // on its right: the printer and its ticket stay centred in the window instead of sitting 30 pt
    // off, towards the settings. That room is a child of the row, not a margin on the stage: a
    // margin sits outside the row's layout box, so the row kept asking for the stage's whole width
    // plus its 60 pt and the settings column was pushed past the right edge (the Scan key was cut).
    let (stage, tk) = paper(s, drop_h, stage_w, gaze, tk_room);
    middle = middle.child(stage);
    if s.drawer_open {
        middle = middle.child(row().w(SCENE_SPACER_W));
    }
    middle = middle.child(right_panels(s));
    body = body
        .child(middle)
        // Pictures dropped on the window from another app: shown here, ready to print.
        .on_drop_files(|s: &mut App, files, _| s.drop_files(files))
        .on_pointer_move(|s: &mut App, p| s.pointer_at = Some((p.x, p.y)));
    // TK over the whole room below the top bar — over the panels and the stage alike, so his
    // layer is added after the scene; the picture being dragged rides above him, as ever.
    if let Some(tk) = tk {
        body = body.child(tk);
    }
    if let Some(ghost) = drag_ghost(s) {
        body = body.child(ghost);
    }
    // Which build this is, bottom-right over the background and clear of the ticket. Pinned (not
    // laid out in the column), so resizing the window does not move it, and plain text with no
    // press handler, so clicks go through to whatever is under it.
    body = body.child(
        text(version::short())
            .font(STAMP_FONT)
            .color(style::dim_soft())
            .pin(None, None, Some(18.0), Some(10.0))
            .help(version::long()),
    );
    // Ctrl+V of an image: the root hears every clipboard form when no text field has focus, so a
    // picture becomes the source and switches to Image. Plain text still goes to the focused field
    // first — this handler only looks at the image form and never touches the text. It has to sit
    // on the element `root` returns: `rune_kit::root` wraps `body` in a `kit-root`, and Rune only
    // asks the app root for a paste handler.
    rune_kit::root(body, Vec::<El>::new()).on_paste_content(|s: &mut App, content: &rune::ClipboardContent, _tx: &mut rune::Tx| {
        if let Some(image) = content.image() {
            s.paste_picture(image.png());
        }
    })
}

#[cfg(test)]
mod tests;
