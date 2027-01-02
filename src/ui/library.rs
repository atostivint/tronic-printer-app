//! The Atelier library drawer: the theme and picture tiles, the picture-folder gallery, and the
//! per-mode library panels (Text: live search, Favourites and collapsible family groups; Image:
//! the gallery; Codes and Terminal: their side panels, delegated to their own modules).

use rune::tok::type_;
use rune::{Color, Drag, El, FileDialogOptions, Key, KeyEvent, Phase, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ScrollBar, TextInput, glyphs};
use crate::app::{App, Mode, family_slug};
use crate::render::{self, Family, Theme};
use crate::style::{self, amber, coral, dim, ink, panel};

use super::{ROW_GAP, SCROLL_FOOT, HIT, kit, caption, card, hit_area, row_label, switch_row, print_key, segmented_press_over};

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
        .child(text(folder.clone()).font(type_::BODY).color(if g.dir.is_some() { ink() } else { dim() }).grow(1.0).min_w(0.0).truncate())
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
    // Sub-folders of the chosen root, when there are any: open one to browse only its own
    // pictures, and go back up with the back button (the line above it is the breadcrumb).
    // With no sub-folder entered the gallery still shows every picture under the root,
    // nested ones included, so nothing is hidden until the user narrows the view.
    if g.dir.is_some() {
        let folders = g.subfolders();
        if g.view_folder.is_some() || !folders.is_empty() {
            let mut nav = col().w_full().gap(4.0);
            if let Some(view) = &g.view_folder {
                let crumb = format!("{folder} / {}", crate::gallery::slash_path(view));
                nav = nav.child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            // The back arrow is a vector caret turned left, not a raw triangle
                            // glyph in the label text (Wave B3a: no raw triangles left in this file).
                            Button::new("Back")
                                .label_with(|font, ink| {
                                    row().gap(4.0).center_y()
                                        .child(icon(&glyphs::CARET_RIGHT, 14.0).color(ink).rotate(std::f32::consts::PI).a11y_hidden())
                                        .child(text("Back".to_string()).font(font).color(ink))
                                })
                                .on_press(|s: &mut App| s.leave_gallery_folder())
                                .build(kit())
                                .key("gallery-folder-back"),
                        )
                        .child(text(crumb).key("gallery-breadcrumb").font(type_::LABEL).color(dim()).grow(1.0).min_w(0.0).truncate()),
                );
            }
            if !folders.is_empty() {
                let mut folder_row = row().w_full().flex_wrap().gap(8.0);
                for folder_path in &folders {
                    let name = folder_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| crate::gallery::slash_path(folder_path));
                    let entered = folder_path.clone();
                    folder_row = folder_row.child(
                        Button::new(name)
                            .on_press(move |s: &mut App| s.enter_gallery_folder(entered.clone()))
                            .build(kit())
                            .key(format!("gallery-folder-{}", crate::gallery::slash_path(folder_path))),
                    );
                }
                nav = nav.child(text("Folders".to_string()).font(type_::LABEL).color(dim())).child(folder_row);
            }
            body = body.child(nav);
        }
    }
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
            let label = g.entry_label(e);
            let key = format!("{scope}thumb-{label}");
            let picture = el()
                .key(key.clone())
                .role("button")
                .label(label.clone())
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
            pick_tile(PIC_W, PIC_H, &key, &label, picked, g.is_favorite(&e.path), picture, move |s: &mut App| s.toggle_fav_picture(path.clone()))
        };
        let groups = g.groups();
        // Inside a sub-folder that only holds deeper folders there is nothing to tile
        // yet: say so instead of leaving an empty gap under the folder buttons.
        let visible = g.entries.iter().filter(|e| g.in_view(e)).count();
        if visible == 0 {
            body = body.child(text("No pictures in this folder yet.".to_string()).font(type_::LABEL).color(dim()));
        } else {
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
            let more = visible.saturating_sub(g.shown().count());
            if more > 0 {
                body = body.child(text(format!("+ {more} older pictures in the folder, newest shown first")).font(type_::LABEL).color(dim()));
            }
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

/// Key handler of the Atelier search box, run before the editor (Rune `on_input_key`):
/// Escape delegates straight to `App::escape_layer`, so the layered order (editing, then
/// popover, then this search, then the drawer) holds even with this field focused —
/// clearing the query here first would jump the queue ahead of a ticket box being written
/// on that a click into this search left open. Anything else is delegated to `print_key`,
/// so Ctrl+P still prints. Typing and Backspace are the editor's own work on the `TextEdit`.
fn theme_search_key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    if matches!(e.key, Key::Escape) {
        return s.escape_layer();
    }
    print_key(s, e, tx)
}

