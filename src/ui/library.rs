//! The gallery column: the themes panel, its tiles, the mode rail and the image gallery section.

use rune::tok::type_;
use rune::{Color, Drag, El, FileDialogOptions, Key, KeyEvent, Phase, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ScrollBar, TextInput, glyphs};
use crate::app::{App, Mode};
use crate::render::{self, CodeKind, EcLevel, Family, Theme};
use crate::style::{self, amber, coral, dim, ink, panel};

use super::{SIDE_PANEL_W, RAIL_W, RAIL_PAD, FOLD_W, PAD, SECTION_GAP, ROW_GAP, SCROLL_FOOT, HIT, kit, caption, card, choice_fit, hit_area, print_key, row_label, strip_item, switch_row, fold_button, tabs, terminal_info};

/// The width of the left column: the gallery's panel when it is open, the rail when it is shut.
pub(crate) fn left_column_w(open: bool) -> f32 {
    if open { SIDE_PANEL_W } else { RAIL_W }
}

/// A mode tile's side: the rail's width minus its padding on either side, so the tiles are squares.
pub(crate) fn rail_tile_side() -> f32 {
    RAIL_W - 2.0 * RAIL_PAD
}

/// Size of a theme's picture in the gallery, in points.
pub(crate) const THEME_W: f32 = 92.0;

pub(crate) const THEME_H: f32 = 118.0;

/// Size of a picture in the Image gallery: landscape, so a photo is not squashed.
pub(crate) const PIC_W: f32 = 118.0;

pub(crate) const PIC_H: f32 = 92.0;

/// The name under a tile: small, over two lines at most. A file name has no spaces to break on,
/// so it wraps anywhere rather than losing its end to an ellipsis on a single line.
pub(crate) const TILE_NAME: rune::TextStyle = rune::TextStyle::new(11.0, 500.0).lh(14.0);

/// The picked tile's name: the same face at weight 600, so selection is not colour alone.
pub(crate) const TILE_NAME_PICKED: rune::TextStyle = rune::TextStyle { weight: 600.0, ..TILE_NAME };

