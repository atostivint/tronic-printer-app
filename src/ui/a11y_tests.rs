use super::*;

use crate::app::{App, Link, Mode, Popover};
use crate::render::Theme;
use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::Value;

const DT: f64 = 1.0 / 60.0;
const INTERACTIVE_ROLES: &[&str] = &[
    "button", "default-button", "tab", "switch", "slider", "text-input",
    "multiline-text-input", "password-input", "radio", "radio-button", "combo-box",
    "combobox", "check-box", "list-box-option", "menu-item",
];

/// Build the same real Atelier view as the existing headless harness, but always in review
/// mode: no Bluetooth scan, print command, or settings write can leave this test process.
fn runtime(setup: impl FnOnce(&mut App)) -> Runtime<App> {
    let mut app = App::default();
    app.review_mode = true;
    app.drawer_open = false;
    app.collapsed_families.clear();
    let waker: rune::Waker = std::sync::Arc::new(|| {});
    app.images = Some(rune::ImageCache::new(waker));
    setup(&mut app);
    app.review_mode = true;
    let mut rt = Runtime::new(app, view, (1140.0, 940.0), rune::Env::new(false, 1.0));
    rt.set_full_keyboard_access(true);
    rt.set_tab_visits_controls(true);
    for _ in 0..3 {
        rt.invalidate();
        rt.frame(DT);
    }
    rt
}

fn text_scene(s: &mut App) {
    s.review_mode = true;
    s.drawer_open = false;
    s.active_popover = None;
    s.fav_themes.clear();
    s.discovered.clear();
    s.link = Link::Offline;
    s.set_theme(Theme::Plain);
    s.text = rune::TextEdit::new("Hello");
    s.switch_mode(Mode::Text);
    s.refresh();
}

fn scene(mode: Mode, popover: Option<Popover>) -> Runtime<App> {
    runtime(|s| {
        text_scene(s);
        if popover.is_some() {
            s.set_theme(Theme::Receipt);
        }
        s.switch_mode(mode);
        s.active_popover = popover;
        s.refresh();
    })
}

fn find_key<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    if node.get("key").and_then(Value::as_str) == Some(key) {
        return Some(node);
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            if let Some(found) = find_key(child, key) {
                return Some(found);
            }
        }
    }
    None
}

fn visible(node: &Value) -> bool {
    let Some(bounds) = node.get("bounds").and_then(Value::as_array) else {
        return true;
    };
    let width = bounds.get(2).and_then(Value::as_f64);
    let height = bounds.get(3).and_then(Value::as_f64);
    width.map_or(true, |w| w > 0.0) && height.map_or(true, |h| h > 0.0)
}

fn collect_interactive<'a>(node: &'a Value, out: &mut Vec<&'a Value>) {
    let role = node.get("role").and_then(Value::as_str);
    if role.is_some_and(|r| INTERACTIVE_ROLES.contains(&r)) && visible(node) {
        out.push(node);
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            collect_interactive(child, out);
        }
    }
}

fn interactive_nodes(tree: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    collect_interactive(tree, &mut out);
    out
}

fn states(node: &Value) -> Vec<&str> {
    node.get("states")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |s| s.iter().filter_map(Value::as_str).collect())
}

fn has_state(node: &Value, state: &str) -> bool {
    states(node).contains(&state)
}

fn describe(node: &Value) -> String {
    format!(
        "key={} role={} name={:?} bounds={}",
        node.get("key").and_then(Value::as_str).unwrap_or("<no-key>"),
        node.get("role").and_then(Value::as_str).unwrap_or("<no-role>"),
        node.get("name").and_then(Value::as_str),
        node.get("bounds").map_or_else(|| "none".to_string(), |b| b.to_string()),
    )
}

fn check_names(rt: &Runtime<App>, context: &str, expected_key: Option<&str>, failures: &mut Vec<String>) {
    let tree = rt.accessibility_json();
    if tree.is_null() {
        failures.push(format!("{context}: accessibility_json() returned null"));
        return;
    }
    if let Some(key) = expected_key {
        if find_key(&tree, key).is_none() {
            failures.push(format!("{context}: expected node key {key} is absent"));
        }
    }
    let nodes = interactive_nodes(&tree);
    if nodes.is_empty() {
        failures.push(format!("{context}: no visible interactive nodes found"));
    }
    for node in nodes {
        let name = node.get("name").and_then(Value::as_str).unwrap_or("").trim();
        if name.is_empty() {
            failures.push(format!("{context}: unnamed interactive node {}", describe(node)));
        }
    }
}

