//! The popovers and status indicators: printer device cards, battery, signal and palette chips.

use rune::tok::type_;
use rune::{Color, El, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Switch, glyphs};
use crate::app::{App, Link};
use crate::protocol;
use crate::style::{self, amber, coral, dim, ink, mint, panel, red};
use crate::voice;

use super::top_bar::ATELIER_BAR_H;
use super::{ROW_GAP, kit, caption, choice_fit, segmented_press_over};

/// The battery as a gauge: a rounded body with a cap on its right, filled from the left by the
/// charge — mint above 30 %, amber down to 15 %, red below. Only the outline when the printer has
/// not said.
pub(crate) fn battery_gauge(battery: Option<u8>) -> El {
    const W: f32 = 22.0;
    const H: f32 = 11.0;
    let color = match battery {
        Some(b) if b > 30 => mint(),
        Some(b) if b >= 15 => amber(),
        Some(_) => red(),
        None => dim(),
    };
    let mut body = el().size(W, H).radius(3.0).border(1.0, color.alpha(if battery.is_some() { 0.9 } else { 0.45 }));
    if let Some(b) = battery {
        // Inside the 1 pt border: 18 pt of room for the charge to fill.
        let fill = (18.0 * b.min(100) as f32 / 100.0).max(1.0);
        body = body.child(el().absolute(2.0, 2.0).size(fill, H - 4.0).radius(1.5).fill(color));
    }
    row()
        .gap(1.5)
        .center_y()
        .child(body)
        .child(el().size(2.0, 4.5).radius(1.0).fill(color.alpha(if battery.is_some() { 0.8 } else { 0.3 })))
}

/// How many bars of signal `rssi` is worth, out of four: good from −55 dBm, fair from −70, weak
/// from −82, one bar below that, none when the printer has not said.
pub(crate) fn signal_bars(rssi: Option<i16>) -> u8 {
    match rssi {
        None => 0,
        Some(r) if r >= -55 => 4,
        Some(r) if r >= -70 => 3,
        Some(r) if r >= -82 => 2,
        Some(_) => 1,
    }
}

/// Four bars of reception, growing to the right; the one not earned stay drawn, dimmed, so the
/// gauge always has its scale. The dBm itself is spelled out on the printer device cards.
pub(crate) fn signal(rssi: Option<i16>) -> El {
    let lit = signal_bars(rssi);
    let hue = match lit {
        4 | 3 => mint(),
        2 => amber(),
        1 => red(),
        _ => dim(),
    };
    let mut r = row().gap(1.5).center_y().h(12.0);
    for i in 0..4u8 {
        let h = 4.0 + 2.4 * i as f32;
        r = r.child(el().size(2.5, h).radius(1.0).fill(if i < lit { hue } else { Color::WHITE.alpha(0.18) }));
    }
    r
}

/// True when the connected device is the label printer: the app can see it and talk to it, but
/// pocket tickets cannot be printed on it. One source of truth: the same check the print path
/// uses (`on_a_label_printer`), plus the link being actually up.
pub(crate) fn label_online(s: &App) -> bool {
    matches!(s.link, Link::Online(_)) && s.on_a_label_printer()
}

/// "Mini Pocket Printer_BLE · pocket printer · A2Y · V1.06LY · -51 dBm" once the printer has
/// answered: which device it is first, then what it is, then what it said (the signal arrives
/// with the connection, the model and firmware with their queries).
pub(crate) fn device_line(s: &App) -> Option<String> {
    let mut parts = Vec::new();
    if let Link::Online(name) = &s.link {
        parts.push(name.clone());
        // The kind says what the machine is, so two Tronic devices never look alike.
        if let Some(kind) = protocol::kind_of(name) {
            parts.push(voice::device_kind(kind).to_string());
        }
    }
    if let Some(m) = &s.info.model {
        parts.push(m.clone());
    }
    if let Some(f) = &s.info.firmware {
        parts.push(f.clone());
    }
    if let Some(rssi) = s.rssi {
        parts.push(format!("{rssi} dBm"));
    }
    // The paper query's reply format is undocumented, so the raw hex is not user-facing; show
    // nothing until it can be read as OK/empty.
    if parts.is_empty() { None } else { Some(parts.join(" · ")) }
}

