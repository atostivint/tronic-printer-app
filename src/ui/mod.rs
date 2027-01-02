//! The window (Atelier): the Atelier top bar, the contextual editor toolbar, then a body row
//! holding the optional library drawer and the stage (the printer and its ticket). The active
//! popover rides above the scene and TK, below the picture being dragged.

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

pub(crate) use common::*;
pub(crate) use ghost::*;
pub(crate) use library::*;
pub(crate) use popovers::*;
pub(crate) use stage::*;
pub(crate) use toolbar::*;
pub(crate) use top_bar::*;
pub(crate) use write::*;

use rune::{Cx, El, Tx, col, row, text};
use crate::app::{App, Popover};
use crate::fx;
use crate::style;
use crate::version;

/// Escape puts one layer away (`App::escape_layer`: editing, then popover, then search,
/// then drawer — one per press). Attached with `El::on_key` to the window body and to the
/// popover layer itself, so it runs while a control in the scene or inside the popover has
/// focus — before the window's own key handler, the same pattern the text fields use with
/// `print_key`. Delegating to the shared helper is what keeps the layered order ahead of
/// the popover dismissal popover-only Escape had here. Keys typed into a focused text
/// field stay that field's.
fn escape_layer_key(s: &mut App, e: &rune::KeyEvent, _: &mut Tx) -> bool {
    matches!(e.key, rune::Key::Escape) && s.escape_layer()
}

/// The active popover in its click-outside backdrop, or nothing when none is open. Toolbar
/// popovers return their anchored panel alone, so this one backdrop is the single scrim above
/// the scene for every kind.
fn active_popover_layer(s: &App) -> Option<El> {
    let panel = match s.active_popover? {
        Popover::Printers => printers_popover(s),
        Popover::App => app_settings_popover(s),
        _ => toolbar_popover(s)?,
    };
    Some(popover_backdrop(panel).on_key(escape_layer_key))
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
    // The Atelier stack: top bar, an optional update banner, the editor toolbar, then the body
    // row — the library drawer when it is open, and the stage taking whatever width is left.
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
    body = body.child(atelier_top_bar(s));
    if let Some(update) = &s.update {
        body = body.child(update_banner(update));
    }
    body = body.child(editor_toolbar(s));
    let mut middle = row().w_full().grow(1.0).min_h(0.0).gap(12.0);
    // The library only stands while the drawer is open; shut, the stage takes the whole row.
    // The paper builder makes the one action dock inside the stage (key 'stage-footer').
    if s.drawer_open {
        middle = middle.child(atelier_library(s));
    }
    let (stage, tk) = paper(s, drop_h, stage_w, gaze, tk_room);
    middle = middle.child(stage);
    body = body
        .child(middle)
        // Pictures dropped on the window from another app: shown here, ready to print.
        .on_drop_files(|s: &mut App, files, _| s.drop_files(files))
        .on_pointer_move(|s: &mut App, p| s.pointer_at = Some((p.x, p.y)))
        // Escape puts one layer away (see escape_layer_key).
        .on_key(escape_layer_key);
    // TK over the whole room below the top bar — over the panels and the stage alike, so his
    // layer is added after the scene; the picture being dragged rides above him, as ever.
    if let Some(tk) = tk {
        body = body.child(tk);
    }
    // The open popover rides above the scene and TK, but below the picture being dragged.
    if let Some(layer) = active_popover_layer(s) {
        body = body.child(layer);
    }
    if let Some(ghost) = drag_ghost(s) {
        body = body.child(ghost);
    }
    // Which build this is, bottom-right over the background and clear of the ticket. Pinned (not
    // laid out in the column), so resizing the window does not move it, and plain text with no
    // press handler, so clicks go through to whatever is under it.
    body = body.child(
        text(version::short())
            .key("version-stamp")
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
#[cfg(test)]
mod interaction_tests;