/// The live search field of the Text library: the kit's native `TextInput` over
/// `App::theme_search` (a `TextEdit`), with the search glyph leading, the themed
/// placeholder, and a 36 pt clear cross trailing whenever the query is non-empty.
fn atelier_search_field(s: &App, count: usize) -> El {
    let mut input = TextInput::new(&s.theme_search)
        .label("Search themes")
        .placeholder(format!("Search {count} themes…"))
        .width(None)
        .height(36.0)
        .leading_icon(&glyphs::SEARCH)
        .leading_icon_size(14.0)
        .on_key(theme_search_key)
        .on_edit(|s: &mut App| &mut s.theme_search);
    if !s.theme_search_text().is_empty() {
        // Kit hover/pressed overlays (the repo convention, see top_bar.rs): the press
        // overlay goes through segmented_press_over so press-over-hover lands on c.pressed.
        let clear = row()
            .key("theme-search-clear")
            .role("button")
            .label("Clear search")
            .help("Clear search")
            .focusable(true)
            .size(36.0, 36.0)
            .center()
            .radius(8.0)
            .hover(kit().c.hover)
            .press(segmented_press_over(kit().c.hover, kit().c.pressed))
            .on_press(|s: &mut App| s.clear_theme_search())
            .child(icon(&glyphs::CLOSE, 14.0).color(dim()).a11y_hidden());
        input = input.trailing(clear);
    }
    input.build(kit()).key("theme-search")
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
        // open and its header must not silently mutate collapsed_families. The kit hover/pressed
        // overlays (segmented_press_over convention, top_bar.rs) ride only on the toggleable
        // header: the inert one (role none, below) must not paint as if a press would do anything.
        header = header
            .role("button")
            .hover(kit().c.hover)
            .press(segmented_press_over(kit().c.hover, kit().c.pressed))
            .on_press(move |s: &mut App| s.toggle_family_collapse(family));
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
    let query = s.theme_search_text().trim().to_lowercase();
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
        // Collapse or expand every shown family at once, under the search box. "Shown" is a
        // family this printer (roll or label) draws a header for — Plain has no Family and
        // Favourites are not one either, so neither counts. While searching the list is
        // forced open, so the toggle hides instead of fighting the search.
        if query.is_empty() {
            let shown: Vec<Family> = Family::ALL.into_iter().filter(|f| family_is_shown(&available, *f, target)).collect();
            let all_collapsed = !shown.is_empty() && shown.iter().all(|f| s.collapsed_families.contains(f));
            content = content.child(
                Button::new(if all_collapsed { "Expand all" } else { "Collapse all" })
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut App| {
                        if all_collapsed {
                            s.expand_all_families()
                        } else {
                            s.collapse_all_families()
                        }
                    })
                    .build(kit())
                    .key("atelier-families-toggle-all"),
            );
        }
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