/// Short label for a printer kind, shown under the device name. Kept for `printer_meta` below
/// (pinned by the ui/tests.rs meta test); the device cards draw the full kind name instead.
/// Dead in production by design, hence the allow.
#[allow(dead_code)]
pub(crate) fn device_kind_short(kind: protocol::Kind) -> &'static str {
    match kind {
        protocol::Kind::Label => "label",
        protocol::Kind::Pocket => "pocket",
    }
}

/// The small meta line under a discovered printer: kind and signal. Kept for the ui/tests.rs
/// meta test; the device cards draw kind and signal as separate texts (the top-bar popover
/// test pins those exact words). Dead in production by design, hence the allow.
#[allow(dead_code)]
pub(crate) fn printer_meta(kind: protocol::Kind, rssi: Option<i16>) -> String {
    match rssi {
        Some(r) => format!("{} · {r} dBm", device_kind_short(kind)),
        None => device_kind_short(kind).to_string(),
    }
}

// ---- Atelier popovers (lot 1) ------------------------------------------------

/// Width of the Printers popover, fixed by the Atelier design.
pub(crate) const PRINTERS_POPOVER_W: f32 = 320.0;

/// Width of the App Settings popover, fixed by the Atelier design.
pub(crate) const APP_POPOVER_W: f32 = 300.0;

/// Top of a top-bar popover: the window's 24 pt padding, the Atelier bar and an 8 pt gap below it.
const POPOVER_TOP: f32 = 24.0 + ATELIER_BAR_H + 8.0;

/// Right inset of a top-bar popover, flush with the body's 24 pt padding.
const POPOVER_RIGHT: f32 = 24.0;

/// A reusable click-outside backdrop for a popover panel: a transparent full-window scrim under
/// the panel closes whichever popover is open. Presses on the panel itself never reach the scrim,
/// so controls inside stay live and a press on the panel's own surface leaves it open.
#[allow(dead_code)]
pub(super) fn popover_backdrop(panel: El) -> El {
    el()
        .key("popover-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(rune_kit::scrim("popover-backdrop", |s: &mut App| s.close_popover()))
        .child(panel)
}

/// The small close cross every top-bar popover shares: a 36 pt target with the accessible name
/// "Close", washed in the kit's hover/pressed colours while the pointer is on it or pressing.
fn popover_close_button(key: &str) -> El {
    row()
        .key(key)
        .role("button")
        .label("Close")
        .help("Close")
        .focusable(true)
        .size(36.0, 36.0)
        .center()
        .radius(10.0)
        // Tactile wash: Rune draws the press colour over the hover colour, so the press is
        // pre-compensated (segmented_press_over, common.rs) and lands exactly on pressed.
        .hover(kit().c.hover)
        .press(segmented_press_over(kit().c.hover, kit().c.pressed))
        .on_press(|s: &mut App| s.close_popover())
        .child(icon(&glyphs::CLOSE, 14.0).color(dim()).a11y_hidden())
}

/// How a printer kind is spelled in the Printers popover.
pub(crate) fn kind_display(kind: protocol::Kind) -> &'static str {
    match kind {
        protocol::Kind::Pocket => "Pocket 58mm",
        protocol::Kind::Label => "Label DP-L13",
    }
}

/// What the auto-reconnect ticker will do next, in one plain sentence.
fn auto_reconnect_note(s: &App) -> &'static str {
    if !s.auto_connect {
        "Auto-reconnect off."
    } else if s.user_disconnected {
        "Auto-reconnect paused. Choose a printer to reconnect."
    } else if matches!(s.link, Link::Online(_)) {
        "Auto-reconnect on: reconnects if the link drops."
    } else if matches!(s.link, Link::Connecting) {
        "Auto-reconnect on: trying to reach the printer."
    } else {
        "Auto-reconnect on: connects to the first printer found."
    }
}

/// The connected card's meta pieces: kind, signal, then what the printer itself said (model,
/// firmware, battery), in that order, drawn as separate small texts. Pieces it has not
/// reported are left out, so a label printer never shows a battery dash where its battery
/// simply is not read.
fn connected_meta(s: &App, kind: Option<protocol::Kind>, rssi: Option<i16>) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(kind) = kind {
        parts.push(kind_display(kind).to_string());
    }
    if let Some(rssi) = rssi {
        parts.push(format!("{rssi} dBm"));
    }
    if let Some(model) = &s.info.model {
        parts.push(model.clone());
    }
    if let Some(firmware) = &s.info.firmware {
        parts.push(firmware.clone());
    }
    if let Some(battery) = s.battery {
        parts.push(format!("{battery}%"));
    }
    parts
}

