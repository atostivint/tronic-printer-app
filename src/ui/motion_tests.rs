//! Motion-gate regression cells (#500): the real Atelier `view` driven headless, frame by
//! frame on Rune's virtual clock, through the core flows a person feels — popovers opening
//! and closing, the library drawer folding, mode switches, wheel-scrolling a picker and
//! resting offline. `rune::motion_gate` records every element's presented rect, opacity and
//! paint per frame; `gate_rows` then fails on what a person would see go wrong (a pop, a
//! jump, a scroll that rebuilds the view, a run that never settles).
//!
//! The clock is virtual (60 Hz here): it proves the frame sequence, not real Windows VSync
//! timing or a `WM_MOVE` window drag, which no headless run can see.
//!
//! Intentional design cuts (a panel that mounts at once, by design) belong in `ALLOW` below,
//! scoped to the exact kind, element and cell with a `.max(n)` cap — never a wildcard row.

use super::*;

use rune::motion_gate::{self, AllowRow, Job, Recording, Run};

use crate::app::{App, Mode, Popover};
use crate::render;

/// Findings that are the design, not a bug. Every row is a `text-swap`: a label whose words
/// change whole in one frame because its copy is state-driven (status lines, mode titles,
/// per-mode hints, the library toggle's label) — there is no rolling-text transition on
/// those lines by design. Each row names the exact element and cell and caps its count, so
/// a second, unplanned swap on the same line fails the gate instead of passing silently.
const ALLOW: &[AllowRow] = &[
    AllowRow::new("text-swap", "atelier-bar-left/brand", "popover/printers-open-close", "the brand line swaps whole to the review-mode status when the offline pill asks for a scan in review mode; status lines change whole by design").max(1),
    AllowRow::new("text-swap", "stage-group", "popover/printers-open-close", "TK's line swaps whole to the review-mode Bluetooth line on the same refused scan; speech lines change whole by design").max(1),
    AllowRow::new("text-swap", "toolbar-library-toggle", "library/toggle-open-close", "the toggle label follows the drawer state (Themes / Hide library) and swaps whole on each tap").max(2),
    AllowRow::new("text-swap", "toolbar-library-toggle", "mode/switch-tabs", "the closed-library toggle names the mode it would show and swaps whole on each tab tap").max(3),
    AllowRow::new("text-swap", "canvas-header", "mode/switch-tabs", "the stage title is the mode or theme name and swaps whole on each tab tap").max(3),
    AllowRow::new("text-swap", "stage-group", "mode/switch-tabs", "TK's hint line is per-mode copy and swaps whole on each tab tap").max(3),
];

/// Virtual frames per second, and the settle window after each action. Short on purpose:
/// six cells at 0.5-0.6 s each still record several hundred frames in well under a second
/// of wall time per cell.
const HZ: f64 = 60.0;
const SETTLE: f64 = 0.6;

/// Build the real headless `Runtime<App>` the other UI tests use (`picked_scene` in
/// `tests.rs`), then wrap it in a recording `Run` and step one settled start frame, so the
/// first action is measured against a scene that has stopped moving.
fn recorded(setup: fn(&mut App)) -> Run<App> {
    let mut app = App::default();
    // Clean UI state, independent of the restored settings (the setup may reopen the drawer).
    app.drawer_open = false;
    app.collapsed_families.clear();
    // Review mode keeps every persisting click (drawer, popover) in memory, so the real
    // `settings.txt` is never written by these cells; fx off keeps the ambient layer and
    // the ghost clock still, so a cell measures only the motion it drives.
    app.review_mode = true;
    app.fx_on = false;
    // Headless frames never wake a shell; a no-op waker lets `refresh` make a preview.
    let waker: rune::Waker = std::sync::Arc::new(|| {});
    app.images = Some(rune::ImageCache::new(waker));
    setup(&mut app);
    let rt = rune::Runtime::new(app, view, (1140.0, 940.0), rune::Env::new(false, 1.0));
    let mut r = Run::new(rt, HZ);
    r.idle(0.5);
    r.step();
    r
}

/// One real tap on the element keyed `key` (its centre, as a finger would land), recorded
/// as an input on the frame it lands.
fn tap(r: &mut Run<App>, what: &str, key: &str) {
    r.act(what, |rt| Run::tap(rt, key));
}

/// One Escape press, recorded as an input on the frame it lands.
fn escape(r: &mut Run<App>) {
    r.act("escape", |rt| {
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() })
    });
}

fn scene_text(s: &mut App) {
    s.drawer_open = false;
}

fn scene_fonts(s: &mut App) {
    // The font trigger (and its popover) live only on a plain sheet.
    s.drawer_open = false;
    s.set_theme(render::Theme::Plain);
}

/// The Printers popover opens from the top-bar pill and goes away on Escape.
fn printers_open_close() -> Recording {
    let mut r = recorded(scene_text);
    tap(&mut r, "tap top-printer-pill", "top-printer-pill");
    r.play(SETTLE);
    assert_eq!(r.rt.state.active_popover, Some(Popover::Printers), "the pill did not open Printers");
    escape(&mut r);
    r.play(SETTLE);
    assert_eq!(r.rt.state.active_popover, None, "Escape did not close Printers");
    r.quiet();
    r.rec
}

