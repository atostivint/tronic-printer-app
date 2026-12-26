//! The popovers and status indicators: printers panel, status pill, battery, signal, palette chips.

use rune::tok::type_;
use rune::{Color, El, col, el, row, text};
use rune_kit::{Button, ButtonVariant};
use crate::app::{App, Link};
use crate::protocol;
use crate::style::{self, amber, dim, ink, mint, red};
use crate::voice;

use super::{ROW_GAP, ICON_PITCH, kit, caption, card, hit_area};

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