/// The live link as a device card: blue border, its name and meta, with Disconnect inline so
/// the way off is always on the card itself. Built once per popover build, from the discovered
/// entry when the scan has it and from the link alone when it has not.
fn connected_card(s: &App, name: &str, kind: Option<protocol::Kind>, rssi: Option<i16>) -> El {
    let mut names = col()
        .gap(2.0)
        .grow(1.0)
        .min_w(0.0)
        .child(text(name.to_string()).font(type_::BODY).color(ink()).wrap());
    // The meta pieces wrap inside the name column: beside Disconnect there is room for only
    // two or three of them per line in the fully-reported state, and a single nowrap row ran
    // under the button instead of giving the card another line.
    let mut meta_row = row()
        .gap(6.0)
        .center_y()
        .flex_wrap()
        .child(text("Connected".to_string()).font(type_::LABEL).color(style::linked()));
    for piece in connected_meta(s, kind, rssi) {
        meta_row = meta_row.child(text(piece).font(type_::LABEL).color(dim()).truncate().min_w(0.0));
    }
    names = names.child(meta_row);
    row()
        .key("printers-popover-connected-card")
        .w_full()
        .gap(ROW_GAP)
        .center_y()
        .padding(10.0)
        .radius(10.0)
        .fill(Color::WHITE.alpha(0.04))
        .border(1.0, style::linked().alpha(0.6))
        .child(names)
        .child(
            Button::new("Disconnect")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut App| s.disconnect())
                .build(kit())
                .key("printers-popover-disconnect"),
        )
}

/// One other discovered printer as a device card: name and meta on the left, Use inline.
/// Pressing Use runs the same prefer-and-connect the old rows did.
fn device_card(index: usize, d: &crate::ble::PrinterInfo) -> El {
    let name = d.name.clone();
    let kind = d.kind;
    let mut meta = row().gap(6.0).center_y().flex_wrap().child(
        text(kind_display(d.kind).to_string())
            .key(format!("printers-popover-kind-{index}"))
            .font(type_::LABEL)
            .color(dim())
            .truncate()
            .min_w(0.0),
    );
    if let Some(rssi) = d.rssi {
        meta = meta.child(
            text(format!("{rssi} dBm"))
                .key(format!("printers-popover-rssi-{index}"))
                .font(type_::LABEL)
                .color(dim())
                .truncate()
                .min_w(0.0),
        );
    }
    row()
        .key(format!("printers-popover-card-{index}"))
        .w_full()
        .gap(ROW_GAP)
        .center_y()
        .padding(10.0)
        .radius(10.0)
        .fill(Color::WHITE.alpha(0.04))
        .border(1.0, style::control_border())
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .child(text(name.clone()).font(type_::BODY).color(ink()).wrap())
                .child(meta),
        )
        .child(
            Button::new("Use")
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut App| s.prefer(&name, kind))
                .build(kit())
                .key(format!("printers-popover-use-{index}")),
        )
}

