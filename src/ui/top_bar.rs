//! The top bar: the brand, the update banner and the gallery's four mode tabs.

use rune::tok::{motion, type_};
use rune::{Color, El, col, el, row, text};
use rune_kit::{Button, ButtonVariant};
use crate::app::{App, Link, Mode};
use crate::style::{self, coral, dim, mint, panel, pink};
use crate::update::{self, Update};

use super::{TABS_W, kit};

/// "Version 0.2.0 is out": open the release page to get the installer, or dismiss.
pub(crate) fn update_banner(update: &Update) -> El {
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
pub(crate) const BRAND_MIN: f32 = 300.0;

/// The mark and the wordmark, with what the printer is doing under it.
pub(crate) fn brand(s: &App) -> El {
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

/// One tab. The lit pill is drawn separately and slides between tabs, so this only colours text.
pub(crate) fn tab(label: &'static str, selected: bool, mode: Mode) -> El {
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

pub(crate) fn tabs(s: &App) -> El {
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
pub(crate) fn top_bar(s: &App, _drop_h: Option<f32>, _stage_w: Option<f32>) -> El {
    row()
        .key("top-bar")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(brand(s))
}
