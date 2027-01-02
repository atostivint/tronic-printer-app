use super::*;

use crate::app::{App, Mode, Popover};
use crate::render;
use rune::{Cx, El, Env, Runtime};
use std::path::PathBuf;
use std::sync::Arc;

const DT: f64 = 1.0 / 60.0;
const WINDOW: (f32, f32) = (1180.0, 940.0);

/// Build the real app tree without a window, Bluetooth worker or settings write.
fn runtime(setup: impl FnOnce(&mut App)) -> Runtime<App> {
    let mut app = App::default();
    app.review_mode = true;
    app.drawer_open = false;
    app.collapsed_families.clear();
    app.fx_on = false;
    let waker: rune::Waker = Arc::new(|| {});
    app.images = Some(rune::ImageCache::new(waker));
    setup(&mut app);
    let mut rt = Runtime::new(app, view, WINDOW, Env::new(false, 1.0));
    for _ in 0..3 {
        rt.invalidate();
        rt.frame(DT);
    }
    rt
}

fn frames<S: 'static>(rt: &mut Runtime<S>, count: usize) {
    for _ in 0..count {
        rt.frame(DT);
    }
}

/// Drive realistic (~120 pt) wheel events at the given point through the event path until
/// the element keyed 'key' stops moving - the scroll stop. Returns how many events actually
/// moved it, so a test can prove progress was cumulative rather than one huge clamped delta.
fn wheel_until_stop<S: 'static>(rt: &mut Runtime<S>, at: (f32, f32), dy: f32, key: &str) -> usize {
    let mut prev_y = rect_of(rt, key)[1];
    let mut moved = 0;
    for _ in 0..120 {
        rt.wheel_xy(at.0, at.1, 0.0, dy);
        frames(rt, 2);
        let y = rect_of(rt, key)[1];
        if (y - prev_y).abs() <= 1.0 {
            break;
        }
        moved += 1;
        prev_y = y;
    }
    moved
}

fn rect_of<S: 'static>(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no live element keyed {key}"))
        .rect
}

fn center_of<S: 'static>(rt: &Runtime<S>, key: &str) -> (f32, f32) {
    let r = rect_of(rt, key);
    (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
}

fn click_at<S: 'static>(rt: &mut Runtime<S>, at: (f32, f32)) {
    rt.pointer_down(at.0, at.1);
    rt.frame(DT);
    rt.pointer_up(at.0, at.1);
    rt.frame(DT);
}

/// Rectangles are x, y, w, h. Scrolled content can have a negative origin; the
/// invariant here is finite coordinates and non-negative sizes, including clips.
fn assert_finite_rects<S: 'static>(rt: &Runtime<S>, context: &str) {
    let elements = rt.elements();
    assert!(!elements.is_empty(), "{context}: the headless tree is empty");
    for e in elements {
        for (kind, r) in [("rect", e.rect), ("visible", e.visible)] {
            assert!(r.iter().all(|v| v.is_finite()), "{context}: non-finite {kind} {:?} for {:?}", r, e.key);
            assert!(r[2] >= 0.0 && r[3] >= 0.0, "{context}: negative {kind} size {:?} for {:?}", r, e.key);
        }
    }
}

fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    const TOLERANCE: f32 = 0.5;
    a[0] < b[0] + b[2] - TOLERANCE
        && b[0] < a[0] + a[2] - TOLERANCE
        && a[1] < b[1] + b[3] - TOLERANCE
        && b[1] < a[1] + a[3] - TOLERANCE
}

fn picker_scene(s: &mut App) {
    s.mode = Mode::Text;
    s.drawer_open = false;
    s.set_theme(render::Theme::Receipt);
    s.text = rune::TextEdit::new("");
    s.active_popover = Some(Popover::Pictograms);
    s.refresh();
}

fn library_scene(s: &mut App) {
    s.mode = Mode::Text;
    s.active_popover = None;
    s.set_theme(render::Theme::Plain);
    s.text = rune::TextEdit::new("Hello");
    s.drawer_open = true;
    s.collapsed_families.clear();
    s.refresh();
}