/// The Printers popover: anchored top-right below the Atelier bar. It carries the Scan key, a
/// close cross, one device card per printer (the live link first, blue-bordered with Disconnect
/// inline; every other discovered device with Use), and one quiet auto-reconnect line under a
/// hairline. The old stacked status lines (Connected / Choice / the reconnect note / the device
/// line) all said the same link four ways; the cards say it once.
#[allow(dead_code)]
pub(super) fn printers_popover(s: &App) -> El {
    let scan_label = if s.scanning { "Scanning…" } else { "Scan" };
    let scan = Button::new(scan_label)
        .variant(ButtonVariant::Ghost)
        .disabled(s.scanning)
        .on_press(|s: &mut App| s.scan_printers())
        .build(kit())
        .key("printers-popover-scan");
    let head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(caption("Printers"))
        .child(row().grow(1.0))
        .child(scan)
        .child(popover_close_button("printers-popover-close"));

    let connected_name = match &s.link {
        Link::Online(name) => Some(name.as_str()),
        _ => None,
    };
    let mut list = col().key("printers-popover-list").w_full().gap(ROW_GAP);
    if let Some(name) = connected_name {
        // The live device first, from its discovered entry when the scan has it and from the
        // link alone when it has not, so Disconnect is reachable either way, exactly once.
        let found = s.discovered.iter().find(|d| d.name == name);
        let (kind, rssi) = match found {
            Some(d) => (Some(d.kind), d.rssi.or(s.rssi)),
            None => (protocol::kind_of(name), s.rssi),
        };
        list = list.child(connected_card(s, name, kind, rssi));
    }
    for (i, d) in s.discovered.iter().enumerate() {
        if connected_name == Some(d.name.as_str()) {
            continue;
        }
        list = list.child(device_card(i, d));
    }
    if s.discovered.is_empty() && connected_name.is_none() {
        let note = if s.scanning { "Scanning…" } else { "No printer found yet. Press Scan." };
        list = list.child(text(note.to_string()).font(type_::LABEL).color(dim()).wrap());
    }
    // One quiet footer line under a hairline: what auto-reconnect will do next. It is the only
    // place that sentence is said now.
    let footer = col()
        .w_full()
        .gap(6.0)
        .child(row().key("printers-popover-hairline").w_full().h(1.0).fill(Color::WHITE.alpha(0.08)))
        .child(
            text(auto_reconnect_note(s).to_string())
                .key("printers-popover-reconnect")
                .font(type_::LABEL)
                .color(dim())
                .wrap(),
        );

    col()
        .key("printers-popover")
        .role("dialog")
        .label("Printers")
        .pin(None, Some(POPOVER_TOP), Some(POPOVER_RIGHT), None)
        .w(PRINTERS_POPOVER_W)
        .padding(16.0)
        .gap(10.0)
        .radius(12.0)
        .fill(panel())
        .border(1.0, style::control_border())
        .shadow(16.0, 40.0, Color::BLACK.alpha(0.45))
        .on_press(|_: &mut App| {})
        .child(head)
        .child(list)
        .child(footer)
}