/// The Fonts popover opens from its toolbar trigger and goes away on Escape.
fn fonts_open_close() -> Recording {
    let mut r = recorded(scene_fonts);
    tap(&mut r, "tap toolbar-font-trigger", "toolbar-font-trigger");
    r.play(SETTLE);
    assert_eq!(r.rt.state.active_popover, Some(Popover::Fonts), "the trigger did not open Fonts");
    escape(&mut r);
    r.play(SETTLE);
    assert_eq!(r.rt.state.active_popover, None, "Escape did not close Fonts");
    r.quiet();
    r.rec
}

/// The library toggle folds the drawer open and shut again.
fn library_toggle_open_close() -> Recording {
    let mut r = recorded(scene_text);
    tap(&mut r, "tap toolbar-library-toggle", "toolbar-library-toggle");
    r.play(SETTLE);
    assert!(r.rt.state.drawer_open, "the toggle did not open the library");
    tap(&mut r, "tap toolbar-library-toggle again", "toolbar-library-toggle");
    r.play(SETTLE);
    assert!(!r.rt.state.drawer_open, "the second tap did not shut the library");
    r.quiet();
    r.rec
}

/// Switching modes walks Text -> Image -> Codes -> Text through the top-bar tabs.
fn mode_switch_tabs() -> Recording {
    let mut r = recorded(scene_text);
    for (label, mode) in [("Image", Mode::Image), ("Codes", Mode::Codes), ("Text", Mode::Text)] {
        tap(&mut r, "tap atelier-tab", &format!("atelier-tab-{label}"));
        r.play(0.5);
        assert_eq!(r.rt.state.mode, mode, "the {label} tab did not switch the mode");
    }
    r.quiet();
    r.rec
}

fn scene_picker(s: &mut App) {
    s.drawer_open = false;
    s.set_theme(render::Theme::Receipt);
    s.text = rune::TextEdit::new("");
    s.active_popover = Some(Popover::Pictograms);
    s.refresh();
}

/// Wheel-scrolling inside the pictogram picker must move the scroll viewport only: a
/// `scroll-commit` finding is the whole view rebuilding mid-gesture, and must stay zero.
fn pictograms_wheel() -> Recording {
    let mut r = recorded(scene_picker);
    assert_eq!(r.rt.state.active_popover, Some(Popover::Pictograms), "the picker is not open");
    // The block keyed `toolbar-icons-scroll` holds the placed strip and the grid viewport
    // (`toolbar-icons-grid-scroll`); the wheel lands at the grid's centre, inside the block.
    assert!(r.rt.find("toolbar-icons-scroll").is_some(), "no toolbar-icons-scroll block");
    let (x, y) = r.rt.find("toolbar-icons-grid-scroll").expect("no pictogram grid to scroll");
    // Enough wheel frames for scroll-commit to be able to fire at all (it needs
    // 6 or more of a scroll), plus a movement assert so a wheel that misses the
    // viewport cannot pass silently.
    let first = render::svg::ICONS[0].0;
    let before = r.rt.find(&format!("toolbar-pictogram-{first}")).map(|p| p.1);
    for _ in 0..24 {
        r.act("wheel pictograms", |rt| rt.wheel(x, y, -12.0));
    }
    r.play(0.5);
    let after = r.rt.find(&format!("toolbar-pictogram-{first}")).map(|p| p.1);
    assert!(before.zip(after).is_some_and(|(b, a)| (b - a).abs() > 61.0),
        "the wheel never scrolled the grid: {before:?} -> {after:?}");
    let rebuilds: Vec<String> = motion_gate::check(&r.rec)
        .into_iter()
        .filter(|f| f.kind == "scroll-commit")
        .map(|f| f.to_string())
        .collect();
    assert!(rebuilds.is_empty(), "wheel-scrolling rebuilt the view: {rebuilds:?}");
    r.rec
}

/// A settled offline Text scene with effects off must simply rest: no frame asked for
/// after the motion ended, nothing still changing half a second later.
fn offline_rest() -> Recording {
    let mut r = recorded(scene_text);
    assert_eq!(r.rt.state.mode, Mode::Text, "the idle cell is not on Text");
    assert!(matches!(r.rt.state.link, crate::app::Link::Offline), "the idle cell is not offline");
    assert!(!r.rt.state.fx_on, "the idle cell has effects on");
    r.quiet();
    // A 0.5 s tail could never fire either check below: at 60 Hz wakes-after-end only
    // reads frames 1.0 s after quiet, and never-settles only reads the last 0.5 s once
    // the run is 0.5 s past the last input. 1.5 s of virtual frames is free on this clock.
    r.play(1.5);
    let restless: Vec<String> = motion_gate::check(&r.rec)
        .into_iter()
        .filter(|f| ["wakes-after-end", "never-settles"].contains(&f.kind))
        .map(|f| f.to_string())
        .collect();
    assert!(restless.is_empty(), "the settled offline scene did not rest: {restless:?}");
    r.rec
}

#[test]
fn atelier_motion_gate() {
    motion_gate::gate_rows(
        vec![
            ("popover/printers-open-close".into(), Box::new(printers_open_close) as Job),
            ("popover/fonts-open-close".into(), Box::new(fonts_open_close) as Job),
            ("library/toggle-open-close".into(), Box::new(library_toggle_open_close) as Job),
            ("mode/switch-tabs".into(), Box::new(mode_switch_tabs) as Job),
            ("scroll/pictograms-wheel".into(), Box::new(pictograms_wheel) as Job),
            ("idle/offline-rest".into(), Box::new(offline_rest) as Job),
        ],
        ALLOW,
    );
}