fn library_picker_scene(s: &mut App) {
    picker_scene(s);
    s.drawer_open = true;
    s.collapsed_families.clear();
    s.refresh();
}

fn family_rects<S: 'static>(rt: &Runtime<S>) -> Vec<(String, [f32; 4], [f32; 4])> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("atelier-family-header-")))
        .map(|e| (e.key.unwrap(), e.rect, e.visible))
        .collect()
}

#[test]
fn wheel_reveals_the_last_pictogram_and_a_real_click_places_it() {
    let mut rt = runtime(picker_scene);
    let outer = rect_of(&rt, "toolbar-icons-scroll");
    let viewport = rect_of(&rt, "toolbar-icons-grid-scroll");
    assert!(outer[0] <= viewport[0] && outer[1] <= viewport[1]
        && outer[0] + outer[2] >= viewport[0] + viewport[2]
        && outer[1] + outer[3] >= viewport[1] + viewport[3],
        "the named block does not contain its grid viewport: {outer:?} {viewport:?}");

    let name = render::svg::ICONS.last().expect("the vendored icon list is empty").0;
    let key = format!("toolbar-pictogram-{name}");
    let before = rect_of(&rt, &key);
    assert!(before[1] >= viewport[1] + viewport[3] - 1.0,
        "the last chip is not initially below the viewport: {before:?} vs {viewport:?}");

    // The outer key names the 150 pt block; the inner grid is the actual scroll viewport.
    let at = (viewport[0] + viewport[2] * 0.5, viewport[1] + viewport[3] * 0.5);
    // Realistic repeated deltas, not one huge clamp: progress must be cumulative
    // until the grid's bottom stop, and a reverse delta must travel cleanly back.
    // 40 pt deltas here: this small grid's whole travel is only a few 120 pt notches,
    // too coarse to prove cumulative progress step by step.
    let moved = wheel_until_stop(&mut rt, at, -40.0, &key);
    assert!(moved >= 3, "only {moved} realistic wheel events moved the last chip; expected cumulative progress");
    let stopped_y = rect_of(&rt, &key)[1];
    rt.wheel_xy(at.0, at.1, 0.0, 40.0);
    frames(&mut rt, 2);
    let reversed_y = rect_of(&rt, &key)[1];
    assert!(reversed_y > stopped_y + 1.0, "reverse wheel did not move the chip back down: {stopped_y} -> {reversed_y}");
    let again = wheel_until_stop(&mut rt, at, -40.0, &key);
    assert!(again >= 1, "re-scrolling to the stop moved nothing");

    let viewport_after = rect_of(&rt, "toolbar-icons-grid-scroll");
    let after = rect_of(&rt, &key);
    assert!(after[1] < before[1] - 1.0, "the wheel did not move the last chip upward: {before:?} -> {after:?}");
    // The keyed target is the 36 pt hit overlay around a 30 pt visual chip.
    // The brief requires its real click centre inside the clipped viewport.
    let centre = (after[0] + after[2] * 0.5, after[1] + after[3] * 0.5);
    assert!(centre.0 >= viewport_after[0] && centre.0 <= viewport_after[0] + viewport_after[2]
        && centre.1 >= viewport_after[1] && centre.1 <= viewport_after[1] + viewport_after[3],
        "the last chip centre is outside the scrolled viewport: {after:?} vs {viewport_after:?}");
    assert!(after[1] < viewport_after[1] + viewport_after[3]
        && after[1] + after[3] > viewport_after[1],
        "the last chip no longer intersects the scrolled viewport: {after:?} vs {viewport_after:?}");
    let picked = rt.element_at(centre.0, centre.1).expect("no pickable element at the scrolled chip centre");
    assert_eq!(picked.key(), Some(key.as_str()), "the scrolled chip centre picks {:?}, not {key}", picked.key());
    click_at(&mut rt, centre);
    assert_eq!(rt.state.placements.len(), 1, "the real click did not add exactly one pictogram");
    assert_eq!(rt.state.placements[0].name, name, "the click added the wrong pictogram");
}