fn popover_root(popover: Popover) -> &'static str {
    match popover {
        Popover::Printers => "printers-popover",
        Popover::App => "app-settings-popover",
        Popover::Fonts | Popover::Frames | Popover::Pictograms | Popover::Presets | Popover::PrintOpts => "toolbar-popover",
        Popover::ImageMore => "toolbar-popover",
    }
}

#[test]
fn json_names_cover_all_modes_and_key_popovers() {
    let mut failures = Vec::new();
    for mode in Mode::ALL {
        let rt = scene(mode, None);
        let tab = format!("atelier-tab-{}", mode.label());
        check_names(&rt, &format!("mode {}", mode.label()), Some(&tab), &mut failures);
    }
    for popover in [
        Popover::Printers,
        Popover::App,
        Popover::Fonts,
        Popover::Frames,
        Popover::Pictograms,
        Popover::Presets,
        Popover::PrintOpts,
    ] {
        let rt = scene(Mode::Text, Some(popover));
        check_names(&rt, &format!("popover {popover:?}"), Some(popover_root(popover)), &mut failures);
    }
    assert!(failures.is_empty(), "accessibility name coverage failed:\n{}", failures.join("\n"));
}

fn rect_of(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no live element keyed {key}"))
        .rect
}

fn pointer_click(rt: &mut Runtime<App>, key: &str) {
    let r = rect_of(rt, key);
    let at = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
    rt.pointer_down(at.0, at.1);
    rt.frame(DT);
    rt.pointer_up(at.0, at.1);
    rt.frame(DT);
}

fn state_signature(app: &App) -> String {
    format!(
        "{:?}",
        (
            &app.active_popover,
            &app.drawer_open,
            &app.mode,
            &app.fav_themes,
            &app.frame,
            &app.text_opts.font,
            &app.theme,
            &app.density,
            app.placements.len(),
        )
    )
}

fn assert_click_matches_pointer(key: &str, setup: fn(&mut App)) {
    let mut pointer = runtime(setup);
    let mut accesskit = runtime(setup);
    pointer_click(&mut pointer, key);
    assert!(
        accesskit.accessibility_action(key, Action::Click, None),
        "AccessKit Click was not accepted for {key}"
    );
    accesskit.frame(DT);
    accesskit.frame(DT);
    assert_eq!(
        state_signature(&pointer.state),
        state_signature(&accesskit.state),
        "AccessKit Click on {key} differs from a pointer click"
    );
}

#[test]
fn accesskit_clicks_match_pointer_clicks_on_real_controls() {
    for key in [
        "top-printer-pill",
        "app-settings-gear",
        "toolbar-library-toggle",
        "stage-fav-hit",
        "toolbar-font-trigger",
    ] {
        assert_click_matches_pointer(key, text_scene);
    }
}

#[test]
fn tree_exposes_switch_tab_and_offline_print_states() {
    let app_rt = scene(Mode::Text, Some(Popover::App));
    let app_tree = app_rt.accessibility_json();
    let switches: Vec<_> = interactive_nodes(&app_tree)
        .into_iter()
        .filter(|n| n.get("role").and_then(Value::as_str) == Some("switch"))
        .collect();
    assert!(!switches.is_empty(), "App settings exposed no switch");
    for switch in switches {
        assert!(
            has_state(switch, "checked") || has_state(switch, "unchecked"),
            "switch has no checked state: {}",
            describe(switch)
        );
    }

    let selected = find_key(&app_tree, "atelier-tab-Text").expect("Text tab is absent");
    assert!(has_state(selected, "selected"), "selected Text tab lacks selected state: {}", describe(selected));
    let unselected = find_key(&app_tree, "atelier-tab-Image").expect("Image tab is absent");
    assert!(!has_state(unselected, "selected"), "Image tab is unexpectedly selected: {}", describe(unselected));

    let offline_rt = scene(Mode::Text, None);
    let offline_tree = offline_rt.accessibility_json();
    let print = find_key(&offline_tree, "print").expect("offline Print button is absent");
    assert!(has_state(print, "disabled"), "offline Print is not exposed as disabled: {}", describe(print));
}