/// The Atelier Library drawer: a 280 pt full-height panel card with a compact mode-specific
/// header and collapse button, and a scrolling body per mode. No duplicate mode tabs live here.
#[allow(dead_code)]
pub(super) fn atelier_library(s: &App) -> El {
    let title = atelier_library_title(s.mode);
    let body = match s.mode {
        Mode::Text => atelier_theme_library(s),
        Mode::Image => atelier_picture_library(s),
        Mode::Codes => super::codes::library_panel(s),
        Mode::Terminal => super::terminal::library_panel(s),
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
                    // Kit hover/pressed overlays (segmented_press_over convention, top_bar.rs).
                    // The glyph is CHEVRON_DOWN turned clockwise to point at the left edge the
                    // drawer folds to (there is no CHEVRON_LEFT glyph; same turn as fold_button).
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
                        .hover(kit().c.hover)
                        .press(segmented_press_over(kit().c.hover, kit().c.pressed))
                        .on_press(|s: &mut App| s.toggle_drawer())
                        .child(icon(&glyphs::CHEVRON_DOWN, 14.0).key("atelier-library-collapse-icon").color(dim()).rotate(std::f32::consts::FRAC_PI_2).a11y_hidden()),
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
    use crate::render::CodeKind;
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
        // Clicks in this scene (drawer, family headers, toggle-all) go through App methods
        // that now persist to the real settings.txt; review mode keeps them in-memory only,
        // so a headless library test never rewrites the user's drawer/family choices.
        app.review_mode = true;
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

    /// Pins the process-global palette for the whole test, under the settings lock the other
    /// palette-pinning tests use (`ui/tests.rs`): `style::pal()` is global, so a parallel test
    /// swapping palettes mid-render races every element and accessibility read below.
    struct PaletteGuard {
        _lock: std::sync::MutexGuard<'static, ()>,
        old: crate::style::PaletteId,
    }

    impl PaletteGuard {
        fn new() -> Self {
            let lock = crate::settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let old = crate::style::palette_id();
            crate::style::set_palette(crate::style::PaletteId::Discount);
            Self { _lock: lock, old }
        }
    }

    impl Drop for PaletteGuard {
        fn drop(&mut self) {
            crate::style::set_palette(self.old);
        }
    }

    /// The accessibility node keyed `key`, searched over the whole dump.
    fn a11y_node<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if v["key"] == key {
            return Some(v);
        }
        v["children"].as_array()?.iter().find_map(|c| a11y_node(c, key))
    }

    /// The first `placeholder` in `v`'s subtree: the native TextInput carries it on its inner
    /// `input` node, so it is read off the `theme-search` subtree, not the whole dump (where a
    /// substring match can hit a node that is still entering, exiting or gone).
    fn subtree_placeholder(v: &serde_json::Value) -> Option<String> {
        if let Some(p) = v["placeholder"].as_str() {
            return Some(p.to_owned());
        }
        v["children"].as_array()?.iter().find_map(subtree_placeholder)
    }

    fn search_placeholder(rt: &rune::Runtime<App>) -> Option<String> {
        let tree = rt.accessibility_json();
        subtree_placeholder(a11y_node(&tree, "theme-search")?)
    }

    /// The placeholder the field should show *now*: the theme count comes from the process-global
    /// custom-theme registry, which a parallel `reload_themes` can change, so it is recomputed at
    /// assert time instead of being snapshotted before the scene is even built.
    fn expected_placeholder() -> String {
        format!("Search {} themes…", render::themes_for(render::Target::Pocket).len())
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
            assert!(has_key(&rt, "atelier-library-collapse-icon"), "{mode:?}: the collapse button is missing its chevron glyph");
            assert!(!has_text(&rt, "◀"), "{mode:?}: a raw triangle glyph crept back into the collapse button");
            click_key(&mut rt, "atelier-library-collapse");
            assert!(!rt.state.drawer_open, "{mode:?}: the collapse button did not toggle the drawer");
            assert!(rt.state.dirty, "{mode:?}: collapsing did not request a redraw");
        }
    }

    #[test]
    fn theme_search_filters_by_name_tagline_family_and_shows_empty_state() {
        let by_name = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = rune::TextEdit::new("RECEIPT");
        });
        assert!(has_key(&by_name, "theme-receipt"), "case-insensitive name search missed Receipt");
        assert!(!has_key(&by_name, "theme-wanted"), "name search left an unrelated theme visible");
        assert!(has_key(&by_name, "theme-search-clear"), "non-empty query has no clear button");

        let by_tagline = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = rune::TextEdit::new("wax seal");
        });
        assert!(has_key(&by_tagline, "theme-parchment"), "tagline search missed Parchment (wax seal)");
        assert!(!has_key(&by_tagline, "theme-receipt"));

        let by_family = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = rune::TextEdit::new("TRAVEL");
        });
        assert!(has_key(&by_family, "theme-boarding"), "family search missed Boarding pass (Travel)");
        assert!(has_key(&by_family, "theme-flight"), "family search missed Flight ticket (Travel)");
        assert!(!has_key(&by_family, "theme-receipt"));

        let empty = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = rune::TextEdit::new("zzzz-no-such-theme");
        });
        assert!(has_key(&empty, "atelier-search-empty"));
        assert!(has_text(&empty, "No matching theme"), "friendly empty state is missing");
        assert!(!has_key(&empty, "theme-receipt"));
        assert!(!has_key(&empty, "fav-theme-receipt"));
    }

    #[test]
    fn theme_search_clear_button_clears_the_query_and_restores_all_themes() {
        let _palette = PaletteGuard::new();
        // A native TextInput paints its placeholder from the field's InputSpec, not from a
        // text element: `ElementInfo.text` is the editor's (empty) content, so `has_text`
        // can never see it. Rune exposes the placeholder on the field's accessibility node
        // instead ("Tests assert on it"), carrying the exact interpolated string — read it
        // off the `theme-search` node, and only after the scene has settled: the a11y walk
        // drops exiting nodes and nodes whose entrance opacity is still ~0, so a read right
        // after `scene`'s 4 frames races the entrance. The expected count is likewise
        // recomputed at assert time (see `expected_placeholder`).
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
        });
        settle(&mut rt);
        assert_eq!(
            search_placeholder(&rt).as_deref(),
            Some(expected_placeholder().as_str()),
            "the search field does not show its placeholder"
        );
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = rune::TextEdit::new("receipt");
        });
        settle(&mut rt);
        let clear = element_with(&rt, "theme-search-clear");
        assert!(clear.rect[2] >= 36.0 && clear.rect[3] >= 36.0, "clear button hit area {:?}", clear.rect);
        click_key(&mut rt, "theme-search-clear");
        assert!(rt.state.theme_search_text().is_empty(), "the clear cross did not empty theme_search");
        assert!(!has_key(&rt, "theme-search-clear"), "the clear cross stayed after clearing the search");
        assert_eq!(
            search_placeholder(&rt).as_deref(),
            Some(expected_placeholder().as_str()),
            "clearing did not bring the placeholder back"
        );
        assert!(has_key(&rt, "theme-receipt") && has_key(&rt, "theme-wanted"), "clearing did not restore all themes");
    }

    #[test]
    fn typing_in_the_native_search_box_filters_and_escape_clears_then_closes_the_drawer() {
        let _palette = PaletteGuard::new();
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
        });
        settle(&mut rt);
        // The native TextInput takes the focus on press, like the preset name field.
        click_key(&mut rt, "theme-search");
        settle(&mut rt);
        rt.key(rune::KeyEvent { key: rune::Key::Text("receipt".to_string()), mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert_eq!(rt.state.theme_search_text(), "receipt", "typing did not edit the TextEdit behind the search box");
        assert!(has_key(&rt, "theme-receipt") && !has_key(&rt, "theme-wanted"), "the typed query did not filter the themes");
        assert!(has_key(&rt, "theme-search-clear"), "a typed query shows no clear cross");

        // Escape on a non-empty search clears it (and only it): themes come back, drawer stays.
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert!(rt.state.theme_search_text().is_empty(), "Escape did not clear the search");
        assert!(rt.state.drawer_open, "the clearing Escape also closed the drawer");
        assert!(has_key(&rt, "theme-wanted"), "clearing the search did not restore every theme");

        // Escape on the now-empty search delegates to print_key/key_shortcut: the drawer closes.
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        assert!(!rt.state.drawer_open, "Escape on an empty search did not delegate to print_key");
    }

    #[test]
    fn ctrl_k_focuses_the_search_selects_its_query_and_typing_replaces_it() {
        // No PaletteGuard: nothing here reads a colour, and pinning the global palette
        // would race the palette-reading tests that run beside this one.
        let mut rt = scene(|s| {
            s.mode = Mode::Codes;
            s.active_popover = Some(crate::app::Popover::Presets);
            s.theme_search = rune::TextEdit::new("receipt");
            s.drawer_open = false;
        });
        // This harness's view is the library alone, so wire the window's real key handler
        // (main.rs) the way the app does: Ctrl+K reaches `key_shortcut` through it.
        rt.on_key = Some(crate::on_key);
        settle(&mut rt);
        rt.key(rune::KeyEvent { key: rune::Key::Command('k'), mods: rune::Mods { cmd: true, ..rune::Mods::default() } });
        settle(&mut rt);
        assert_eq!(rt.state.active_popover, None, "Ctrl+K closed the popover");
        assert_eq!(rt.state.mode, Mode::Text, "Ctrl+K came up on the Text tab");
        assert!(rt.state.drawer_open, "Ctrl+K opened the drawer");
        assert!(rt.state.theme_search.focused, "the search field took focus");
        assert_eq!(
            (rt.state.theme_search.anchor, rt.state.theme_search.focus),
            (0, "receipt".len()),
            "the whole query is selected"
        );
        // The kit field's outer element carries the "theme-search" key; the runtime focus
        // sits on the text input inside it, so match the focused element by path.
        let focused_paths: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.focused)
            .map(|e| e.path)
            .collect();
        assert!(
            focused_paths.iter().any(|p| p.contains("theme-search")),
            "the runtime focused the search field, not just the model flag: {focused_paths:?}"
        );
        // Typing next replaces the selection instead of appending to the old query.
        rt.key(rune::KeyEvent { key: rune::Key::Text("x".to_string()), mods: rune::Mods::default() });
        settle(&mut rt);
        assert_eq!(rt.state.theme_search_text(), "x", "typing replaced the selected query");
    }

    #[test]
    fn escape_with_the_search_focused_stops_editing_before_clearing_the_search() {
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
            s.editing = Some("body");
            s.theme_search = rune::TextEdit::new("receipt");
        });
        settle(&mut rt);
        // The layered-Escape trap: a ticket box is open, then the user clicks into the
        // drawer search. Escape must stop editing first, not clear the search.
        click_key(&mut rt, "theme-search");
        settle(&mut rt);
        assert!(rt.state.theme_search.focused, "the click focused the search field");
        assert_eq!(rt.state.editing, Some("body"), "the ticket box is still open");

        let escape = || rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() };
        rt.key(escape());
        settle(&mut rt);
        assert_eq!(rt.state.editing, None, "first Escape stopped editing");
        assert_eq!(rt.state.theme_search_text(), "receipt", "the search survives the first Escape");
        assert!(rt.state.drawer_open, "the drawer survives the first Escape");

        rt.key(escape());
        settle(&mut rt);
        assert_eq!(rt.state.theme_search_text(), "", "second Escape cleared the search");
        assert!(rt.state.drawer_open, "the drawer survives the second Escape");

        rt.key(escape());
        settle(&mut rt);
        assert!(!rt.state.drawer_open, "third Escape closed the drawer");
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
            s.theme_search = rune::TextEdit::new("receipt");
        });
        assert!(has_key(&searched, "theme-receipt"), "search did not auto-expand the collapsed Shops family");

        // While searching the header is inert: clicking it must not silently mutate collapsed_families.
        let mut searching = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = rune::TextEdit::new("travel");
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
        let panel = rect_of(&rt, "atelier-library");
        assert!((panel[2] - ATELIER_LIBRARY_W).abs() <= 1.0, "library is {} pt wide, expected 280", panel[2]);
        assert!(has_text(&rt, "Code templates"));
        assert!(has_text(&rt, "Pick one to fill the sheet with a ready-made payload."));
        for name in ["Wi-Fi network", "Website URL", "Contact card", "Product barcode", "Inventory tag"] {
            assert!(has_text(&rt, name), "code template {name:?} is missing");
        }
        for key in ["code-template-wifi", "code-template-url", "code-template-contact", "code-template-product", "code-template-inventory"] {
            assert!(has_key(&rt, key), "code template key {key} is missing");
        }
        assert!(has_text_containing(&rt, "Format hint"), "the format hint card is missing");
        // Delegated to codes::library_panel: a template click fills kind and payload, and the
        // hint follows the chosen kind. The same clicks are covered directly in codes.rs.
        click_key(&mut rt, "code-template-product");
        assert_eq!(rt.state.code_opts.kind, CodeKind::Ean13);
        assert_eq!(rt.state.code_text.display().0, "3017620422003");
        assert!(has_text_containing(&rt, "12 or 13 digits"), "the EAN-13 hint is missing after picking the product template");
        click_key(&mut rt, "code-template-wifi");
        assert_eq!(rt.state.code_opts.kind, CodeKind::Qr);
        assert_eq!(rt.state.code_text.display().0, "WIFI:T:WPA;S:MyNetwork;P:password;;");
    }

    #[test]
    fn terminal_sidebar_renders_and_updates_terminal_controls() {
        let mut rt = scene(|s| {
            s.mode = Mode::Terminal;
        });
        let panel = rect_of(&rt, "atelier-library");
        assert!((panel[2] - ATELIER_LIBRARY_W).abs() <= 1.0, "library is {} pt wide, expected 280", panel[2]);
        assert!(has_text(&rt, "CLI & MCP"), "the drawer header title is missing");
        assert!(has_text(&rt, "CLI quick commands"));
        assert!(has_text_containing(&rt, "Keep the app open and connected"), "the CLI intro line is missing");
        assert!(has_text_containing(&rt, "git log --oneline -5"), "the git quick command is missing");
        assert!(has_text_containing(&rt, "cargo build"), "the build quick command is missing");
        for key in ["term-copy-dir", "term-copy-git", "term-copy-build"] {
            assert!(has_key(&rt, key), "quick command copy key {key} is missing");
        }
        assert!(has_text(&rt, "AI Assistant (MCP)"));
        let listening = crate::mcp_http::LISTENING.load(std::sync::atomic::Ordering::Relaxed);
        let state = if listening { "Listening" } else { "Port busy: pick another" };
        assert!(has_text(&rt, state), "the real MCP status badge is missing: {state}");
        assert!(has_key(&rt, "mcp-status"));
        assert!(has_key(&rt, "mcp-port-input"));
        assert!(has_key(&rt, "mcp-apply-port"));
        assert!(has_text(&rt, "Port"));
        assert!(has_text(&rt, "Apply"));
        for (label, key) in [
            ("Copy URL", "mcp-copy-url"),
            ("Copy Claude cmd", "mcp-copy-cmd"),
            ("Copy JSON", "mcp-copy-json"),
            ("Copy stdio command", "mcp-copy-stdio-cmd"),
            ("Copy stdio JSON", "mcp-copy-stdio-json"),
        ] {
            assert!(has_text(&rt, label), "MCP copy button {label:?} is missing");
            assert!(has_key(&rt, key), "MCP copy key {key} is missing");
        }
        assert!(has_text_containing(&rt, "take the JSON"), "the stdio helper note is missing");
        // Delegated to terminal::library_panel: one copy click copies for real and says so.
        // The full copy/fit behaviour is covered directly in terminal.rs.
        click_key(&mut rt, "mcp-copy-url");
        assert!(rt.state.status.contains("copied"), "Copy URL set the status: {}", rt.state.status);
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

    #[test]
    fn clicking_a_gallery_sub_folder_browses_it_and_back_returns() {
        let dir = std::path::PathBuf::from("pictures");
        let mut rt = scene(|s| {
            s.mode = Mode::Image;
            s.gallery.dir = Some(dir.clone());
            let now = std::time::SystemTime::now();
            let at = |rel: &str| crate::gallery::Entry {
                path: dir.join(rel),
                name: std::path::Path::new(rel).file_name().unwrap().to_string_lossy().into_owned(),
                size: 1,
                modified: now,
            };
            s.gallery.entries = vec![at("holidays/cat.png"), at("holidays/bird.png"), at("root.png")];
        });
        assert!(rt.state.gallery.view_folder.is_none(), "the whole root is shown first");
        assert!(has_key(&rt, "gallery-folder-holidays"), "the sub-folder button is missing");
        assert!(has_key(&rt, "thumb-holidays/cat.png"), "the nested tile is missing in the whole-root view");
        assert!(has_text(&rt, "holidays/cat.png"), "the nested tile label is missing");
        assert!(has_key(&rt, "thumb-root.png"), "the root tile is missing in the whole-root view");

        click_key(&mut rt, "gallery-folder-holidays");
        assert_eq!(rt.state.gallery.view_folder.as_deref(), Some(std::path::Path::new("holidays")), "clicking the folder enters it");
        assert!(has_key(&rt, "gallery-folder-back"), "the back button is missing inside the folder");
        assert!(has_key(&rt, "gallery-breadcrumb"), "the breadcrumb is missing inside the folder");
        assert!(has_key(&rt, "thumb-holidays/cat.png"), "the folder's picture is missing inside it");
        assert!(!has_key(&rt, "thumb-root.png"), "the root picture is shown inside the sub-folder view");

        click_key(&mut rt, "thumb-holidays/cat.png");
        assert_eq!(rt.state.gallery.selected.as_deref(), Some(dir.join("holidays/cat.png").as_path()), "clicking the nested tile picks its full path");

        click_key(&mut rt, "gallery-folder-back");
        assert!(rt.state.gallery.view_folder.is_none(), "back returns to the whole root");
        assert!(has_key(&rt, "thumb-root.png"), "the root picture is back in the whole-root view");
    }

    #[test]
    fn families_toggle_all_collapses_and_expands_shown_families() {
        let mut rt = scene(|s| {
            s.mode = Mode::Text;
        });
        settle(&mut rt);
        assert!(has_key(&rt, "atelier-families-toggle-all"), "toggle-all is missing with an empty search");
        assert!(has_text(&rt, "Collapse all"), "open families should offer Collapse all");
        assert!(!has_text(&rt, "Expand all"), "open families should not offer Expand all");
        assert!(has_key(&rt, "theme-receipt"), "Shops tiles should start visible");
        let panel = rect_of(&rt, "atelier-library");
        let toggle = rect_of(&rt, "atelier-families-toggle-all");
        assert!(
            toggle[0] >= panel[0] && toggle[0] + toggle[2] <= panel[0] + panel[2] + 1.0,
            "toggle-all rect {toggle:?} escapes the {} pt library {panel:?}",
            ATELIER_LIBRARY_W
        );

        click_key(&mut rt, "atelier-families-toggle-all");
        assert_eq!(rt.state.collapsed_families.len(), Family::ALL.len(), "collapse-all folds every family in the App set");
        for theme in render::themes_for(render::Target::Pocket) {
            if theme.family().is_some() {
                assert!(!has_key(&rt, &format!("theme-{}", theme.id())), "collapsed family still draws {}", theme.id());
            }
        }
        for family in Family::ALL {
            if family_is_shown(&render::themes_for(render::Target::Pocket), family, render::Target::Pocket) {
                assert!(has_key(&rt, &format!("atelier-family-header-{}", family_slug(family))), "collapsed {} header vanished", family.label());
            }
        }
        assert!(has_text(&rt, "Expand all"), "every shown family folded should offer Expand all");
        assert!(!has_text(&rt, "Collapse all"), "every shown family folded should not offer Collapse all");

        click_key(&mut rt, "atelier-families-toggle-all");
        assert!(rt.state.collapsed_families.is_empty(), "expand-all did not unfold every family");
        assert!(has_key(&rt, "theme-receipt"), "expanded Shops tiles did not return");
        assert!(has_key(&rt, "theme-boarding"), "expanded Travel tiles did not return");
        assert!(has_text(&rt, "Collapse all"), "expanded families should offer Collapse all again");

        // One family open is enough for the Collapse all label (Plain and Favourites never count).
        let mut partial = scene(|s| {
            s.mode = Mode::Text;
            s.collapsed_families.insert(Family::Shop);
        });
        settle(&mut partial);
        assert!(has_text(&partial, "Collapse all"), "one open shown family should still offer Collapse all");
        assert!(!has_text(&partial, "Expand all"), "one open shown family should not offer Expand all");

        // While searching, the toggle is gone (the list is forced open then).
        let searching = scene(|s| {
            s.mode = Mode::Text;
            s.theme_search = rune::TextEdit::new("receipt");
        });
        assert!(!has_key(&searching, "atelier-families-toggle-all"), "toggle-all shows while a search query is active");

        // On the label printer only the Labels family is shown: folding follows that family
        // alone, and the unshown families' absence does not skew the label.
        let mut label_rt = scene(|s| {
            s.mode = Mode::Text;
            s.preferred_kind = Some(crate::protocol::Kind::Label);
        });
        settle(&mut label_rt);
        assert!(has_key(&label_rt, "atelier-families-toggle-all"), "toggle-all is missing on the label library");
        assert!(has_text(&label_rt, "Collapse all"), "the open label family should offer Collapse all");
        assert!(has_key(&label_rt, "theme-label-address"), "label tiles should start visible");
        assert!(has_key(&label_rt, "atelier-family-header-labels"), "the Labels header is missing on the label printer");
        assert!(!has_key(&label_rt, "atelier-family-header-shops"), "the Shops header shows on the label printer");

        click_key(&mut label_rt, "atelier-families-toggle-all");
        assert!(label_rt.state.collapsed_families.contains(&Family::Labels), "collapse-all did not fold Labels");
        let any_label_tile = label_rt
            .elements()
            .into_iter()
            .any(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("theme-label")));
        assert!(!any_label_tile, "a label tile stayed visible in the folded family");
        assert!(has_key(&label_rt, "atelier-family-header-labels"), "the folded Labels header vanished");
        assert!(has_text(&label_rt, "Expand all"), "the folded shown family should offer Expand all on the label library");

        click_key(&mut label_rt, "atelier-families-toggle-all");
        assert!(label_rt.state.collapsed_families.is_empty(), "expand-all did not unfold Labels");
        assert!(has_key(&label_rt, "theme-label-address"), "expanded label tiles did not return");
    }
}