#[test]
fn library_wheel_moves_lower_families_without_clip_or_toolbar_overlap() {
    let mut rt = runtime(library_scene);
    let before = family_rects(&rt);
    assert!(before.len() >= 2, "the Text library exposed too few family headers: {before:?}");
    let target = before.iter().max_by(|a, b| a.1[1].total_cmp(&b.1[1])).unwrap().0.clone();
    let before_y = before.iter().find(|(key, _, _)| key == &target).unwrap().1[1];
    let scroll = rect_of(&rt, "atelier-library-scroll");
    let at = (scroll[0] + scroll[2] * 0.5, scroll[1] + scroll[3] * 0.5);

    // Through the event path (wheel_xy), with realistic repeated deltas: progress
    // must be cumulative until the library's bottom stop, then reverse cleanly.
    let moved = wheel_until_stop(&mut rt, at, -120.0, &target);
    assert!(moved >= 3, "only {moved} realistic wheel events moved {target}; expected cumulative progress");
    assert_finite_rects(&rt, "library wheel");
    let stopped_y = rect_of(&rt, &target)[1];
    rt.wheel_xy(at.0, at.1, 0.0, 120.0);
    frames(&mut rt, 2);
    assert!(rect_of(&rt, &target)[1] > stopped_y + 1.0, "reverse wheel did not move {target} back down");
    let again = wheel_until_stop(&mut rt, at, -120.0, &target);
    assert!(again >= 1, "re-scrolling the library to its stop moved nothing");

    let after = family_rects(&rt);
    let after_y = after.iter().find(|(key, _, _)| key == &target)
        .unwrap_or_else(|| panic!("the lower family {target} disappeared after scrolling")).1[1];
    assert!(after_y < before_y - 1.0, "{target} did not move upward: {before_y} -> {after_y}");
    let moved = before.iter().filter(|(key, r, _)| {
        after.iter().any(|(after_key, after_r, _)| after_key == key && after_r[1] < r[1] - 1.0)
    }).count();
    assert!(moved >= 2, "only {moved} family headers moved after the wheel");

    // Use the clipped visible rect for overlap: offscreen scroll content may have a
    // negative layout origin without painting over the bars.
    let top = rect_of(&rt, "top-bar");
    let editor = rect_of(&rt, "editor-toolbar");
    for (key, _, visible) in after {
        if visible[2] > 0.0 && visible[3] > 0.0 {
            assert!(!overlaps(visible, top), "{key} paints over top-bar: {visible:?} vs {top:?}");
            assert!(!overlaps(visible, editor), "{key} paints over editor-toolbar: {visible:?} vs {editor:?}");
        }
    }
}

#[test]
fn live_viewport_and_dpi_sweep_preserves_layout_invariants() {
    let mut rt = runtime(library_picker_scene);
    for (width, height, scale) in [
        (1180.0, 940.0, 1.0),
        (960.0, 640.0, 1.0),
        (1600.0, 1000.0, 2.0),
        (1140.0, 640.0, 1.5),
    ] {
        rt.set_viewport((width, height), scale);
        frames(&mut rt, 4);
        let context = format!("viewport {width}x{height} @{scale}");
        assert_finite_rects(&rt, &context);
        assert!(rt.state.drawer_open, "{context}: the library closed during resize");
        assert_eq!(rt.state.active_popover, Some(Popover::Pictograms), "{context}: the popover closed during resize");

        let library = rect_of(&rt, "atelier-library");
        let stage = rect_of(&rt, "stage-frame");
        assert!(!overlaps(library, stage), "{context}: atelier-library {library:?} overlaps stage-frame {stage:?}");
        for key in ["top-bar", "editor-toolbar"] {
            let r = rect_of(&rt, key);
            assert!(r[0] >= -0.5 && r[0] + r[2] <= width + 0.5,
                "{context}: {key} {r:?} leaves viewport width {width}");
        }
    }
}