fn focused_key(rt: &Runtime<App>) -> Option<String> {
    let tree = rt.accessibility_tree();
    tree.nodes
        .iter()
        .find(|(id, _)| *id == tree.focus)
        .and_then(|(_, node)| node.author_id().map(str::to_owned))
}

fn focus_key(rt: &mut Runtime<App>, key: &str) {
    assert!(rt.accessibility_action(key, Action::Focus, None), "Focus was not accepted for {key}");
    rt.frame(DT);
    assert_eq!(focused_key(rt).as_deref(), Some(key), "focus did not land on {key}");
}

fn press_key(rt: &mut Runtime<App>, key: Key, shift: bool) {
    rt.key(KeyEvent { key, mods: Mods { shift, ..Mods::default() } });
    rt.frame(DT);
}

fn tab_round_trip(rt: &mut Runtime<App>, key: &str) {
    focus_key(rt, key);
    let before = focused_key(rt);
    press_key(rt, Key::Tab, false);
    let after = focused_key(rt);
    assert!(after.is_some() && after != before, "Tab from {key} did not move focus: {after:?}");
    press_key(rt, Key::Tab, true);
    assert_eq!(focused_key(rt), before, "Shift+Tab did not return to {key}");
}

fn first_focusable_key(node: &Value) -> Option<String> {
    let keyed = node.get("key").and_then(Value::as_str);
    let focusable = node
        .get("actions")
        .and_then(Value::as_array)
        .is_some_and(|actions| actions.iter().any(|a| a.as_str() == Some("focus")));
    if let (Some(key), true) = (keyed, focusable) {
        return Some(key.to_string());
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            if let Some(key) = first_focusable_key(child) {
                return Some(key);
            }
        }
    }
    None
}

#[test]
fn keyboard_navigation_covers_top_bar_toolbar_and_open_popovers() {
    let mut rt = scene(Mode::Text, None);
    tab_round_trip(&mut rt, "top-printer-pill");
    tab_round_trip(&mut rt, "toolbar-font-trigger");

    focus_key(&mut rt, "app-settings-gear");
    press_key(&mut rt, Key::Text(" ".into()), false);
    assert_eq!(rt.state.active_popover, Some(Popover::App), "Space did not activate the focused gear");
    press_key(&mut rt, Key::Escape, false);
    assert_eq!(rt.state.active_popover, None, "Escape did not close App settings");

    let mut popover = scene(Mode::Text, Some(Popover::Fonts));
    let tree = popover.accessibility_json();
    let panel = find_key(&tree, "toolbar-popover").expect("Fonts popover is absent");
    let first = first_focusable_key(panel).expect("Fonts popover has no focusable control");
    tab_round_trip(&mut popover, &first);
    press_key(&mut popover, Key::Escape, false);
    assert_eq!(popover.state.active_popover, None, "Escape did not close Fonts");
}

#[test]
fn enter_and_space_activate_the_focused_toolbar_control() {
    for key in [Key::Enter, Key::Text(" ".into())] {
        let mut rt = scene(Mode::Text, None);
        focus_key(&mut rt, "toolbar-font-trigger");
        press_key(&mut rt, key.clone(), false);
        assert_eq!(
            rt.state.active_popover,
            Some(Popover::Fonts),
            "{key:?} did not activate the focused Font trigger"
        );
    }
}

#[test]
fn reduced_motion_keeps_the_tree_valid_and_interactive() {
    let mut rt = scene(Mode::Text, None);
    rt.set_system_reduced_motion(true);
    rt.invalidate();
    for _ in 0..3 {
        rt.frame(DT);
    }
    let tree = rt.accessibility_json();
    assert_eq!(tree.get("role").and_then(Value::as_str), Some("window"));
    let mut failures = Vec::new();
    check_names(&rt, "reduced motion", Some("top-printer-pill"), &mut failures);
    assert!(failures.is_empty(), "reduced-motion tree is invalid:\n{}", failures.join("\n"));
    assert!(rt.accessibility_action("app-settings-gear", Action::Click, None));
    rt.frame(DT);
    assert_eq!(rt.state.active_popover, Some(Popover::App), "reduced motion disabled interaction");
    assert!(find_key(&rt.accessibility_json(), "app-settings-popover").is_some());
}