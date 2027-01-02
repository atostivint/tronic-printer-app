//! The top bar: the brand, the update banner and the gallery's four mode tabs.

use rune::tok::type_;
use rune::{Color, El, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, glyphs};
use crate::app::{App, Link, Mode, Popover};
use crate::style::{self, amber, coral, dim, ink, mint, panel, pink};
use crate::update::{self, Update};

use super::popovers::{battery_gauge, device_line, label_online, signal};
use super::{kit, segmented_press_over};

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

/// The mark and the wordmark, with what the printer is doing under it. The box is capped at
/// 240 pt (and never under 180 pt): at the 960 pt minimum window width the brand, the mode tabs,
/// the printer pill and the gear must all fit on one row, so the tagline truncates instead of
/// pushing its neighbours off the edge.
pub(crate) fn brand(s: &App) -> El {
    let mark = match &s.logo {
        Some(image) => el().key("logo").size(40.0, 40.0).radius(10.0).pixels(image.pixels()),
        None => el().key("logo").size(40.0, 40.0).radius(10.0).gradient(coral(), pink()),
    }
    .label("Tronic Printer logo")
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
    row().key("brand").grow(1.0).min_w(180.0).max_w(240.0).gap(10.0).center_y().child(mark).child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .child(text("TRONIC".to_string()).font(type_::TITLE).color(coral()))
            .child(slot),
    )
}

// ---- Atelier top bar (lot 1) ------------------------------------------------

/// Height of the Atelier header row: tall enough for the 36 pt controls with an 8 pt rhythm.
pub(crate) const ATELIER_BAR_H: f32 = 56.0;

/// A local cog for the App Settings button: rune-kit's glyph set has no gear, so this keeps the
/// same Icon format and the same drawing path as the kit glyphs.
static ATELIER_GEAR: rune::Icon = rune::Icon {
    name: "atelier-gear",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="4.2" stroke="currentColor" stroke-width="1.3"/><circle cx="8" cy="8" r="1.9" stroke="currentColor" stroke-width="1.3"/><path d="M8 1.4V3.8M8 12.2V14.6M1.4 8H3.8M12.2 8H14.6M3.33 3.33L5.03 5.03M10.97 10.97L12.67 12.67M12.67 3.33L10.97 5.03M5.03 10.97L3.33 12.67" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"#,
};

fn mode_glyph(mode: Mode) -> &'static rune::Icon {
    match mode {
        Mode::Text => &glyphs::FILE_TEXT,
        Mode::Image => &glyphs::FILE_IMAGE,
        Mode::Codes => &glyphs::FILE_CODE,
        Mode::Terminal => &glyphs::KEYBOARD,
    }
}

/// The four mode tabs of the Atelier bar: a compact segmented control with a rune-kit glyph
/// beside each label. The selected tab wears the palette accent whole so it reads at a glance.
fn atelier_mode_tabs(s: &App) -> El {
    let mut r = row()
        .key("atelier-mode-tabs")
        .role("tablist")
        .h(40.0)
        .padding(4.0)
        .gap(4.0)
        .center_y()
        .radius(20.0)
        .fill(panel())
        .border(1.0, style::control_border());
    for m in Mode::ALL {
        let on = m == s.mode;
        let mut tab = row()
            .key(format!("atelier-tab-{}", m.label()))
            .role("tab")
            .label(m.label())
            .focusable(true)
            .focus_selected(on)
            .h(32.0)
            .px(10.0)
            .gap(6.0)
            .center_y()
            .radius(16.0)
            .fill(if on { coral() } else { Color::TRANSPARENT });
        // Only an unselected tab wears the kit hover/press overlays: on the selected one they
        // would paint over the accent fill. The press overlay goes through segmented_press_over
        // (the repo convention, common.rs) so press-over-hover lands exactly on c.pressed.
        if !on {
            tab = tab.hover(kit().c.hover).press(segmented_press_over(kit().c.hover, kit().c.pressed));
        }
        r = r.child(
            tab.on_press(move |s: &mut App| s.switch_mode(m))
                .child(icon(mode_glyph(m), 14.0).key(format!("atelier-tab-icon-{}", m.label())).color(if on { style::on_accent() } else { dim() }).a11y_hidden())
                .child(
                    text(m.label().to_string())
                        .key(format!("atelier-tab-label-{}", m.label()))
                        .font(if on { rune::TextStyle::new(12.0, 600.0) } else { type_::LABEL })
                        .color(if on { style::on_accent() } else { dim() }),
                ),
        );
    }
    r
}