#[test]
fn hover_help_appears_inside_the_viewport_and_dismisses() {
    let mut rt = runtime(|s| {
        s.mode = Mode::Text;
        s.drawer_open = false;
        s.active_popover = None;
        s.set_theme(render::Theme::Plain);
        s.text = rune::TextEdit::new("Hello");
        s.refresh();
    });
    let at = center_of(&rt, "stage-zoom-toggle");
    rt.pointer_move(at.0, at.1);
    rt.frame(DT);
    rt.frame(0.6);
    let (text, bounds) = rt.help_tooltip().expect("the hover delay did not show the zoom help");
    assert_eq!(text, "Toggle actual size (100%) / fit to window");
    assert!(!text.trim().is_empty(), "the tooltip text is empty");
    let win = rect_of(&rt, "window");
    assert!(bounds[0] >= win[0] && bounds[1] >= win[1]
        && bounds[0] + bounds[2] <= win[0] + win[2] + 0.5
        && bounds[1] + bounds[3] <= win[1] + win[3] + 0.5,
        "tooltip bounds {bounds:?} leave the live window {win:?}");

    rt.pointer_move(1.0, 1.0);
    rt.frame(DT);
    assert!(rt.help_tooltip().is_none(), "moving away did not dismiss the tooltip");

    rt.pointer_move(at.0, at.1);
    rt.frame(DT);
    rt.frame(0.6);
    assert!(rt.help_tooltip().is_some(), "the tooltip did not return on re-hover");
    click_at(&mut rt, at);
    assert!(rt.help_tooltip().is_none(), "pressing did not dismiss the tooltip");

    // A second .help control (the App settings gear), same treatment.
    let gear = center_of(&rt, "app-settings-gear");
    rt.pointer_move(gear.0, gear.1);
    rt.frame(DT);
    rt.frame(0.6);
    let (gear_text, gear_bounds) = rt.help_tooltip().expect("the gear hover did not show its help");
    assert_eq!(gear_text, "App settings");
    let win = rect_of(&rt, "window");
    assert!(gear_bounds[0] >= win[0] && gear_bounds[1] >= win[1]
        && gear_bounds[0] + gear_bounds[2] <= win[0] + win[2] + 0.5
        && gear_bounds[1] + gear_bounds[3] <= win[1] + win[3] + 0.5,
        "gear tooltip bounds {gear_bounds:?} leave the live window {win:?}");
    rt.pointer_move(1.0, 1.0);
    rt.frame(DT);
    assert!(rt.help_tooltip().is_none(), "moving off the gear did not dismiss its tooltip");
}

#[test]
fn focus_blur_and_reduced_motion_toggle_without_invalid_frames() {
    for fx_on in [true, false] {
        let mut rt = runtime(|s| {
            library_picker_scene(s);
            s.fx_on = fx_on;
        });
        for reduced in [false, true, false, true] {
            rt.set_system_reduced_motion(reduced);
            // Runtime::window_focus alone never reaches the App headless: its on_focus
            // stays None without a native window host. Drive the exact call main::on_focus
            // makes (App::set_window_focused) and assert the App state it must move.
            rt.window_focus(false);
            rt.state.set_window_focused(false);
            frames(&mut rt, 2);
            assert!(!rt.state.window_focused, "focus loss did not reach App::window_focused (fx={fx_on})");
            assert!(!rt.state.window_active, "focus loss did not reach App::window_active (fx={fx_on})");
            assert!(rt.state.fx_paused, "losing focus must pause ambient fx (fx={fx_on})");
            rt.window_focus(true);
            rt.state.set_window_focused(true);
            frames(&mut rt, 2);
            assert!(rt.state.window_focused && rt.state.window_active, "focus gain did not reach the App (fx={fx_on})");
            assert!(!rt.state.fx_paused, "gaining focus is activity: ambient fx resumes (fx={fx_on})");
            assert_eq!(rt.system_reduced_motion(), reduced);
            assert_finite_rects(&rt, &format!("focus/reduced fx={fx_on} reduced={reduced}"));
            assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("stage-frame")),
                "the stage disappeared during focus/motion transitions");
        }
    }
}

#[derive(Default)]
struct LoopState;

fn loop_view(_: &LoopState, _: &mut Cx<LoopState>) -> El {
    rune::col()
        .w_full()
        .h_full()
        .child(rune::el().key("spin").size(20.0, 20.0).looping(rune::LoopSpec::rotation(1.0)))
}

