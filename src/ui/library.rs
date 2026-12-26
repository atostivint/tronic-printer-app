//! The gallery column: the themes panel, its tiles, the mode rail and the image gallery section.

use rune::tok::type_;
use rune::{Color, Drag, El, FileDialogOptions, Phase, ScrollSpec, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ScrollBar};
use crate::app::{App, Mode};
use crate::render::{self, Family, Theme};
use crate::style::{self, amber, coral, dim, ink, panel};

use super::{SIDE_PANEL_W, RAIL_W, RAIL_PAD, FOLD_W, PAD, SECTION_GAP, ROW_GAP, SCROLL_FOOT, HIT, kit, caption, card, hit_area, row_label, switch_row, strip_item, fold_button, tabs, terminal_info};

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