/// The always-visible printer pill of the Atelier bar: a compact status control that opens the
/// Printers popover. Offline it says what to do; online it keeps the blue LED, the battery of a
/// Pocket printer or the word "Label" for the label printer, the signal bars and a chevron.
#[allow(dead_code)]
pub(super) fn top_printer_pill(s: &App) -> El {
    let online = matches!(s.link, Link::Online(_));
    let connecting = matches!(s.link, Link::Connecting);
    let is_label = online && label_online(s);
    let label = match &s.link {
        Link::Offline => "Offline · Connect".to_string(),
        Link::Connecting => "Connecting…".to_string(),
        Link::Online(_) if is_label => "Label".to_string(),
        Link::Online(_) => match s.battery {
            Some(b) => format!("{b}%"),
            None => "—".to_string(),
        },
    };
    let led = el()
        .key("top-printer-led")
        .size(9.0, 9.0)
        .radius(5.0)
        .fill(if online { style::linked() } else if connecting { amber() } else { dim().alpha(0.45) });
    let mut pill = row()
        .key("top-printer-pill")
        .role("button")
        .label(format!("Printer: {label}"))
        .focusable(true)
        .h(36.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .radius(18.0)
        .fill(panel())
        .hover(kit().c.hover)
        .press(segmented_press_over(kit().c.hover, kit().c.pressed))
        .border(
            if s.active_popover == Some(Popover::Printers) { 2.0 } else { 1.0 },
            if s.active_popover == Some(Popover::Printers) { coral() } else { style::control_border() },
        )
        .on_press(|s: &mut App| {
            // Offline with nothing discovered yet: the popover alone would be empty, so look for
            // printers at the same time as the pill opens it.
            let look = matches!(s.link, Link::Offline) && s.discovered.is_empty();
            s.toggle_popover(Popover::Printers);
            if look {
                s.scan_printers();
            }
        })
        .child(led);
    if online {
        if is_label {
            // The label printer never reports a readable battery: show its word, never a dash.
            pill = pill.child(text("Label".to_string()).key("top-printer-label").font(type_::LABEL).color(ink()));
        } else {
            pill = pill.child(battery_gauge(s.battery).key("top-printer-battery"));
            pill = pill.child(text(label.clone()).key("top-printer-label").font(type_::LABEL).color(ink()));
        }
        pill = pill.child(signal(s.rssi).key("top-printer-signal"));
    } else {
        pill = pill.child(text(label.clone()).key("top-printer-label").font(type_::LABEL).color(if connecting { ink() } else { dim() }));
    }
    pill = pill.child(
        icon(&glyphs::CHEVRON_DOWN, 12.0)
            .key("top-printer-chevron")
            .color(dim())
            .rotate(if s.active_popover == Some(Popover::Printers) { std::f32::consts::PI } else { 0.0 })
            .a11y_hidden(),
    );
    if let Some(help) = device_line(s) {
        pill = pill.help(help);
    }
    pill
}

/// The App Settings gear button at the right of the Atelier bar: a real 36 pt target with an
/// accessible name, toggling the App Settings popover.
#[allow(dead_code)]
pub(super) fn atelier_gear_button(s: &App) -> El {
    let open = s.active_popover == Some(Popover::App);
    row()
        .key("app-settings-gear")
        .role("button")
        .label("App settings")
        .help("App settings")
        .focusable(true)
        .size(36.0, 36.0)
        .center()
        .radius(10.0)
        .fill(panel())
        .hover(kit().c.hover)
        .press(segmented_press_over(kit().c.hover, kit().c.pressed))
        .border(if open { 2.0 } else { 1.0 }, if open { coral() } else { style::control_border() })
        .on_press(|s: &mut App| s.toggle_popover(Popover::App))
        .child(icon(&ATELIER_GEAR, 18.0).color(if open { coral() } else { ink() }).a11y_hidden())
}

/// The Atelier header: one compact row — the brand on the left, the mode tabs in the middle,
/// the always-visible printer pill and App Settings gear on the right — on an 8 pt spacing
/// rhythm. The left and right zones both `.grow(1.0)`, and Rune's `grow` is `flex: 1 1 0`
/// (zero basis), so the two zones always split whatever the tabs leave exactly in half: the
/// tabs sit at the bar's centre whatever the pill shows, offline or online. At the 960 pt
/// minimum window each zone is still wide enough for what it holds — the brand, capped by its
/// own 240 pt, on the left, and pill + gear packed to the right edge on the right.
#[allow(dead_code)]
pub(super) fn atelier_top_bar(s: &App) -> El {
    let left = row()
        .key("atelier-bar-left")
        .grow(1.0)
        .gap(8.0)
        .center_y()
        .child(brand(s));
    let right = row()
        .key("atelier-bar-right")
        .grow(1.0)
        .gap(8.0)
        .center_y()
        .justify_end()
        .child(top_printer_pill(s))
        .child(atelier_gear_button(s));
    row()
        .key("top-bar")
        .w_full()
        .h(ATELIER_BAR_H)
        .gap(8.0)
        .center_y()
        .child(left)
        .child(atelier_mode_tabs(s))
        .child(right)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::ble::PrinterInfo;
    use crate::protocol;
    use crate::style::{self, PaletteId};
    use crate::ui::popovers::{app_settings_popover, popover_backdrop, printers_popover};
    use rune::{El, col};

    struct SettingsGuard {
        _lock: std::sync::MutexGuard<'static, ()>,
        saved: crate::settings::Settings,
        old_palette: PaletteId,
    }
    impl SettingsGuard {
        fn new() -> Self {
            let lock = crate::settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let saved = crate::settings::load();
            let old_palette = style::palette_id();
            style::set_palette(PaletteId::Discount);
            Self { _lock: lock, saved, old_palette }
        }
    }
    impl Drop for SettingsGuard {
        fn drop(&mut self) {
            style::set_palette(self.old_palette);
            crate::settings::save(&self.saved);
        }
    }

    fn atelier_view(s: &App, _cx: &mut rune::Cx<App>) -> El {
        let body = col()
            .key("test-body")
            .w_full()
            .h_full()
            .padding(24.0)
            .gap(14.0)
            .gradient(style::bg_top(), style::bg_bottom())
            .child(atelier_top_bar(s));
        let mut overlays: Vec<El> = Vec::new();
        match s.active_popover {
            Some(Popover::Printers) => overlays.push(popover_backdrop(printers_popover(s))),
            Some(Popover::App) => overlays.push(popover_backdrop(app_settings_popover(s))),
            _ => {}
        }
        rune_kit::root(body, overlays)
    }

    fn scene(setup: impl FnOnce(&mut App)) -> rune::Runtime<App> {
        scene_at((1280.0, 940.0), setup)
    }

    fn scene_at(size: (f32, f32), setup: impl FnOnce(&mut App)) -> rune::Runtime<App> {
        let mut app = App::default();
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        app.images = Some(rune::ImageCache::new(waker));
        app.drawer_open = false;
        setup(&mut app);
        let mut rt = rune::Runtime::new(app, atelier_view, size, rune::Env::new(false, 1.0));
        for _ in 0..4 {
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    fn settle(rt: &mut rune::Runtime<App>) {
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn rect_of(rt: &rune::Runtime<App>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element keyed {key} in the headless tree"))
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

    fn has_key(rt: &rune::Runtime<App>, key: &str) -> bool {
        rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
    }

    fn has_text(rt: &rune::Runtime<App>, text: &str) -> bool {
        rt.elements().into_iter().any(|e| !e.exiting && e.opacity > 0.0 && e.text.as_deref() == Some(text))
    }

    fn has_text_containing(rt: &rune::Runtime<App>, needle: &str) -> bool {
        rt.elements().into_iter().any(|e| {
            !e.exiting && e.opacity > 0.0 && e.text.as_deref().is_some_and(|t| t.contains(needle))
        })
    }

    fn element_with(rt: &rune::Runtime<App>, key: &str) -> rune::ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element keyed {key}"))
    }

    fn center_of_where(rt: &rune::Runtime<App>, what: &str, pred: impl Fn(&rune::ElementInfo) -> bool) -> (f32, f32) {
        let e = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && pred(e))
            .unwrap_or_else(|| panic!("no element matching {what}"));
        (e.rect[0] + e.rect[2] * 0.5, e.rect[1] + e.rect[3] * 0.5)
    }

    #[test]
    fn atelier_top_bar_has_brand_mode_tabs_printer_pill_and_gear() {
        let _guard = SettingsGuard::new();
        let rt = scene(|_| {});
        let bar = rect_of(&rt, "top-bar");
        assert!(bar[3] >= 44.0, "the Atelier bar is shorter than the 44 pt floor: {:?}", bar);
        assert_eq!(bar[3], ATELIER_BAR_H, "bar height is fixed at {ATELIER_BAR_H}");
        assert!(has_text(&rt, "TRONIC"), "the brand wordmark is missing");
        for m in Mode::ALL {
            assert!(has_key(&rt, &format!("atelier-tab-{}", m.label())), "missing mode tab {}", m.label());
            assert!(has_key(&rt, &format!("atelier-tab-icon-{}", m.label())), "missing icon on {}", m.label());
            assert!(has_text(&rt, m.label()), "mode label {} is not visible", m.label());
        }
        assert!(has_key(&rt, "top-printer-pill"), "the printer pill is missing");
        assert!(has_text(&rt, "Offline · Connect"), "the offline pill reads something else");
        let gear = element_with(&rt, "app-settings-gear");
        assert!(gear.rect[2] >= 36.0 && gear.rect[3] >= 36.0, "gear hit target is {:?}, expected >= 36x36", gear.rect);
        assert_eq!(gear.label.as_deref(), Some("App settings"));
        assert_eq!(gear.role, "button");
        let pill = rect_of(&rt, "top-printer-pill");
        let tabs = rect_of(&rt, "atelier-mode-tabs");
        assert!(tabs[0] + tabs[2] <= pill[0] + 0.5, "the mode tabs overlap the printer pill");
        assert!(pill[0] + pill[2] <= gear.rect[0] + 0.5, "the pill overlaps the settings gear");
    }

    #[test]
    fn atelier_top_bar_fits_960pt_window_without_overlap() {
        let _guard = SettingsGuard::new();
        let rt = scene_at((960.0, 720.0), |_| {});
        // Left to right, the four blocks of the bar: none may overlap its neighbour and every
        // one must sit inside the 960 pt window (the test view pads 24 pt, so 936 is the edge).
        let blocks: [(&str, [f32; 4]); 4] = [
            ("brand", rect_of(&rt, "brand")),
            ("atelier-mode-tabs", rect_of(&rt, "atelier-mode-tabs")),
            ("top-printer-pill", rect_of(&rt, "top-printer-pill")),
            ("app-settings-gear", rect_of(&rt, "app-settings-gear")),
        ];
        for (name, r) in &blocks {
            assert!(r[0] >= 0.0, "{name} starts left of the window: {r:?}");
            assert!(r[0] + r[2] <= 960.0 + 0.5, "{name} runs past the 960 pt window: {r:?}");
        }
        for w in blocks.windows(2) {
            let (prev_name, prev_rect) = w[0];
            let (next_name, next_rect) = &w[1];
            assert!(
                prev_rect[0] + prev_rect[2] <= next_rect[0] + 0.5,
                "{prev_name} {prev_rect:?} overlaps {next_name} {next_rect:?} at 960 pt"
            );
        }
        assert!(blocks[0].1[2] <= 240.0 + 0.5, "the brand box is wider than its 240 pt cap: {:?}", blocks[0].1);
        assert!(blocks[0].1[2] >= 180.0 - 0.5, "the brand box shrank under its 180 pt floor: {:?}", blocks[0].1);
    }

    /// The four blocks of the bar at the 960 pt minimum window, in the given link state:
    /// every block inside the window, none overlapping its neighbour, and the brand between
    /// its 180 pt floor and its 240 pt cap.
    fn assert_top_bar_fits_at_960(rt: &rune::Runtime<App>, state: &str) {
        let blocks: [(&str, [f32; 4]); 4] = [
            ("brand", rect_of(rt, "brand")),
            ("atelier-mode-tabs", rect_of(rt, "atelier-mode-tabs")),
            ("top-printer-pill", rect_of(rt, "top-printer-pill")),
            ("app-settings-gear", rect_of(rt, "app-settings-gear")),
        ];
        for (name, r) in &blocks {
            assert!(r[0] >= 0.0, "{state}: {name} starts left of the window: {r:?}");
            assert!(r[0] + r[2] <= 960.0 + 0.5, "{state}: {name} runs past the 960 pt window: {r:?}");
        }
        for w in blocks.windows(2) {
            let (prev_name, prev_rect) = w[0];
            let (next_name, next_rect) = &w[1];
            assert!(
                prev_rect[0] + prev_rect[2] <= next_rect[0] + 0.5,
                "{state}: {prev_name} {prev_rect:?} overlaps {next_name} {next_rect:?} at 960 pt"
            );
        }
        assert!(blocks[0].1[2] <= 240.0 + 0.5, "{state}: the brand box is wider than its 240 pt cap: {:?}", blocks[0].1);
        assert!(blocks[0].1[2] >= 180.0 - 0.5, "{state}: the brand box shrank under its 180 pt floor: {:?}", blocks[0].1);
    }

    fn pocket_online(s: &mut App) {
        s.link = Link::Online("Mini Pocket Printer_BLE".into());
        s.preferred = Some("Mini Pocket Printer_BLE".into());
        s.preferred_kind = Some(protocol::Kind::Pocket);
        s.battery = Some(82);
        s.rssi = Some(-55);
    }

    #[test]
    fn atelier_mode_tabs_are_centered_in_the_top_bar_at_1180pt() {
        let _guard = SettingsGuard::new();
        // The two sides must stay balanced in every mode and link state: the online pill
        // (LED, battery gauge and percentage, signal bars, chevron) is wider than the
        // offline one, and the selected tab's semibold label widens the tab strip, so a
        // layout that merely balanced the left block against the right block would drift.
        for (mode, online) in [
            (Mode::Text, false),
            (Mode::Image, false),
            (Mode::Text, true),
            (Mode::Image, true),
            (Mode::Codes, true),
            (Mode::Terminal, false),
        ] {
            let rt = scene_at((1180.0, 940.0), |s| {
                s.mode = mode;
                if online {
                    pocket_online(s);
                }
            });
            let bar = rect_of(&rt, "top-bar");
            let tabs = rect_of(&rt, "atelier-mode-tabs");
            let bar_cx = bar[0] + bar[2] * 0.5;
            let tabs_cx = tabs[0] + tabs[2] * 0.5;
            assert!(
                (tabs_cx - bar_cx).abs() <= 16.0,
                "{} mode, {}: the mode tabs {:?} are centred at {tabs_cx:.1}, off the top bar {:?} centre {bar_cx:.1} by {:.1} pt",
                mode.label(),
                if online { "online" } else { "offline" },
                tabs,
                bar,
                (tabs_cx - bar_cx).abs()
            );
            assert_top_bar_blocks_ordered(&rt, mode.label(), online);
        }
    }

    /// At 1180 pt the four blocks also stay in order and inside the bar while centred.
    fn assert_top_bar_blocks_ordered(rt: &rune::Runtime<App>, mode_label: &str, online: bool) {
        let blocks: [(&str, [f32; 4]); 4] = [
            ("brand", rect_of(rt, "brand")),
            ("atelier-mode-tabs", rect_of(rt, "atelier-mode-tabs")),
            ("top-printer-pill", rect_of(rt, "top-printer-pill")),
            ("app-settings-gear", rect_of(rt, "app-settings-gear")),
        ];
        let bar = rect_of(rt, "top-bar");
        let state = format!("1180 pt, {mode_label} mode, {}", if online { "online" } else { "offline" });
        for (name, r) in &blocks {
            assert!(r[0] >= bar[0] - 0.5, "{state}: {name} {r:?} starts before the bar {bar:?}");
            assert!(r[0] + r[2] <= bar[0] + bar[2] + 0.5, "{state}: {name} {r:?} runs past the bar {bar:?}");
        }
        for w in blocks.windows(2) {
            let (prev_name, prev_rect) = w[0];
            let (next_name, next_rect) = &w[1];
            assert!(
                prev_rect[0] + prev_rect[2] <= next_rect[0] + 0.5,
                "{state}: {prev_name} {prev_rect:?} overlaps {next_name} {next_rect:?}"
            );
        }
    }

    #[test]
    fn atelier_top_bar_fits_960pt_offline_and_online_without_overlap() {
        let _guard = SettingsGuard::new();
        // Offline first, then the real online shape: the pocket pill carries its LED,
        // battery gauge and percentage, signal bars and chevron, so it is the widest the
        // right zone ever gets at the minimum window width.
        let rt = scene_at((960.0, 720.0), |_| {});
        assert_top_bar_fits_at_960(&rt, "offline");
        let rt = scene_at((960.0, 720.0), pocket_online);
        assert!(has_text(&rt, "82%"), "the online 960 pt scene lost its battery percentage");
        assert!(has_key(&rt, "top-printer-battery"), "the online 960 pt scene lost its battery gauge");
        assert!(has_key(&rt, "top-printer-signal"), "the online 960 pt scene lost its signal bars");
        assert_top_bar_fits_at_960(&rt, "online");
    }

    #[test]
    fn unselected_tab_pill_and_gear_show_hover_and_press_states() {
        let _guard = SettingsGuard::new();
        let mut rt = scene(|_| {});
        // The Text tab is selected at rest: it must not wear the hover overlay, but every
        // unselected control must answer the pointer on hover and on press (ElementInfo's
        // hover/press are the live state amounts).
        let selected = center_of(&rt, "atelier-tab-Text");
        rt.pointer_move(selected.0, selected.1);
        settle(&mut rt);
        assert_eq!(element_with(&rt, "atelier-tab-Text").hover, 0.0, "the selected tab wears a hover overlay");

        for key in ["atelier-tab-Image", "top-printer-pill", "app-settings-gear"] {
            let at = center_of(&rt, key);
            rt.pointer_move(at.0, at.1);
            settle(&mut rt);
            let hovered = element_with(&rt, key);
            assert!(hovered.hover > 0.0, "{key} does not answer hover: hover={}", hovered.hover);
            rt.pointer_down(at.0, at.1);
            rt.frame(1.0 / 60.0);
            settle(&mut rt);
            let pressed = element_with(&rt, key);
            assert!(pressed.press > 0.0, "{key} does not answer press: press={}", pressed.press);
            rt.pointer_up(at.0, at.1);
            rt.frame(1.0 / 60.0);
            settle(&mut rt);
            // The press above activated the control (mode switch / popover); reset for the next.
            rt.state.active_popover = None;
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            settle(&mut rt);
        }
    }

    #[test]
    fn clicking_a_mode_tab_switches_the_mode() {
        let _guard = SettingsGuard::new();
        let mut rt = scene(|_| {});
        assert_eq!(rt.state.mode, Mode::Text);
        let at = center_of(&rt, "atelier-tab-Image");
        click_at(&mut rt, at);
        assert_eq!(rt.state.mode, Mode::Image, "the Image tab did not switch the mode");
        let at = center_of(&rt, "atelier-tab-Terminal");
        click_at(&mut rt, at);
        assert_eq!(rt.state.mode, Mode::Terminal, "the Terminal tab did not switch the mode");
    }

    #[test]
    fn clicking_the_pill_opens_the_printers_popover_scans_and_close_shuts_it() {
        let _guard = SettingsGuard::new();
        let mut rt = scene(|_| {});
        assert!(matches!(rt.state.link, Link::Offline));
        assert!(rt.state.discovered.is_empty());
        rt.state.status = "Not connected".into();
        let at = center_of(&rt, "top-printer-pill");
        click_at(&mut rt, at);
        assert_eq!(rt.state.active_popover, Some(Popover::Printers), "the pill did not open Printers");
        assert_eq!(rt.state.status, "Looking for printers…", "an offline empty pill click must scan");
        assert!(has_key(&rt, "printers-popover"), "the Printers popover is not mounted");
        assert!(has_key(&rt, "printers-popover-close"));
        let close_at = center_of(&rt, "printers-popover-close");
        click_at(&mut rt, close_at);
        assert_eq!(rt.state.active_popover, None, "the close cross did not shut the popover");
        assert!(!has_key(&rt, "printers-popover"));
    }

    #[test]
    fn clicking_the_gear_opens_app_settings_and_close_shuts_it() {
        let _guard = SettingsGuard::new();
        let mut rt = scene(|_| {});
        let at = center_of(&rt, "app-settings-gear");
        click_at(&mut rt, at);
        assert_eq!(rt.state.active_popover, Some(Popover::App), "the gear did not open App settings");
        assert!(has_key(&rt, "app-settings-popover"));
        assert!(has_text(&rt, "Discount"), "the palette names are not visible");
        let close_at = center_of(&rt, "app-settings-popover-close");
        click_at(&mut rt, close_at);
        assert_eq!(rt.state.active_popover, None, "the close cross did not shut App settings");
        assert!(!has_key(&rt, "app-settings-popover"));
    }

    #[test]
    fn printer_pill_offline_reads_offline_connect() {
        let _guard = SettingsGuard::new();
        let rt = scene(|s| {
            s.link = Link::Offline;
        });
        assert!(has_text(&rt, "Offline · Connect"));
    }

    #[test]
    fn printer_pill_pocket_online_shows_blue_led_battery_signal_and_chevron() {
        let _guard = SettingsGuard::new();
        let rt = scene(|s| {
            s.link = Link::Online("Mini Pocket Printer_BLE".into());
            s.preferred = Some("Mini Pocket Printer_BLE".into());
            s.preferred_kind = Some(protocol::Kind::Pocket);
            s.battery = Some(82);
            s.rssi = Some(-55);
        });
        assert!(!has_text(&rt, "Offline · Connect"), "an online pill still shows the offline copy");
        assert!(has_text(&rt, "82%"), "the battery percentage is missing");
        let led = element_with(&rt, "top-printer-led");
        assert_eq!(led.fill, style::linked(), "the online LED must use the blue linked token");
        assert!(has_key(&rt, "top-printer-battery"), "the battery gauge is missing");
        assert!(has_key(&rt, "top-printer-signal"), "the signal bars are missing");
        assert!(has_key(&rt, "top-printer-chevron"), "the chevron is missing");
        let pill = element_with(&rt, "top-printer-pill");
        assert_eq!(pill.label.as_deref(), Some("Printer: 82%"));
    }

    #[test]
    fn printer_pill_label_online_shows_blue_led_label_and_signal_without_a_battery_dash() {
        let _guard = SettingsGuard::new();
        let rt = scene(|s| {
            s.link = Link::Online("ML Printer_BLE".into());
            s.preferred = Some("ML Printer_BLE".into());
            s.preferred_kind = Some(protocol::Kind::Label);
            s.battery = None;
            s.rssi = Some(-60);
        });
        let led = element_with(&rt, "top-printer-led");
        assert_eq!(led.fill, style::linked(), "the label printer's LED is still the blue linked token");
        assert!(has_text(&rt, "Label"), "the pill must say Label");
        assert!(!has_text(&rt, "—"), "the label pill shows a broken battery dash");
        assert!(!has_key(&rt, "top-printer-battery"), "the label pill draws a battery gauge");
        assert!(has_key(&rt, "top-printer-signal"), "the label pill lost its signal bars");
        assert!(has_key(&rt, "top-printer-chevron"), "the label pill lost its chevron");
        assert!(!has_text(&rt, "Offline · Connect"));
    }

    #[test]
    fn backdrop_closes_on_outside_click_and_inside_clicks_stay_in() {
        let _guard = SettingsGuard::new();
        let mut rt = scene(|s| {
            s.active_popover = Some(Popover::Printers);
            s.link = Link::Offline;
        });
        settle(&mut rt);
        assert!(has_key(&rt, "printers-popover"));
        click_at(&mut rt, (30.0, 500.0));
        assert_eq!(rt.state.active_popover, None, "an outside press must close the popover");
        assert!(!has_key(&rt, "printers-popover"));

        rt.state.active_popover = Some(Popover::App);
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        let panel = rect_of(&rt, "app-settings-popover");
        click_at(&mut rt, (panel[0] + 4.0, panel[1] + 4.0));
        assert_eq!(rt.state.active_popover, Some(Popover::App), "a press on the panel closed it");
        click_at(&mut rt, (30.0, 500.0));
        assert_eq!(rt.state.active_popover, None);
    }

    const PRINTERS_WIDTH: f32 = 320.0;

    #[test]
    fn printers_popover_lists_devices_with_metadata_and_use_disconnect_work() {
        let _guard = SettingsGuard::new();
        let mut rt = scene(|s| {
            s.link = Link::Online("Mini Pocket Printer_BLE".into());
            s.preferred = Some("Mini Pocket Printer_BLE".into());
            s.preferred_kind = Some(protocol::Kind::Pocket);
            s.battery = Some(80);
            s.rssi = Some(-51);
            s.discovered = vec![
                PrinterInfo { name: "Mini Pocket Printer_BLE".into(), kind: protocol::Kind::Pocket, rssi: Some(-51) },
                PrinterInfo { name: "ML Printer_BLE".into(), kind: protocol::Kind::Label, rssi: Some(-68) },
            ];
            s.active_popover = Some(Popover::Printers);
        });
        settle(&mut rt);
        let panel = element_with(&rt, "printers-popover");
        assert_eq!(panel.rect[2], PRINTERS_WIDTH, "Printers popover is not 320 pt wide");
        assert_eq!(panel.radius, 12.0, "Printers popover radius must be 12");
        assert!(has_text(&rt, "PRINTERS"), "the Printers caption is missing");
        assert!(has_key(&rt, "printers-popover-scan"));
        assert!(has_key(&rt, "printers-popover-close"));
        assert!(has_key(&rt, "printers-popover-disconnect"), "no Disconnect button while online");
        assert!(has_text(&rt, "Pocket 58mm"), "Pocket kind metadata is missing");
        assert!(has_text(&rt, "Label DP-L13"), "Label kind metadata is missing");
        assert!(has_text(&rt, "-51 dBm"), "Pocket RSSI is missing");
        assert!(has_text(&rt, "-68 dBm"), "Label RSSI is missing");
        assert!(has_text(&rt, "Connected"), "the connected machine is not marked");
        assert!(has_text_containing(&rt, "Auto-reconnect"), "the auto-reconnect note is missing");
        assert!(has_key(&rt, "printers-popover-use-1"), "the non-active Label has no Use button");
        assert!(!has_key(&rt, "printers-popover-use-0"), "the connected device should not have Use");

        let at = center_of(&rt, "printers-popover-disconnect");
        click_at(&mut rt, at);
        assert!(rt.state.user_disconnected, "Disconnect did not stop auto-reconnect");
        assert!(has_text_containing(&rt, "Auto-reconnect paused"), "the paused note is missing");

        let at = center_of(&rt, "printers-popover-use-1");
        click_at(&mut rt, at);
        assert_eq!(rt.state.preferred.as_deref(), Some("ML Printer_BLE"));
        assert_eq!(rt.state.preferred_kind, Some(protocol::Kind::Label));
    }

    #[test]
    fn scan_is_disabled_while_scanning() {
        let _guard = SettingsGuard::new();
        let mut rt = scene(|s| {
            s.scanning = true;
            s.status = "Already scanning".into();
            s.active_popover = Some(Popover::Printers);
        });
        settle(&mut rt);
        let scan = element_with(&rt, "printers-popover-scan");
        assert_eq!(scan.role, "button");
        assert_eq!(scan.label.as_deref(), Some("Scanning…"), "the Scan button must show it is busy while scanning");
        let status_before = rt.state.status.clone();
        let at = (scan.rect[0] + scan.rect[2] * 0.5, scan.rect[1] + scan.rect[3] * 0.5);
        click_at(&mut rt, at);
        assert!(rt.state.scanning, "pressing the disabled Scan cleared the scan flag");
        assert_eq!(rt.state.status, status_before, "a disabled Scan still called scan_printers");
    }

    #[test]
    fn app_settings_popover_shows_all_seven_palettes_with_names_and_switches_them() {
        let _guard = SettingsGuard::new();
        let mut rt = scene(|s| {
            s.active_popover = Some(Popover::App);
            s.palette = PaletteId::Discount;
        });
        settle(&mut rt);
        let panel = element_with(&rt, "app-settings-popover");
        assert_eq!(panel.rect[2], 300.0, "App settings popover is not 300 pt wide");
        assert_eq!(panel.radius, 12.0, "App settings popover radius must be 12");
        for id in PaletteId::ALL {
            let p = id.palette();
            assert!(has_text(&rt, p.name), "palette name {} is not visible", p.name);
            assert!(has_key(&rt, &format!("palette-chip-{}", id.id())), "palette chip {} is missing", p.name);
            assert!(has_key(&rt, &format!("palette-swatch-{}", id.id())), "palette swatch {} is missing", p.name);
        }
        let at = center_of(&rt, "palette-chip-night");
        click_at(&mut rt, at);
        assert_eq!(rt.state.palette, PaletteId::Night, "the Night chip did not wear Night");
        assert_eq!(style::palette_id(), PaletteId::Night, "the palette table did not follow");
        let at = center_of(&rt, "palette-chip-halloween");
        click_at(&mut rt, at);
        assert_eq!(rt.state.palette, PaletteId::Halloween);
        assert_eq!(style::palette_id(), PaletteId::Halloween);
    }

    #[test]
    fn ambient_fx_gallery_limit_and_group_by_date_controls_work() {
        let _guard = SettingsGuard::new();
        let mut rt = scene(|s| {
            s.active_popover = Some(Popover::App);
            s.fx_on = false;
            s.gallery_limit = 48;
            s.gallery.limit = 48;
            s.group_by_date = false;
            s.gallery.group_by_date = false;
        });
        settle(&mut rt);

        let at = center_of_where(&rt, "Ambient FX switch", |e| e.role == "switch" && e.label.as_deref() == Some("Ambient FX"));
        click_at(&mut rt, at);
        assert!(rt.state.fx_on, "the Ambient FX switch did not turn effects on");
        let at = center_of_where(&rt, "Ambient FX switch", |e| e.role == "switch" && e.label.as_deref() == Some("Ambient FX"));
        click_at(&mut rt, at);
        assert!(!rt.state.fx_on, "the Ambient FX switch did not turn effects off");

        let group = element_with(&rt, "popover-gallery-limit");
        let prefix = format!("{}/", group.path);
        let seg = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.path.starts_with(&prefix) && e.key.as_deref() == Some("segment2"))
            .expect("no 120 segment in the gallery limit control");
        assert_eq!(seg.label.as_deref(), Some("120"));
        let at = (seg.rect[0] + seg.rect[2] * 0.5, seg.rect[1] + seg.rect[3] * 0.5);
        click_at(&mut rt, at);
        assert_eq!(rt.state.gallery.limit, 120, "clicking 120 did not set the gallery limit");
        assert_eq!(rt.state.gallery_limit, 120);

        let at = center_of_where(&rt, "Group by date switch", |e| e.role == "switch" && e.label.as_deref() == Some("Group by date"));
        click_at(&mut rt, at);
        assert!(rt.state.group_by_date, "the Group by date switch did not turn on");
        assert!(rt.state.gallery.group_by_date, "the gallery did not follow group by date");
    }
}