/// The app's own bob is view-driven (an offset from its ghost clock), so no keyed app
/// element carries a Rune loop for presented_pose to judge. This synthetic loop is the
/// honest control: Pose::moving must follow the system reduced-motion preference.
#[test]
fn reduced_motion_stills_a_decorative_rune_loop() {
    let mut rt = Runtime::new(LoopState, loop_view, (200.0, 200.0), Env::new(true, 1.0));
    frames(&mut rt, 4);
    assert!(rt.presented_pose("spin").expect("the looping element has no pose").moving(),
        "a fresh decorative loop should report moving under full motion");
    rt.set_system_reduced_motion(true);
    frames(&mut rt, 4);
    assert!(!rt.presented_pose("spin").expect("the looping element lost its pose").moving(),
        "reduced motion did not still the decorative loop");
    rt.set_system_reduced_motion(false);
    frames(&mut rt, 4);
    assert!(rt.presented_pose("spin").expect("the looping element lost its pose").moving(),
        "the decorative loop did not resume when reduced motion lifted");
}

#[derive(Default)]
struct PasteState {
    pasted: String,
}

fn paste_view(_: &PasteState, _: &mut Cx<PasteState>) -> El {
    rune::col()
        .size(200.0, 100.0)
        .on_paste(|s: &mut PasteState, text: &str, _: &mut rune::Tx| s.pasted = text.to_owned())
}

#[test]
fn memory_clipboard_pastes_through_the_runtime() {
    let memory = rune::clipboard::memory();
    memory.set_text("headless clipboard");
    let mut rt = Runtime::new(PasteState::default(), paste_view, (200.0, 100.0), Env::new(true, 1.0));
    rt.use_clipboard(&memory);
    rt.frame(0.0);
    rt.update(|_, tx| tx.request_paste());
    rt.frame(0.0);
    assert_eq!(rt.state.pasted, "headless clipboard");
}

#[derive(Default)]
struct DialogState {
    requested: bool,
    answer: Option<PathBuf>,
}

fn dialog_view(_: &DialogState, _: &mut Cx<DialogState>) -> El {
    rune::el()
        .key("open-dialog")
        .size(120.0, 40.0)
        .on_press_tx(|s: &mut DialogState, tx: &mut rune::Tx| {
            s.requested = true;
            tx.open_file(rune::FileDialogOptions::default(), |s: &mut DialogState, result, _: &mut rune::Tx| {
                s.answer = result.ok().flatten();
            });
        })
}

#[test]
fn a_real_dialog_request_is_answered_headlessly() {
    let mut rt = Runtime::new(DialogState::default(), dialog_view, (200.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let at = center_of(&rt, "open-dialog");
    click_at(&mut rt, at);
    assert!(rt.state.requested, "the real press did not request a dialog");
    assert_eq!(rt.file_dialog().map(|(kind, _)| kind), Some(rune::FileDialogKind::Open));

    let path = PathBuf::from("C:/headless-dialog-fixture.txt");
    rt.resolve_file_dialog(Some(path.clone())).expect("the headless dialog did not resolve");
    frames(&mut rt, 2);
    assert_eq!(rt.state.answer, Some(path));
    assert!(rt.file_dialog().is_none(), "the answered dialog stayed open");
}

#[test]
fn scripted_file_dialogs_preserve_answers_and_cancellation() {
    let first = PathBuf::from("C:/headless-scripted-first.txt");
    let dialogs = rune::FileDialogs::scripted([
        rune::ScriptedFileDialog { kind: rune::FileDialogKind::Open, path: Some(first.clone()) },
        rune::ScriptedFileDialog { kind: rune::FileDialogKind::Open, path: None },
    ]);
    let answer = futures::executor::block_on(dialogs.open(rune::FileDialogOptions::default()))
        .expect("the first scripted dialog failed");
    assert_eq!(answer, Some(first));
    let cancelled = futures::executor::block_on(dialogs.open(rune::FileDialogOptions::default()))
        .expect("the scripted cancellation failed");
    assert_eq!(cancelled, None);
}
