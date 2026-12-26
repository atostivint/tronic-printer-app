//! The popovers and status indicators: printers panel, status pill, battery, signal, palette chips.

use rune::tok::type_;
use rune::{Color, El, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Switch, glyphs};
use crate::app::{App, Link};
use crate::protocol;
use crate::style::{self, amber, coral, dim, ink, mint, panel, red};
use crate::voice;

use super::top_bar::ATELIER_BAR_H;
use super::{ROW_GAP, ICON_PITCH, kit, caption, card, choice_fit, hit_area};

/// The connection pill: the battery gauge, its percentage and the four signal bars.
pub(crate) const PILL_W: f32 = 158.0;

pub(crate) const PILL_H: f32 = 28.0;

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
/// gauge always has its scale. The dBm itself stays in the pill's tooltip.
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

/// The connection pill: the battery gauge, its percentage and the signal's bars, or the link's
/// state when there is nothing to show yet. Pressing it looks for the printer, or lets it go. The
/// tooltip keeps what the bar's chip used to say: model, firmware and signal.
pub(crate) fn status_pill(s: &App, bare: bool) -> El {
    let label = match &s.link {
        Link::Offline => "Offline".to_string(),
        Link::Connecting => "Connecting…".to_string(),
        // The label printer's battery is never read: a dash would read like a dead machine.
        Link::Online(_) if label_online(s) => "label".to_string(),
        Link::Online(_) => match s.battery {
            Some(b) => format!("{b}%"),
            None => "—".to_string(),
        },
    };
    let help = match &s.link {
        Link::Offline => "Press to look for the printer".to_string(),
        Link::Connecting => "Looking for the printer".to_string(),
        // A label printer shows its device line too, so the user keeps the model, firmware and
        // signal even though this app cannot print on it.
        Link::Online(_) if label_online(s) => match device_line(s) {
            Some(line) => format!("{line}\n{}", voice::label_unprintable()),
            None => voice::label_unprintable().to_string(),
        },
        Link::Online(_) => device_line(s).unwrap_or_else(|| "Press to disconnect".into()),
    };
    row()
        .key("status-pill")
        .role("button")
        .label(format!("Printer: {label}"))
        .focusable(true)
        .w(PILL_W)
        .h(PILL_H)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(PILL_H / 2.0)
        .fill(if bare { Color::TRANSPARENT } else { Color::BLACK.alpha(0.55) })
        .border(if bare { 0.0 } else { 1.0 }, Color::WHITE.alpha(if bare { 0.0 } else { 0.2 }))
        .child(battery_gauge(if matches!(s.link, Link::Online(_)) { s.battery } else { None }))
        .child(text(label).font(type_::LABEL).color(ink()).truncate().grow(1.0).min_w(0.0))
        .child(signal(s.rssi))
        .on_press(|s: &mut App| {
            match s.link.clone() {
                // Offline, the pill is the shortcut to the fix: open the printers panel and look
                // for printers, like the Scan key — not a blind connect that stops at "Choose a
                // printer" when none is picked yet.
                Link::Offline => {
                    s.printers_open = true;
                    s.scan_printers();
                }
                Link::Online(_) if !s.printing.is_busy() => s.disconnect(),
                _ => {}
            }
            s.touch();
        })
        .help(help)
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

/// Short label for a printer kind, shown under the device name.
pub(crate) fn device_kind_short(kind: protocol::Kind) -> &'static str {
    match kind {
        protocol::Kind::Label => "label",
        protocol::Kind::Pocket => "pocket",
    }
}

/// The small meta line under a discovered printer: kind and signal.
pub(crate) fn printer_meta(kind: protocol::Kind, rssi: Option<i16>) -> String {
    match rssi {
        Some(r) => format!("{} · {r} dBm", device_kind_short(kind)),
        None => device_kind_short(kind).to_string(),
    }
}

/// The list of printers in the drawer's Printer space: scan, then pick a device. There is no
/// "Automatic" row: the app only ever connects to the device named here.
pub(crate) fn printers_panel(s: &App) -> El {
    let scan_label = if s.scanning { "Scanning…" } else { "Scan" };
    let mut scan = Button::new(scan_label).on_press(|s: &mut App| s.scan_printers());
    if s.scanning {
        scan = scan.disabled(true);
    }
    let head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(caption("Printers"))
        .child(row().grow(1.0))
        .child(scan.build(kit()));

    let connected_name = match &s.link {
        Link::Online(name) => Some(name.as_str()),
        _ => None,
    };
    let status = col()
        .w_full()
        .gap(2.0)
        .child(
            text(match connected_name {
                Some(name) => format!("Connected: {name}"),
                None => "No printer connected".to_string(),
            })
            .font(type_::LABEL)
            .color(if connected_name.is_some() { ink() } else { dim() })
            .wrap(),
        )
        .child(
            text(match &s.preferred {
                Some(name) => format!("Choice: {name}"),
                None => "No printer chosen yet".to_string(),
            })
            .font(type_::LABEL)
            .color(dim())
            .wrap(),
        );

    let mut list = col().w_full().gap(ROW_GAP).child(status);

    if s.discovered.is_empty() {
        let note = if s.scanning { "Scanning…" } else { "No printer found yet. Press Scan." };
        list = list.child(text(note.to_string()).font(type_::LABEL).color(dim()).wrap());
    } else {
        for d in &s.discovered {
            let connected = connected_name == Some(d.name.as_str());
            let chosen = s.preferred.as_deref() == Some(&d.name);
            let name = d.name.clone();
            let kind = d.kind;
            let right: El = if connected {
                text("Connected".to_string()).font(type_::LABEL).color(style::linked())
            } else if chosen {
                text("In use".to_string()).font(type_::LABEL).color(ink())
            } else {
                Button::new("Use")
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut App| s.prefer(&name, kind))
                    .build(kit())
            };
            list = list.child(
                row()
                    .w_full()
                    .gap(ROW_GAP)
                    .center_y()
                    .child(
                        col()
                            .gap(2.0)
                            .grow(1.0)
                            .min_w(0.0)
                            .child(text(d.name.clone()).font(type_::BODY).color(if connected || chosen { ink() } else { dim() }).wrap())
                            .child(text(printer_meta(d.kind, d.rssi)).font(type_::LABEL).color(dim())),
                    )
                    .child(right),
            );
        }
    }

    card(col().w_full().gap(ROW_GAP).child(head).child(list))
}

