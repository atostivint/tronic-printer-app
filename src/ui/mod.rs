//! The window: a top bar, the stage (the printer and its ticket), and the gallery — a panel of
//! themes when it is open, a slim rail of modes down the left edge when it is shut.

mod codes;
mod common;
mod ghost;
mod library;
mod popovers;
mod stage;
mod terminal;
mod toolbar;
mod top_bar;
mod write;

pub(crate) use codes::*;
pub(crate) use common::*;
pub(crate) use ghost::*;
pub(crate) use library::*;
pub(crate) use popovers::*;
pub(crate) use stage::*;
pub(crate) use terminal::*;
pub(crate) use toolbar::*;
pub(crate) use top_bar::*;
pub(crate) use write::*;

use rune::{Cx, El, col, row, text};
use rune_kit::Switch;
use crate::app::{App, RightSection};
use crate::fx;
use crate::style::{self, ink};
use crate::version;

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