/// One palette in the App Settings popover: a swatch (palette background with its accent dot)
/// AND the visible palette name, so the choice is never a colour-only guess.
fn palette_name_chip(s: &App, id: style::PaletteId) -> El {
    let p = id.palette();
    let on = s.palette == id;
    let swatch = row()
        .key(format!("palette-swatch-{}", id.id()))
        .size(22.0, 22.0)
        .radius(6.0)
        .center()
        .fill(style::rgb(p.bg_top))
        .border(1.0, Color::WHITE.alpha(0.22))
        .child(
            el()
                .key(format!("palette-accent-{}", id.id()))
                .size(8.0, 8.0)
                .radius(4.0)
                .fill(style::rgb(p.accent)),
        );
    row()
        .key(format!("palette-chip-{}", id.id()))
        .role("button")
        .label(p.name.to_string())
        .help(p.name.to_string())
        .focusable(true)
        .focus_selected(on)
        .grow(1.0)
        .min_w(0.0)
        .h(36.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(10.0)
        .fill(if on { coral().alpha(0.14) } else { Color::TRANSPARENT })
        .border(if on { 2.0 } else { 1.0 }, if on { coral() } else { style::control_border() })
        // Same tactile hover/press wash as the close cross: press pre-compensated over hover.
        .hover(kit().c.hover)
        .press(segmented_press_over(kit().c.hover, kit().c.pressed))
        .on_press(move |s: &mut App| s.set_palette(id))
        .child(swatch)
        .child(
            text(p.name.to_string())
                .key(format!("palette-name-{}", id.id()))
                .font(if on { rune::TextStyle::new(12.0, 600.0) } else { type_::LABEL })
                .color(if on { ink() } else { dim() })
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
}

/// All seven palettes from PaletteId::ALL in a two-column grid of named chips.
fn palette_name_grid(s: &App) -> El {
    let mut grid = col().key("palette-name-grid").w_full().gap(8.0);
    for pair in style::PaletteId::ALL.chunks(2) {
        let mut line = row().w_full().gap(8.0);
        for &id in pair {
            line = line.child(palette_name_chip(s, id));
        }
        if pair.len() == 1 {
            line = line.child(row().grow(1.0));
        }
        grid = grid.child(line);
    }
    grid
}

/// One named switch row of the App Settings popover.
fn popover_switch_row(key: &str, title: &str, checked: bool, toggle: impl Fn(&mut App) + 'static) -> El {
    row()
        .key(key)
        .w_full()
        .gap(ROW_GAP)
        .center_y()
        .child(text(title.to_string()).font(type_::BODY).color(ink()).grow(1.0).min_w(0.0))
        .child(Switch::new(checked).label(title).hide_label().on_toggle(toggle).build(kit()))
}

/// The App Settings popover: anchored top-right below the Atelier bar. It carries all seven
/// palettes as named chips in two columns, Ambient FX, Gallery pictures and Group by date.
#[allow(dead_code)]
pub(super) fn app_settings_popover(s: &App) -> El {
    let head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(caption("App settings"))
        .child(row().grow(1.0))
        .child(popover_close_button("app-settings-popover-close"));
    let palette_section = col()
        .w_full()
        .gap(6.0)
        .child(caption("Colour"))
        .child(palette_name_grid(s));
    let fx_row = popover_switch_row("app-popover-fx", "Ambient FX", s.fx_on, |s: &mut App| s.set_effects(!s.fx_on));
    let gallery_limit = choice_fit(
        &["48", "96", "240"],
        [48usize, 96, 240].iter().position(|&n| n == s.gallery.limit),
        |s, i| {
            s.set_gallery_limit([48, 96, 240][i]);
        },
    )
    .key("popover-gallery-limit");
    let gallery_section = col()
        .w_full()
        .gap(4.0)
        .child(text("Gallery pictures".to_string()).font(type_::LABEL).color(dim()))
        .child(gallery_limit);
    let group_row = popover_switch_row("app-popover-group-date", "Group by date", s.group_by_date, |s: &mut App| s.set_group_by_date(!s.group_by_date));

    col()
        .key("app-settings-popover")
        .role("dialog")
        .label("App settings")
        .pin(None, Some(POPOVER_TOP), Some(POPOVER_RIGHT), None)
        .w(APP_POPOVER_W)
        .padding(16.0)
        .gap(12.0)
        .radius(12.0)
        .fill(panel())
        .border(1.0, style::control_border())
        .shadow(16.0, 40.0, Color::BLACK.alpha(0.45))
        .on_press(|_: &mut App| {})
        .child(head)
        .child(palette_section)
        .child(fx_row)
        .child(gallery_section)
        .child(group_row)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Popover;
    use crate::ble::PrinterInfo;
    use crate::style::PaletteId;
    use rune::{El, col};

    struct Guard {
        _lock: std::sync::MutexGuard<'static, ()>,
        saved: crate::settings::Settings,
        old: PaletteId,
    }
    impl Guard {
        fn new() -> Self {
            let lock = crate::settings::SETTINGS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let saved = crate::settings::load();
            let old = style::palette_id();
            style::set_palette(PaletteId::Discount);
            Self { _lock: lock, saved, old }
        }
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            style::set_palette(self.old);
            crate::settings::save(&self.saved);
        }
    }

    fn view(s: &App, _cx: &mut rune::Cx<App>) -> El {
        let body = col()
            .w_full()
            .h_full()
            .padding(24.0)
            .gap(14.0)
            .gradient(style::bg_top(), style::bg_bottom())
            .child(row().key("top-bar").w_full().h(ATELIER_BAR_H));
        let overlays: Vec<El> = match s.active_popover {
            Some(Popover::Printers) => vec![popover_backdrop(printers_popover(s))],
            Some(Popover::App) => vec![popover_backdrop(app_settings_popover(s))],
            _ => Vec::new(),
        };
        rune_kit::root(body, overlays)
    }

    fn scene(setup: impl FnOnce(&mut App)) -> rune::Runtime<App> {
        let mut app = App::default();
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        app.images = Some(rune::ImageCache::new(waker));
        setup(&mut app);
        let mut rt = rune::Runtime::new(app, view, (1280.0, 940.0), rune::Env::new(false, 1.0));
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

    fn info(rt: &rune::Runtime<App>, key: &str) -> rune::ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element keyed {key}"))
    }

    fn center(rt: &rune::Runtime<App>, key: &str) -> (f32, f32) {
        let r = info(rt, key).rect;
        (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
    }

    fn click(rt: &mut rune::Runtime<App>, at: (f32, f32)) {
        rt.pointer_down(at.0, at.1);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(at.0, at.1);
        rt.frame(1.0 / 60.0);
        settle(rt);
    }

    fn has_text(rt: &rune::Runtime<App>, text: &str) -> bool {
        rt.elements().into_iter().any(|e| !e.exiting && e.opacity > 0.0 && e.text.as_deref() == Some(text))
    }

    fn count_key(rt: &rune::Runtime<App>, key: &str) -> usize {
        rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref() == Some(key)).count()
    }

    #[test]
    fn kind_display_names_both_printers_and_auto_reconnect_note_tracks_state() {
        assert_eq!(kind_display(protocol::Kind::Pocket), "Pocket 58mm");
        assert_eq!(kind_display(protocol::Kind::Label), "Label DP-L13");
        let mut s = App::default();
        s.auto_connect = true;
        s.link = Link::Offline;
        s.user_disconnected = false;
        assert!(auto_reconnect_note(&s).contains("first printer"));
        s.link = Link::Connecting;
        assert!(auto_reconnect_note(&s).contains("trying"));
        s.link = Link::Online("Mini Pocket Printer_BLE".into());
        assert!(auto_reconnect_note(&s).contains("link drops"));
        s.user_disconnected = true;
        assert!(auto_reconnect_note(&s).contains("paused"));
        s.auto_connect = false;
        assert_eq!(auto_reconnect_note(&s), "Auto-reconnect off.");
    }

    #[test]
    fn popovers_are_pinned_top_right_below_the_bar_with_the_fixed_widths() {
        let _guard = Guard::new();
        let mut rt = scene(|s| s.active_popover = Some(Popover::Printers));
        settle(&mut rt);
        let p = info(&rt, "printers-popover");
        assert_eq!(p.rect[2], PRINTERS_POPOVER_W);
        assert_eq!(PRINTERS_POPOVER_W, 320.0);
        assert_eq!(p.radius, 12.0);
        assert_eq!(p.fill, style::panel(), "the panel fill is not the palette panel token");
        assert!(p.rect[1] >= 24.0 + ATELIER_BAR_H, "Printers popover is not below the top bar: {:?}", p.rect);
        assert!((p.rect[0] + p.rect[2] - (1280.0 - 24.0)).abs() <= 1.0, "Printers popover is not flush top-right: {:?}", p.rect);
        assert!(has_text(&rt, "PRINTERS"));
        assert!(has_text(&rt, "No printer found yet. Press Scan."));
        assert!(!has_text(&rt, "No printer connected"), "the old stacked status lines are gone");

        let mut rt = scene(|s| s.active_popover = Some(Popover::App));
        settle(&mut rt);
        let a = info(&rt, "app-settings-popover");
        assert_eq!(a.rect[2], APP_POPOVER_W);
        assert_eq!(APP_POPOVER_W, 300.0);
        assert_eq!(a.radius, 12.0);
        assert_eq!(a.fill, style::panel());
        assert!(a.rect[1] >= 24.0 + ATELIER_BAR_H);
        assert!((a.rect[0] + a.rect[2] - (1280.0 - 24.0)).abs() <= 1.0);
    }

    #[test]
    fn printers_popover_scan_use_and_close_buttons_act() {
        let _guard = Guard::new();
        let mut rt = scene(|s| {
            s.active_popover = Some(Popover::Printers);
            s.discovered = vec![PrinterInfo { name: "Mini Pocket Printer_BLE".into(), kind: protocol::Kind::Pocket, rssi: Some(-44) }];
            s.scanning = false;
        });
        settle(&mut rt);
        assert!(has_text(&rt, "Mini Pocket Printer_BLE"));
        assert!(has_text(&rt, "Pocket 58mm"));
        assert!(has_text(&rt, "-44 dBm"));
        let at = center(&rt, "printers-popover-use-0");
        click(&mut rt, at);
        assert_eq!(rt.state.preferred.as_deref(), Some("Mini Pocket Printer_BLE"));
        assert_eq!(rt.state.preferred_kind, Some(protocol::Kind::Pocket));

        rt.state.scanning = false;
        rt.state.status = "Not connected".into();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        let at = center(&rt, "printers-popover-scan");
        click(&mut rt, at);
        assert_eq!(rt.state.status, "Looking for printers…");

        let at = center(&rt, "printers-popover-close");
        click(&mut rt, at);
        assert_eq!(rt.state.active_popover, None);
    }

    #[test]
    fn app_settings_popover_palette_chips_show_swatch_and_name_and_switch() {
        let _guard = Guard::new();
        let mut rt = scene(|s| {
            s.active_popover = Some(Popover::App);
            s.palette = PaletteId::Discount;
        });
        settle(&mut rt);
        for id in PaletteId::ALL {
            let p = id.palette();
            assert!(has_text(&rt, p.name), "missing visible palette name {}", p.name);
            assert_eq!(info(&rt, &format!("palette-swatch-{}", id.id())).fill, style::rgb(p.bg_top));
            assert_eq!(info(&rt, &format!("palette-accent-{}", id.id())).fill, style::rgb(p.accent));
        }
        let at = center(&rt, "palette-chip-matrix");
        click(&mut rt, at);
        assert_eq!(rt.state.palette, PaletteId::Matrix);
        assert_eq!(style::palette_id(), PaletteId::Matrix);
        assert_eq!(rt.state.active_popover, Some(Popover::App), "switching palette closed the popover");
    }

    #[test]
    fn printers_popover_connected_card_carries_disconnect_inline() {
        let _guard = Guard::new();
        let mut rt = scene(|s| {
            s.active_popover = Some(Popover::Printers);
            s.link = Link::Online("Mini Pocket Printer_BLE".into());
            s.discovered = vec![PrinterInfo { name: "Mini Pocket Printer_BLE".into(), kind: protocol::Kind::Pocket, rssi: Some(-51) }];
            s.rssi = Some(-51);
            s.info.model = Some("A2Y".into());
            s.info.firmware = Some("V1.06LY".into());
            s.battery = Some(80);
        });
        settle(&mut rt);
        let card_el = info(&rt, "printers-popover-connected-card");
        assert_eq!(card_el.radius, 10.0, "the connected card is not a radius-10 device card");
        assert_eq!(card_el.fill, Color::WHITE.alpha(0.04));
        assert!(has_text(&rt, "Mini Pocket Printer_BLE"), "the connected card lost the device name");
        let meta = connected_meta(&rt.state, Some(protocol::Kind::Pocket), Some(-51));
        assert!(meta.iter().all(|piece| has_text(&rt, piece)), "a meta piece is not drawn: {meta:?}");
        assert!(has_text(&rt, "Connected"), "the connected card lost its Connected marker");
        assert!(has_text(&rt, "Pocket 58mm") && has_text(&rt, "-51 dBm") && has_text(&rt, "A2Y") && has_text(&rt, "80%"));
        // In the fully-reported state every meta piece stays inside the card, whole, and
        // clear of Disconnect: the row wraps within the name column instead of overflowing.
        let card = info(&rt, "printers-popover-connected-card").rect;
        let disconnect = info(&rt, "printers-popover-disconnect").rect;
        let pieces: Vec<String> = std::iter::once("Connected".to_string()).chain(meta.iter().cloned()).collect();
        for piece in &pieces {
            let el = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(piece.as_str()))
                .unwrap_or_else(|| panic!("no meta text {piece:?}"));
            assert!(el.rect[0] >= card[0] - 0.75
                && el.rect[1] >= card[1] - 0.75
                && el.rect[0] + el.rect[2] <= card[0] + card[2] + 0.75
                && el.rect[1] + el.rect[3] <= card[1] + card[3] + 0.75,
                "meta piece {piece:?} {:?} leaves the card {:?}", el.rect, card);
            assert!(el.visible[2] >= el.rect[2] - 0.75 && el.visible[3] >= el.rect[3] - 0.75,
                "meta piece {piece:?} is clipped: rect {:?} visible {:?}", el.rect, el.visible);
            assert!(el.rect[0] + el.rect[2] <= disconnect[0] + 0.75,
                "meta piece {piece:?} {:?} runs under Disconnect {:?}", el.rect, disconnect);
        }
        assert_eq!(count_key(&rt, "printers-popover-use-0"), 0, "the connected device also got a Use button");
        let at = center(&rt, "printers-popover-disconnect");
        click(&mut rt, at);
        assert!(rt.state.user_disconnected, "the inline Disconnect did not run disconnect()");
    }

    #[test]
    fn printers_popover_fallback_connected_card_when_discovered_is_empty() {
        let _guard = Guard::new();
        let mut rt = scene(|s| {
            s.active_popover = Some(Popover::Printers);
            s.link = Link::Online("ML Printer_BLE".into());
            s.discovered = Vec::new();
            s.rssi = Some(-60);
            s.info.model = Some("DP-L13".into());
        });
        settle(&mut rt);
        assert_eq!(count_key(&rt, "printers-popover-connected-card"), 1, "the fallback must build exactly one connected card");
        assert_eq!(count_key(&rt, "printers-popover-disconnect"), 1, "the fallback card must carry exactly one Disconnect");
        assert!(has_text(&rt, "ML Printer_BLE"), "the fallback card lost the linked name");
        let meta = connected_meta(&rt.state, protocol::kind_of("ML Printer_BLE"), Some(-60));
        assert!(meta.iter().any(|piece| piece == "Label DP-L13"), "the fallback meta lost the kind: {meta:?}");
        assert!(has_text(&rt, "Label DP-L13") && has_text(&rt, "Connected"), "the fallback card lost its meta");
        assert!(!has_text(&rt, "No printer found yet. Press Scan."), "the empty-scan note contradicts the live card");
        let at = center(&rt, "printers-popover-disconnect");
        click(&mut rt, at);
        assert!(rt.state.user_disconnected, "the fallback Disconnect did not run disconnect()");
    }

    #[test]
    fn printers_popover_use_button_on_another_device_runs_prefer() {
        let _guard = Guard::new();
        let mut rt = scene(|s| {
            s.active_popover = Some(Popover::Printers);
            s.link = Link::Online("Mini Pocket Printer_BLE".into());
            s.discovered = vec![
                PrinterInfo { name: "Mini Pocket Printer_BLE".into(), kind: protocol::Kind::Pocket, rssi: Some(-51) },
                PrinterInfo { name: "ML Printer_BLE".into(), kind: protocol::Kind::Label, rssi: Some(-70) },
            ];
        });
        settle(&mut rt);
        assert!(has_text(&rt, "ML Printer_BLE"), "the other device card lost its name");
        assert!(has_text(&rt, "Label DP-L13") && has_text(&rt, "-70 dBm"), "the other device card lost its meta");
        let card_el = info(&rt, "printers-popover-card-1");
        assert_eq!(card_el.radius, 10.0, "the other device card is not radius 10");
        let at = center(&rt, "printers-popover-use-1");
        click(&mut rt, at);
        assert_eq!(rt.state.preferred.as_deref(), Some("ML Printer_BLE"), "Use did not prefer the other device");
        assert_eq!(rt.state.preferred_kind, Some(protocol::Kind::Label));
    }

    #[test]
    fn printers_popover_footer_says_reconnect_once_and_no_old_status_lines() {
        let _guard = Guard::new();
        let mut rt = scene(|s| {
            s.active_popover = Some(Popover::Printers);
            s.link = Link::Online("Mini Pocket Printer_BLE".into());
            s.preferred = Some("Mini Pocket Printer_BLE".into());
            s.discovered = vec![PrinterInfo { name: "Mini Pocket Printer_BLE".into(), kind: protocol::Kind::Pocket, rssi: Some(-51) }];
            s.rssi = Some(-51);
            s.info.model = Some("A2Y".into());
            s.battery = Some(80);
        });
        settle(&mut rt);
        let note = auto_reconnect_note(&rt.state);
        let notes = rt.elements().into_iter().filter(|e| !e.exiting && e.text.as_deref() == Some(note)).count();
        assert_eq!(notes, 1, "the reconnect note is said {notes} times, expected once");
        let _hairline = info(&rt, "printers-popover-hairline");
        assert!(!has_text(&rt, "Connected: Mini Pocket Printer_BLE"), "the old Connected line is still drawn");
        assert!(!has_text(&rt, "Choice: Mini Pocket Printer_BLE"), "the old Choice line is still drawn");
        let line = device_line(&rt.state).expect("a device line the old status block would have drawn");
        assert!(!has_text(&rt, &line), "the old device_line status line is still drawn");
    }

    #[test]
    fn popover_backdrop_closes_outside_and_leaves_panel_presses_alone() {
        let _guard = Guard::new();
        let mut rt = scene(|s| {
            s.active_popover = Some(Popover::App);
            s.palette = PaletteId::Discount;
        });
        settle(&mut rt);
        let at = center(&rt, "palette-chip-night");
        click(&mut rt, at);
        assert_eq!(rt.state.active_popover, Some(Popover::App), "a press inside the panel must not dismiss it");
        assert_eq!(rt.state.palette, PaletteId::Night);
        click(&mut rt, (20.0, 600.0));
        assert_eq!(rt.state.active_popover, None, "a press outside the panel must close the popover");
    }
}