/// A small row of round chips, one for each colour palette (its background with its accent in the
/// middle). The one being worn is outlined; its accent dot is dropped, so the border is its only
/// indicator — the window already wears that palette, and a dot plus a border would be two accents
/// in one control. A press wears a palette at once.
pub(crate) fn palette_chips(s: &App) -> El {
    let mut r = row().gap(6.0).center_y();
    for id in style::PaletteId::ALL {
        let p = id.palette();
        let on = s.palette == id;
        let dot = col()
            .key(format!("palette-dot-{}", id.id()))
            .size(10.0, 10.0)
            .radius(5.0)
            .fill(if on { Color::TRANSPARENT } else { style::rgb(p.accent) });
        let chip = col()
            .size(22.0, 22.0)
            .radius(11.0)
            .center()
            .fill(style::rgb(p.bg_top))
            .border(if on { 2.0 } else { 1.0 }, if on { ink() } else { Color::WHITE.alpha(0.25) })
            .child(dot)
            // 22 pt swatch with a 6 pt gap: a 28 pt hit box meets its neighbour exactly, so the
            // palette row is another honest 28 pt-pitch exception to DESIGN.md's 36 pt rule.
            .child(hit_area(
                format!("palette-{}", id.id()),
                p.name.to_string(), Some(p.name.to_string()),
                22.0, 22.0, (ICON_PITCH, ICON_PITCH),
                move |s: &mut App| s.set_palette(id),
            ));
        r = r.child(chip);
    }
    r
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
/// "Close".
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

/// One discovered printer row: its name, kind + signal metadata, and either a Use button (for
/// every device not connected right now) or the Connected badge for the live link.
fn printer_row(index: usize, d: &crate::ble::PrinterInfo, connected_name: Option<&str>) -> El {
    let connected = connected_name == Some(d.name.as_str());
    let name = d.name.clone();
    let kind = d.kind;
    let right: El = if connected {
        text("Connected".to_string()).font(type_::LABEL).color(style::linked())
    } else {
        Button::new("Use")
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut App| s.prefer(&name, kind))
            .build(kit())
            .key(format!("printers-popover-use-{index}"))
    };
    let mut meta = row().gap(6.0).center_y().child(
        text(kind_display(d.kind).to_string())
            .key(format!("printers-popover-kind-{index}"))
            .font(type_::LABEL)
            .color(dim()),
    );
    if let Some(rssi) = d.rssi {
        meta = meta.child(
            text(format!("{rssi} dBm"))
                .key(format!("printers-popover-rssi-{index}"))
                .font(type_::LABEL)
                .color(dim()),
        );
    }
    row()
        .key(format!("printers-popover-row-{index}"))
        .w_full()
        .gap(ROW_GAP)
        .center_y()
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .child(text(d.name.clone()).font(type_::BODY).color(ink()).wrap())
                .child(meta),
        )
        .child(right)
}

/// The Printers popover: anchored top-right below the Atelier bar. It carries the Scan key, a
/// close cross, the discovered printers (Pocket and Label with their kind and dBm), Use or
/// Disconnect for the current link, and what auto-reconnect will do next.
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
    let mut status_col = col()
        .gap(2.0)
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(match connected_name {
                Some(name) => format!("Connected: {name}"),
                None => "No printer connected".to_string(),
            })
            .font(type_::LABEL)
            .color(if connected_name.is_some() { ink() } else { dim() })
            .wrap(),
        )
        .child(
            text(match &s.preferred {
                Some(name) => format!("Choice: {name}"),
                None => "No printer chosen yet".to_string(),
            })
            .font(type_::LABEL)
            .color(dim())
            .wrap(),
        )
        .child(
            text(auto_reconnect_note(s).to_string())
                .key("printers-popover-reconnect")
                .font(type_::LABEL)
                .color(dim())
                .wrap(),
        );
    if let Some(line) = device_line(s) {
        status_col = status_col.child(text(line).font(type_::LABEL).color(dim()).wrap());
    }
    let mut status_row = row().w_full().gap(ROW_GAP).center_y().child(status_col);
    if matches!(s.link, Link::Online(_)) {
        status_row = status_row.child(
            Button::new("Disconnect")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut App| s.disconnect())
                .build(kit())
                .key("printers-popover-disconnect"),
        );
    }

    let mut list = col().w_full().gap(ROW_GAP).child(status_row);
    if s.discovered.is_empty() {
        let note = if s.scanning { "Scanning…" } else { "No printer found yet. Press Scan." };
        list = list.child(text(note.to_string()).font(type_::LABEL).color(dim()).wrap());
    } else {
        let mut rows = col().key("printers-popover-list").w_full().gap(ROW_GAP);
        for (i, d) in s.discovered.iter().enumerate() {
            rows = rows.child(printer_row(i, d, connected_name));
        }
        list = list.child(rows);
    }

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
        assert!(has_text(&rt, "No printer connected"));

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