/// What both pickers show for one choice: its picture in a box (lit coral when picked), a star in
/// the corner to favorite it, and its name underneath. `picture` is the box itself, already set up
/// to be clicked and dragged; the star sits beside it, not inside, so pressing it never starts a drag.
pub(crate) fn pick_tile(w: f32, h: f32, key: &str, name: &str, picked: bool, fav: bool, picture: El, on_star: impl Fn(&mut App) + 'static) -> El {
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
pub(crate) fn family_has_themes(themes: &[Theme], family: Family) -> bool {
    themes.iter().any(|t| t.family() == Some(family))
}

/// Whether the gallery draws `family`'s header at all: a group with nothing on this printer is
/// left out whole instead of naming itself over an empty row. "My themes" is the folder's own
/// panel and stays even empty — but only on the roll, since a custom theme is a pocket ticket.
pub(crate) fn family_is_shown(themes: &[Theme], family: Family, target: render::Target) -> bool {
    family_has_themes(themes, family) || (family == Family::Mine && target == render::Target::Pocket)
}

/// One tile of the theme gallery: the ticket's small picture in a box, lit coral when picked,
/// with its star in the corner and its drag toward the printer. The gallery's filter draws a
/// starred theme only once, and `scope` keeps Favorites keys apart from family keys.
pub(crate) fn theme_tile(s: &App, theme: Theme, scope: &str) -> El {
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
pub(crate) fn theme_gallery(s: &App) -> El {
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
pub(crate) fn avatar_pick(s: &App) -> Option<El> {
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
pub(crate) fn form_switches(s: &App) -> Option<El> {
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

/// Whether a file dialog error only means one was already showing. Rune allows a single dialog
/// and answers a second request with this error instead of queueing it, so a slow native dialog
/// (or a second click on the button) is not a failure: it deserves no banner.
pub(crate) fn is_busy_dialog(message: &str) -> bool {
    message.contains("already open")
}

/// A folder of pictures to pick from, and the switch that prints new arrivals by itself.
pub(crate) fn gallery_section(s: &App) -> El {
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

/// One mode of the shut gallery's rail: the mode's own word in a square tile, coral when it is the
/// one on screen. Pressing it opens the gallery on that mode.
// TP-84: selection gets a heavier face + accent border, never colour-only.
pub(crate) fn mode_tile(mode: Mode, selected: bool) -> El {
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
pub(crate) fn mode_rail(s: &App) -> El {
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
pub(crate) fn themes_panel(s: &App) -> El {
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

// ---- Atelier Lot 3: the 280 pt Library drawer -------------------------------

/// Width of the Atelier library drawer, in points.
pub(crate) const ATELIER_LIBRARY_W: f32 = 280.0;

/// The title in the drawer's compact header for each mode.
fn atelier_library_title(mode: Mode) -> &'static str {
    match mode {
        Mode::Text => "Themes",
        Mode::Image => "Pictures",
        Mode::Codes => "Code templates",
        Mode::Terminal => "CLI & MCP",
    }
}

/// A lowercase stable slug for a family, used in the header and group keys.
fn family_slug(family: Family) -> &'static str {
    match family {
        Family::Shop => "shops",
        Family::Travel => "travel",
        Family::OldWorld => "old-world",
        Family::Papers => "papers",
        Family::Forms => "forms",
        Family::Retro => "retro",
        Family::Labels => "labels",
        Family::Mine => "my-themes",
    }
}

/// Key handler of the Atelier live search box: text typed appends to App::theme_search,
/// Backspace deletes the last character, Escape clears a non-empty query.
fn atelier_search_key(s: &mut App, e: &KeyEvent, _: &mut Tx) -> bool {
    match &e.key {
        Key::Text(text) if !e.mods.cmd && !e.mods.ctrl => {
            let mut changed = false;
            for ch in text.chars() {
                if !ch.is_control() {
                    s.theme_search.push(ch);
                    changed = true;
                }
            }
            if changed {
                s.touch();
            }
            true
        }
        Key::Backspace => {
            if s.theme_search.pop().is_some() {
                s.touch();
            }
            true
        }
        Key::Escape => {
            if !s.theme_search.is_empty() {
                s.theme_search.clear();
                s.touch();
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

/// The live search field of the Text library. App::theme_search is a String (no TextEdit field
/// exists on App), so this is a focusable textbox pill whose key handler edits that String
/// directly, with the same placeholder and clear cross as a kit TextInput.
fn atelier_search_field(s: &App, count: usize) -> El {
    let query = s.theme_search.trim();
    let mut field = row()
        .key("theme-search")
        .role("textbox")
        .label("Search themes")
        .focusable(true)
        .w_full()
        .h(36.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(10.0)
        .fill(Color::BLACK.alpha(0.22))
        .border(1.0, style::control_border())
        .on_key(atelier_search_key)
        .child(icon(&glyphs::SEARCH, 14.0).color(dim()).a11y_hidden());
    if query.is_empty() {
        field = field.child(
            text(format!("Search {count} themes…"))
                .key("theme-search-placeholder")
                .font(type_::LABEL)
                .color(dim())
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    } else {
        field = field
            .child(
                text(s.theme_search.clone())
                    .key("theme-search-text")
                    .font(type_::LABEL)
                    .color(ink())
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                row()
                    .key("theme-search-clear")
                    .role("button")
                    .label("Clear search")
                    .help("Clear search")
                    .focusable(true)
                    .size(36.0, 36.0)
                    .center()
                    .radius(8.0)
                    .on_press(|s: &mut App| {
                        s.theme_search.clear();
                        s.touch();
                    })
                    .child(text("×".to_string()).font(type_::BODY).color(dim())),
            );
    }
    field
}

/// Whether a theme matches the already-lowercased search query by name, tagline or family.
fn theme_matches_query(theme: Theme, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    theme.name().to_lowercase().contains(query)
        || theme.tagline().to_lowercase().contains(query)
        || theme.family().is_some_and(|f| f.label().to_lowercase().contains(query))
}

/// One collapsible family header: a 36 pt full-width press target with a caret, the family name
/// and its theme count. Pressing it folds or unfolds that family through App::toggle_family_collapse.
fn atelier_family_header(family: Family, count: usize, open: bool, can_toggle: bool) -> El {
    let slug = family_slug(family);
    let label = family.label();
    let mut header = row()
        .key(format!("atelier-family-header-{slug}"))
        .label(format!("{label}, {count} themes, {}", if open { "expanded" } else { "collapsed" }))
        .focusable(can_toggle)
        .focus_selected(open)
        .w_full()
        .h(36.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .child(
            icon(&glyphs::CHEVRON_DOWN, 14.0)
                .key(format!("atelier-family-caret-{slug}"))
                .color(dim())
                .rotate(if open { 0.0 } else { -std::f32::consts::FRAC_PI_2 })
                .a11y_hidden(),
        )
        .child(text(label.to_string()).key(format!("atelier-family-label-{slug}")).font(type_::LABEL).color(ink()))
        .child(row().grow(1.0))
        .child(text(count.to_string()).key(format!("atelier-family-count-{slug}")).font(type_::LABEL).color(dim()));
    if can_toggle {
        // Only an unfiltered list honours the collapse set; while searching the family is forced
        // open and its header must not silently mutate collapsed_families.
        header = header.role("button").on_press(move |s: &mut App| s.toggle_family_collapse(family));
    } else {
        header = header.role("none");
    }
    header
}

/// The Text-mode library content: live search, Favourites deduplicated by id, collapsible
/// family sections and the Surprise me / form switches footer.
fn atelier_theme_library(s: &App) -> El {
    let label_target = s.on_a_label_printer();
    let target = if label_target { render::Target::Label } else { render::Target::Pocket };
    let available = render::themes_for(target);
    let query = s.theme_search.trim().to_lowercase();
    let matching: Vec<Theme> = available.iter().copied().filter(|t| theme_matches_query(*t, &query)).collect();
    let mut content = col().key("atelier-library-content").w_full().gap(12.0);
    content = content.child(atelier_search_field(s, available.len()));
    if !query.is_empty() && matching.is_empty() {
        content = content.child(
            text("No matching theme".to_string())
                .key("atelier-search-empty")
                .font(type_::BODY)
                .color(dim())
                .wrap(),
        );
    } else if available.is_empty() && label_target {
        content = content.child(text("No label themes yet. Use Image for now.".to_string()).font(type_::LABEL).color(dim()).wrap());
    } else {
        // Favourites are deduplicated by id and live only at the top: a starred theme is never
        // drawn again under its family. Filtering applies to favourites too.
        let mut favorites: Vec<Theme> = Vec::new();
        let mut seen_fav: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for theme in s.favorite_themes() {
            if theme.target() == target && theme_matches_query(theme, &query) && seen_fav.insert(theme.id()) {
                favorites.push(theme);
            }
        }
        let favorite_ids: std::collections::HashSet<&str> = favorites.iter().map(|t| t.id()).collect();
        if !favorites.is_empty() {
            let mut tiles = row().w_full().flex_wrap().gap(10.0);
            for theme in &favorites {
                tiles = tiles.child(theme_tile(s, *theme, "fav-"));
            }
            content = content
                .child(text("★ Favourites".to_string()).key("atelier-favourites-header").font(type_::LABEL).color(amber()))
                .child(tiles);
        }
        // Plain has no Family variant, so it leads the list under a plain caption and cannot be
        // stored in collapsed_families; every real family below folds through the App set.
        if matching.contains(&Theme::Plain) && !favorite_ids.contains(Theme::Plain.id()) {
            let tiles = row().w_full().flex_wrap().gap(10.0).child(theme_tile(s, Theme::Plain, ""));
            content = content
                .child(
                    row()
                        .key("atelier-family-header-plain")
                        .w_full()
                        .h(36.0)
                        .gap(8.0)
                        .center_y()
                        .child(text("Plain".to_string()).key("atelier-family-label-plain").font(type_::LABEL).color(ink()))
                        .child(row().grow(1.0))
                        .child(text("1".to_string()).key("atelier-family-count-plain").font(type_::LABEL).color(dim())),
                )
                .child(tiles);
        }
        for family in Family::ALL {
            let themes: Vec<Theme> = matching
                .iter()
                .copied()
                .filter(|t| t.family() == Some(family) && !favorite_ids.contains(t.id()))
                .collect();
            if !query.is_empty() && themes.is_empty() {
                continue;
            }
            if !family_is_shown(&themes, family, target) {
                continue;
            }
            // A non-empty search auto-expands families even if they were folded before.
            let searching = !query.is_empty();
            let collapsed = !searching && s.collapsed_families.contains(&family);
            content = content.child(atelier_family_header(family, themes.len(), !collapsed, !searching));
            if collapsed {
                continue;
            }
            if family == Family::Mine {
                let controls = row()
                    .key("atelier-my-themes-controls")
                    .w_full()
                    .gap(6.0)
                    .center_y()
                    .flex_wrap()
                    .child(Button::new("Open folder").variant(ButtonVariant::Ghost).on_press(|s: &mut App| s.open_themes_folder()).build(kit()))
                    .child(Button::new("Reload").variant(ButtonVariant::Ghost).on_press(|s: &mut App| s.reload_themes()).build(kit()));
                content = content.child(controls);
                if themes.is_empty() {
                    content = content.child(
                        text("Drop a .json theme file in the folder to add your own; delete it to remove it.".to_string())
                            .font(type_::LABEL)
                            .color(dim())
                            .wrap(),
                    );
                } else {
                    let mut tiles = row().w_full().flex_wrap().gap(10.0);
                    for theme in &themes {
                        tiles = tiles.child(theme_tile(s, *theme, ""));
                    }
                    content = content.child(tiles);
                }
                for problem in s.theme_report.errors.iter().take(3) {
                    content = content.child(text(problem.clone()).font(type_::LABEL).color(coral()).wrap());
                }
            } else {
                let mut tiles = row().w_full().flex_wrap().gap(10.0);
                for theme in &themes {
                    tiles = tiles.child(theme_tile(s, *theme, ""));
                }
                content = content.child(tiles);
            }
        }
    }
    content = content.child(row_label(
        "Out of ideas?",
        dim(),
        Button::new("Surprise me").variant(ButtonVariant::Ghost).on_press(|s: &mut App| s.surprise_me()).build(kit()),
        false,
    ));
    if let Some(switches) = form_switches(s) {
        content = content.child(card(switches));
    }
    content
}

/// The Image-mode library content: the existing picture folder gallery, fitted in 280 pt.
fn atelier_picture_library(s: &App) -> El {
    col().key("atelier-pictures-library").w_full().gap(8.0).child(gallery_section(s))
}

/// The Code Type selector: a 2x2 grid of content-sized radio chips instead of four equal columns.
/// At 248 pt drawer content width two 121 pt cells fit "Code 128" whole with room to spare, where
/// a 4-column choice_fit gave each only 62 pt and clipped the longer labels.
fn atelier_code_kind_selector(selected: usize) -> El {
    let mut grid = col().key("atelier-code-kind").w_full().gap(6.0);
    let mut next = 0usize;
    for pair in CodeKind::ALL.chunks(2) {
        let mut line = row().w_full().gap(6.0);
        for &kind in pair {
            let i = next;
            next += 1;
            let on = i == selected;
            line = line.child(
                row()
                    .key(format!("atelier-code-kind-{i}"))
                    .role("radio")
                    .label(kind.label().to_string())
                    .focusable(true)
                    .focus_selected(on)
                    .grow(1.0)
                    .min_w(0.0)
                    .h(32.0)
                    .px(8.0)
                    .center()
                    .radius(6.0)
                    .fill(if on { coral() } else { kit().c.layer_01 })
                    .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { style::control_border() })
                    .on_press(move |s: &mut App| {
                        s.code_opts.kind = CodeKind::ALL[i];
                        s.touch();
                    })
                    .child(
                        text(kind.label().to_string())
                            .key("label")
                            .font(if on { rune::TextStyle::new(12.0, 600.0) } else { type_::LABEL })
                            .color(if on { style::on_accent() } else { ink() }),
                    ),
            );
        }
        grid = grid.child(line);
    }
    grid
}

/// The Codes-mode sidebar: compact inline controls mirroring code_settings (Type, Correction on
/// QR only, Text underneath) with the same state fields and setters.
fn atelier_codes_library(s: &App) -> El {
    let o = s.code_opts;
    let kind_ix = CodeKind::ALL.iter().position(|k| *k == o.kind).unwrap_or(0);
    let ec_ix = EcLevel::ALL.iter().position(|e| *e == o.ec).unwrap_or(1);
    let mut out = col()
        .key("atelier-codes-library")
        .w_full()
        .gap(12.0)
        .child(
            strip_item(
                "Type",
                atelier_code_kind_selector(kind_ix),
                true,
            )
            .key("atelier-code-type"),
        );
    if o.kind == CodeKind::Qr {
        out = out.child(
            strip_item(
                "Correction",
                choice_fit(&EcLevel::ALL.map(EcLevel::label), Some(ec_ix), |s, i| {
                    s.code_opts.ec = EcLevel::ALL[i];
                    s.touch();
                })
                .key("atelier-code-ec"),
                true,
            )
            .key("atelier-code-correction"),
        );
    }
    out.child(
        switch_row("Text underneath", o.caption, |s: &mut App| {
            s.code_opts.caption = !s.code_opts.caption;
            s.touch();
        })
        .key("atelier-code-caption"),
    )
    .child(text("The code is typed on its sheet.".to_string()).font(type_::LABEL).color(dim()).wrap())
}

/// The Terminal-mode sidebar: compact inline terminal settings (Text size, Print live output),
/// the command-line usage hints, a compact MCP block and the live session status with Clear.
fn atelier_terminal_library(s: &App) -> El {
    let usage = |line: &str| {
        row()
            .px(10.0)
            .h(30.0)
            .center_y()
            .radius(8.0)
            .fill(Color::BLACK.alpha(0.35))
            .child(text(line.to_string()).font(type_::BODY).color(coral()))
    };
    let state = if s.term.live { "Live session connected" } else { "No live session" };
    let listening = crate::mcp_http::LISTENING.load(std::sync::atomic::Ordering::Relaxed);
    let (mcp_state, mcp_color) = if listening { ("Listening", dim()) } else { ("Port busy: pick another", coral()) };
    let (http_url, http_cmd, http_json) = (crate::mcp_setup::http_url(), crate::mcp_setup::claude_code_http_command(), crate::mcp_setup::json_http_config());
    let exe = crate::mcp_setup::mcp_exe();
    let (code_cmd, json) = (crate::mcp_setup::claude_code_command(&exe), crate::mcp_setup::json_config(&exe));
    let copy = |label: &'static str, what: String, note: &'static str| {
        Button::new(label)
            .on_press_tx(move |s: &mut App, tx: &mut Tx| {
                tx.copy(what.clone());
                s.status = note.into();
                s.touch();
            })
            .build(kit())
    };
    col()
        .key("atelier-terminal-library")
        .w_full()
        .gap(12.0)
        .child(
            strip_item(
                "Text size",
                choice_fit(&["Small", "Medium", "Large"], Some(s.term.size), |s, i| {
                    s.term.size = i;
                    s.touch();
                })
                .key("atelier-term-size"),
                true,
            )
            .key("atelier-term-size-block"),
        )
        .child(
            switch_row("Print live output", s.term.auto, |s: &mut App| {
                s.term.auto = !s.term.auto;
                s.touch();
            })
            .key("atelier-term-live"),
        )
        .child(
            strip_item(
                "From a terminal",
                col()
                    .w_full()
                    .gap(4.0)
                    .child(usage("dir | tronic-print"))
                    .child(usage("tronic-print -- git log --oneline -5"))
                    .child(usage("tronic-print --live -- cargo build"))
                    .child(text("Keep the app open and connected.".to_string()).font(type_::LABEL).color(dim())),
                true,
            )
            .key("atelier-term-cli"),
        )
        .child(
            strip_item(
                "From an AI assistant (MCP)",
                col()
                .w_full()
                .gap(6.0)
                .child(
                    text(format!("While the app is open it is an MCP server at {http_url} (this computer only)."))
                        .font(type_::LABEL)
                        .color(dim())
                        .wrap(),
                )
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .flex_wrap()
                        .child(text("Port".to_string()).font(type_::LABEL).color(dim()))
                        .child(
                            TextInput::new(&s.mcp_port)
                                .placeholder("7391")
                                .width(Some(90.0))
                                .on_key(print_key)
                                .on_edit(|s: &mut App| &mut s.mcp_port)
                                .build(kit()),
                        )
                        .child(Button::new("Apply").on_press(|s: &mut App| s.apply_mcp_port()).build(kit())),
                )
                .child(text(mcp_state.to_string()).font(type_::LABEL).color(mcp_color))
                .child(
                    row()
                        .gap(6.0)
                        .flex_wrap()
                        .child(copy("Copy URL", http_url, "MCP URL copied: paste it in any app that takes an MCP server URL"))
                        .child(copy("Copy command", http_cmd, "Claude Code command copied: paste it in a terminal"))
                        .child(copy("Copy JSON", http_json, "JSON config copied: paste it in your assistant's MCP settings")),
                )
                .child(
                    text("Or run it through the helper program (stdio):".to_string())
                        .key("atelier-term-mcp-stdio-note")
                        .font(type_::LABEL)
                        .color(dim())
                        .wrap(),
                )
                .child(
                    row()
                        .key("atelier-term-mcp-stdio")
                        .gap(6.0)
                        .flex_wrap()
                        .child(copy("Copy stdio command", code_cmd, "Claude Code command copied: paste it in a terminal"))
                        .child(copy("Copy stdio JSON", json, "JSON config copied: paste it in your assistant's MCP settings")),
                )
                .child(
                    text("Claude Desktop, Cursor and others take the JSON. Run tronic-mcp --config for the full steps.".to_string())
                        .key("atelier-term-mcp-help")
                        .font(type_::LABEL)
                        .color(dim())
                        .wrap(),
                ),
                true,
            )
            .key("atelier-term-mcp"),
        )
        .child(row_label(
            &format!("{state}  ·  {} lines, {} not printed", s.term.total(), s.term.unprinted()),
            dim(),
            Button::new("Clear")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut App| {
                    s.term.clear();
                    s.touch();
                })
                .build(kit()),
            false,
        ))
}

/// The Atelier Library drawer: a 280 pt full-height panel card with a compact mode-specific
/// header and collapse button, and a scrolling body per mode. No duplicate mode tabs live here.
#[allow(dead_code)]
pub(super) fn atelier_library(s: &App) -> El {
    let title = atelier_library_title(s.mode);
    let body = match s.mode {
        Mode::Text => atelier_theme_library(s),
        Mode::Image => atelier_picture_library(s),
        Mode::Codes => atelier_codes_library(s),
        Mode::Terminal => atelier_terminal_library(s),
    };
    let k = kit();
    let content = col().w_full().gap(12.0).child(body).pb(SCROLL_FOOT);
    col()
        .key("atelier-library")
        .w(ATELIER_LIBRARY_W)
        .h_full()
        .padding(16.0)
        .gap(12.0)
        .radius(12.0)
        .fill(panel())
        .border(1.0, style::control_border())
        .child(
            row()
                .key("atelier-library-header")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(title.to_string())
                        .key("atelier-library-title")
                        .font(rune::TextStyle::new(16.0, 600.0))
                        .color(ink())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    row()
                        .key("atelier-library-collapse")
                        .role("button")
                        .label("Hide library")
                        .help("Hide library")
                        .focusable(true)
                        .size(36.0, 36.0)
                        .center()
                        .radius(8.0)
                        .border(1.0, style::control_border())
                        .on_press(|s: &mut App| s.toggle_drawer())
                        .child(text("◀".to_string()).font(type_::LABEL).color(dim())),
                ),
        )
        .child(
            col()
                .key("atelier-library-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(content)
                .scroll_bar(k),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{El, col};

    fn atelier_view(s: &App, _cx: &mut rune::Cx<App>) -> El {
        let body = col()
            .key("test-window")
            .w_full()
            .h_full()
            .padding(24.0)
            .gap(14.0)
            .gradient(style::bg_top(), style::bg_bottom())
            .child(atelier_library(s));
        rune_kit::root(body, Vec::<El>::new())
    }

    fn scene(setup: impl FnOnce(&mut App)) -> rune::Runtime<App> {
        let mut app = App::default();
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        app.images = Some(rune::ImageCache::new(waker));
        app.drawer_open = true;
        app.theme_search.clear();
        app.collapsed_families.clear();
        app.fav_themes.clear();
        setup(&mut app);
        let mut rt = rune::Runtime::new(app, atelier_view, (760.0, 940.0), rune::Env::new(false, 1.0));
        for _ in 0..4 {
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    fn settle(rt: &mut rune::Runtime<App>) {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn rect_of(rt: &rune::Runtime<App>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element keyed {key}"))
            .rect
    }

    fn center_of(rt: &rune::Runtime<App>, key: &str) -> (f32, f32) {
        let r = rect_of(rt, key);
        (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
    }

    fn click_at(rt: &mut rune::Runtime<App>, at: (f32, f32)) {
        rt.pointer_down(at.0, at.1);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(rt);
    }

    fn click_key(rt: &mut rune::Runtime<App>, key: &str) {
        let at = center_of(rt, key);
        click_at(rt, at);
    }

    fn has_key(rt: &rune::Runtime<App>, key: &str) -> bool {
        rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
    }

    fn has_text(rt: &rune::Runtime<App>, text: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| !e.exiting && e.opacity > 0.0 && e.text.as_deref() == Some(text))
    }

    fn has_text_containing(rt: &rune::Runtime<App>, needle: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| !e.exiting && e.opacity > 0.0 && e.text.as_deref().is_some_and(|t| t.contains(needle)))
    }

    fn element_with(rt: &rune::Runtime<App>, key: &str) -> rune::ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element keyed {key}"))
    }

    fn center_of_role_label(rt: &rune::Runtime<App>, role: &str, label: &str) -> (f32, f32) {
        let e = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.role == role && e.label.as_deref() == Some(label))
            .unwrap_or_else(|| panic!("no element role {role} labelled {label:?}"));
        (e.rect[0] + e.rect[2] * 0.5, e.rect[1] + e.rect[3] * 0.5)
    }

    fn click_role_label(rt: &mut rune::Runtime<App>, role: &str, label: &str) {
        let at = center_of_role_label(rt, role, label);
        click_at(rt, at);
    }

    #[test]
    fn atelier_library_header_titles_and_collapse_button_toggle_drawer() {
        let modes = [
            (Mode::Text, "Themes"),
            (Mode::Image, "Pictures"),
            (Mode::Codes, "Code templates"),
            (Mode::Terminal, "CLI & MCP"),
        ];
        for (mode, title) in modes {
            let mut rt = scene(|s| {
                s.mode = mode;
                s.drawer_open = true;
            });
            let panel = rect_of(&rt, "atelier-library");
            assert!((panel[2] - ATELIER_LIBRARY_W).abs() <= 1.0, "{mode:?}: library is {} pt wide, expected 280", panel[2]);
            assert!(has_key(&rt, "atelier-library-title"));
            assert!(has_text(&rt, title), "{mode:?}: title {title:?} missing");
            let no_tabs = !rt.elements().into_iter().any(|e| {
                !e.exiting
                    && e.key.as_deref().is_some_and(|k| k == "tab-pill" || k.starts_with("tab-") || k.starts_with("rail-mode-"))
            });
            assert!(no_tabs, "{mode:?}: duplicate mode tabs inside the drawer");
            let collapse = element_with(&rt, "atelier-library-collapse");
            assert!(collapse.rect[2] >= 36.0 && collapse.rect[3] >= 36.0, "{mode:?}: collapse hit area is {:?}, expected >= 36x36", collapse.rect);
            assert_eq!(collapse.label.as_deref(), Some("Hide library"));
            assert!(has_text(&rt, "◀"), "{mode:?}: the collapse cross is missing its arrow");
            click_key(&mut rt, "atelier-library-collapse");
            assert!(!rt.state.drawer_open, "{mode:?}: the collapse button did not toggle the drawer");
            assert!(rt.state.dirty, "{mode:?}: collapsing did not request a redraw");
        }
    }

    #[test]
    fn theme_search_filters_by_name_tagline_family_and_shows_empty_state() {
        let by_name = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = "RECEIPT".into();
        });
        assert!(has_key(&by_name, "theme-receipt"), "case-insensitive name search missed Receipt");
        assert!(!has_key(&by_name, "theme-wanted"), "name search left an unrelated theme visible");
        assert!(has_key(&by_name, "theme-search-clear"), "non-empty query has no clear button");

        let by_tagline = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = "wax seal".into();
        });
        assert!(has_key(&by_tagline, "theme-parchment"), "tagline search missed Parchment (wax seal)");
        assert!(!has_key(&by_tagline, "theme-receipt"));

        let by_family = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = "TRAVEL".into();
        });
        assert!(has_key(&by_family, "theme-boarding"), "family search missed Boarding pass (Travel)");
        assert!(has_key(&by_family, "theme-flight"), "family search missed Flight ticket (Travel)");
        assert!(!has_key(&by_family, "theme-receipt"));

        let empty = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = "zzzz-no-such-theme".into();
        });
        assert!(has_key(&empty, "atelier-search-empty"));
        assert!(has_text(&empty, "No matching theme"), "friendly empty state is missing");
        assert!(!has_key(&empty, "theme-receipt"));
        assert!(!has_key(&empty, "fav-theme-receipt"));
    }

    #[test]
    fn theme_search_clear_button_clears_the_query_and_restores_all_themes() {
        let count = render::themes_for(render::Target::Pocket).len();
        let placeholder = format!("Search {count} themes…");
        let rt = scene(|s| {
            s.mode = Mode::Text;
        });
        assert!(has_text(&rt, &placeholder), "placeholder {placeholder:?} missing; got texts of search field");
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = "receipt".into();
        });
        let clear = element_with(&rt, "theme-search-clear");
        assert!(clear.rect[2] >= 36.0 && clear.rect[3] >= 36.0, "clear button hit area {:?}", clear.rect);
        click_key(&mut rt, "theme-search-clear");
        assert!(rt.state.theme_search.is_empty(), "the clear cross did not empty theme_search");
        assert!(has_text(&rt, &placeholder), "clearing did not bring the placeholder back");
        assert!(has_key(&rt, "theme-receipt") && has_key(&rt, "theme-wanted"), "clearing did not restore all themes");
    }

    #[test]
    fn family_collapse_hides_tiles_and_header_toggles_family_collapse() {
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
        });
        assert!(has_key(&rt, "theme-receipt"));
        let header = element_with(&rt, "atelier-family-header-shops");
        assert_eq!(header.role, "button");
        assert!(
            header.rect[2] >= 36.0 && header.rect[3] >= 36.0,
            "family header hit area is {:?}, expected >= 36x36",
            header.rect
        );
        click_key(&mut rt, "atelier-family-header-shops");
        assert!(rt.state.collapsed_families.contains(&Family::Shop), "the header did not fold Shops in the App set");
        assert!(!has_key(&rt, "theme-receipt"), "a collapsed family still draws its tiles");
        assert!(has_key(&rt, "atelier-family-header-shops"), "the collapsed family header disappeared");
        let shop_count = render::themes_for(render::Target::Pocket)
            .into_iter()
            .filter(|t| t.family() == Some(Family::Shop))
            .count();
        let expected_count = shop_count.to_string();
        assert_eq!(
            element_with(&rt, "atelier-family-count-shops").text.as_deref(),
            Some(expected_count.as_str()),
            "family header does not show its theme count"
        );
        click_key(&mut rt, "atelier-family-header-shops");
        assert!(!rt.state.collapsed_families.contains(&Family::Shop));
        assert!(has_key(&rt, "theme-receipt"), "expanding the family did not bring its tiles back");

        // A live search auto-expands a matching family even when it was folded before.
        let searched = scene(|s| {
            s.mode = Mode::Text;
            s.collapsed_families.insert(Family::Shop);
            s.theme_search = "receipt".into();
        });
        assert!(has_key(&searched, "theme-receipt"), "search did not auto-expand the collapsed Shops family");

        // While searching the header is inert: clicking it must not silently mutate collapsed_families.
        let mut searching = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = "travel".into();
        });
        assert!(has_key(&searching, "theme-boarding"));
        assert!(!searching.state.collapsed_families.contains(&Family::Travel));
        assert_eq!(element_with(&searching, "atelier-family-header-travel").role, "none");
        click_key(&mut searching, "atelier-family-header-travel");
        assert!(
            searching.state.collapsed_families.is_empty(),
            "clicking a family header during search mutated collapsed_families"
        );
        assert!(has_key(&searching, "theme-boarding"), "search results vanished after clicking the inert header");
    }

    #[test]
    fn favourites_are_deduplicated_by_id_at_top() {
        let rt = scene(|s| {
            s.mode = Mode::Text;
            s.fav_themes = vec!["receipt".into(), "plain".into(), "diner".into(), "receipt".into()];
        });
        let keys: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.key)
            .collect();
        for id in ["receipt", "plain", "diner"] {
            let fav = format!("fav-theme-{id}");
            let family = format!("theme-{id}");
            assert_eq!(keys.iter().filter(|k| k.as_str() == fav).count(), 1, "{id}: not exactly one Favourites tile");
            assert!(!keys.contains(&family), "{id}: also drawn under its family");
            assert!(keys.contains(&format!("{fav}-star")), "{id}: lost its star");
        }
        assert!(has_text(&rt, "★ Favourites"), "the Favourites header is missing");
        assert!(keys.iter().any(|k| k == "theme-pharmacy"), "a non-favourite theme lost its tile");
    }

    #[test]
    fn codes_sidebar_renders_and_updates_code_controls() {
        let mut rt = scene(|s| {
            s.mode = Mode::Codes;
        });
        assert!(has_key(&rt, "atelier-codes-library"));
        assert!(has_key(&rt, "atelier-code-kind"));
        assert!(has_text(&rt, "Type"));
        assert!(has_text(&rt, "Correction"), "Correction should appear for the default QR kind");
        assert!(has_text(&rt, "Text underneath"));
        for label in CodeKind::ALL.map(CodeKind::label) {
            assert!(has_text(&rt, label), "code kind {label:?} is missing");
        }
        // The longest label must fit its 2x2 cell whole, not just exist in the tree.
        let longest = "Code 128";
        let (needed, _) = rune::text::measure(longest, &[], type_::LABEL, None);
        let option = element_with(&rt, "atelier-code-kind-1");
        assert_eq!(option.label.as_deref(), Some(longest));
        assert_eq!(option.role, "radio");
        assert!(
            option.rect[2] + 0.5 >= needed + 16.0,
            "{longest:?} cell is {:.1} pt wide, needs {:.1} pt of text + 16 pt padding",
            option.rect[2],
            needed
        );
        let option_label = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(longest))
            .expect("Code 128 label element missing");
        assert!(
            option_label.rect[2] + 0.5 >= needed,
            "Code 128 label box is {:.1} pt, text needs {:.1} pt (truncated)",
            option_label.rect[2],
            needed
        );
        assert!(has_text(&rt, "The code is typed on its sheet."));
        click_role_label(&mut rt, "radio", "Code 128");
        assert_eq!(rt.state.code_opts.kind, CodeKind::Code128);
        assert!(!has_key(&rt, "atelier-code-ec"), "Correction must hide for non-QR codes");
        click_role_label(&mut rt, "radio", "QR");
        assert_eq!(rt.state.code_opts.kind, CodeKind::Qr);
        assert!(has_key(&rt, "atelier-code-ec"));
        click_role_label(&mut rt, "radio", "H");
        assert_eq!(rt.state.code_opts.ec, EcLevel::High);
        assert!(rt.state.code_opts.caption);
        click_role_label(&mut rt, "switch", "Text underneath");
        assert!(!rt.state.code_opts.caption);
    }

    #[test]
    fn terminal_sidebar_renders_and_updates_terminal_controls() {
        let mut rt = scene(|s| {
            s.mode = Mode::Terminal;
        });
        assert!(has_key(&rt, "atelier-terminal-library"));
        assert!(has_key(&rt, "atelier-term-size"));
        assert!(has_key(&rt, "atelier-term-live"));
        assert!(has_text(&rt, "Text size"));
        for label in ["Small", "Medium", "Large"] {
            assert!(has_text(&rt, label), "terminal text size {label:?} is missing");
        }
        assert!(has_text(&rt, "Print live output"));
        assert!(has_text(&rt, "From a terminal"));
        assert!(has_text(&rt, "From an AI assistant (MCP)"));
        assert!(has_text(&rt, "Port"));
        assert!(has_text(&rt, "Apply"));
        assert!(has_text(&rt, "dir | tronic-print"));
        // Both MCP transports stay reachable from the Atelier sidebar: HTTP and stdio.
        assert!(has_text(&rt, "Copy URL"));
        assert!(has_text(&rt, "Copy command"));
        assert!(has_text(&rt, "Copy JSON"));
        assert!(has_text(&rt, "Or run it through the helper program (stdio):"));
        assert!(has_key(&rt, "atelier-term-mcp-stdio"));
        assert!(has_text(&rt, "Copy stdio command"), "the stdio Claude Code command copy button is missing");
        assert!(has_text(&rt, "Copy stdio JSON"), "the stdio JSON copy button is missing");
        assert!(
            has_text(&rt, "Claude Desktop, Cursor and others take the JSON. Run tronic-mcp --config for the full steps."),
            "the stdio helper note is missing"
        );
        assert!(has_text_containing(&rt, "No live session"), "live session status is missing");
        click_role_label(&mut rt, "radio", "Large");
        assert_eq!(rt.state.term.size, 2, "clicking Large did not set the terminal text size");
        assert!(rt.state.term.auto, "Print live output starts on");
        click_role_label(&mut rt, "switch", "Print live output");
        assert!(!rt.state.term.auto, "Print live output did not toggle off");
    }

    #[test]
    fn image_library_keeps_the_picture_gallery_inside_280_points() {
        let rt = scene(|s| {
            s.mode = Mode::Image;
            s.gallery.dir = Some(std::path::PathBuf::from("pictures"));
            s.gallery.entries.clear();
        });
        let panel = rect_of(&rt, "atelier-library");
        assert!((panel[2] - ATELIER_LIBRARY_W).abs() <= 1.0);
        assert!(has_key(&rt, "atelier-pictures-library"));
        assert!(has_text(&rt, "Pictures"));
        assert!(has_text(&rt, "File…"), "the File picker is missing");
        assert!(has_text(&rt, "Folder…"), "the Folder picker is missing");
        assert!(has_text(&rt, "Print new pictures automatically"), "the auto-print switch is missing");
        assert!(has_text(&rt, "No pictures in this folder yet."));
    }
}
