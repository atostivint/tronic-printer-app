//! The Codes settings card.

use rune::tok::type_;
use rune::{Color, El, col, row, text};
use crate::app::App;
use crate::render::{CodeKind, EcLevel};
use crate::style::{coral, dim, ink, panel};

use super::{SECTION_GAP, STRIP_GAP, card, choice_fit, kit, strip_item, strip_switch};

/// The Codes settings, on the strip under the paper. The code itself is typed on its sheet.
pub(crate) fn code_settings(s: &App) -> El {
    let o = s.code_opts;
    let kind_ix = CodeKind::ALL.iter().position(|k| *k == o.kind).unwrap_or(0);
    let ec_ix = EcLevel::ALL.iter().position(|e| *e == o.ec).unwrap_or(1);
    let mut out = row()
        .w_full()
        .gap(STRIP_GAP)
        .center_y()
        .flex_wrap()
        .child(strip_item(
            "Type",
            choice_fit(&CodeKind::ALL.map(CodeKind::label), Some(kind_ix), |s, i| {
                s.code_opts.kind = CodeKind::ALL[i];
                s.touch();
            }),
            true,
        ));
    if o.kind == CodeKind::Qr {
        out = out.child(strip_item(
            "Correction",
            choice_fit(&EcLevel::ALL.map(EcLevel::label), Some(ec_ix), |s, i| {
                s.code_opts.ec = EcLevel::ALL[i];
                s.touch();
            }),
            true,
        ));
    }
    out.child(strip_switch("Text underneath", o.caption, |s: &mut App| {
        s.code_opts.caption = !s.code_opts.caption;
        s.touch();
    }))
}

/// One named control on the compact Codes toolbar: a small label right beside its control,
/// content-sized so the toolbar wraps as a whole instead of stacking full-width rows.
fn inline_item(title: &str, control: El) -> El {
    row()
        .gap(8.0)
        .center_y()
        .child(text(title.to_string()).font(type_::LABEL).color(dim()))
        .child(control)
}

/// Compact inline controls for the Codes toolbar: the code type, the QR error-correction level
/// (only when the type is QR), and the caption switch. Mirrors the setters of `code_settings`.
pub(super) fn toolbar_controls(s: &App) -> El {
    let o = s.code_opts;
    let kind_ix = CodeKind::ALL.iter().position(|k| *k == o.kind).unwrap_or(0);
    let ec_ix = EcLevel::ALL.iter().position(|e| *e == o.ec).unwrap_or(1);
    let mut out = row()
        .gap(STRIP_GAP)
        .center_y()
        .flex_wrap()
        .child(inline_item(
            "Type",
            choice_fit(&CodeKind::ALL.map(CodeKind::label), Some(kind_ix), |s, i| {
                s.code_opts.kind = CodeKind::ALL[i];
                s.touch();
            }),
        ));
    if o.kind == CodeKind::Qr {
        out = out.child(inline_item(
            "Correction",
            choice_fit(&EcLevel::ALL.map(EcLevel::label), Some(ec_ix), |s, i| {
                s.code_opts.ec = EcLevel::ALL[i];
                s.touch();
            }),
        ));
    }
    out.child(strip_switch("Text underneath", o.caption, |s: &mut App| {
        s.code_opts.caption = !s.code_opts.caption;
        s.touch();
    }))
}

/// A ready-made payload for the Codes library. One click puts both the text and its code type
/// on the sheet, so a Wi-Fi QR or a retail barcode never starts from a blank field.
#[derive(Clone, Copy)]
struct CodeTemplate {
    key: &'static str,
    name: &'static str,
    detail: &'static str,
    kind: CodeKind,
    payload: &'static str,
}

const TEMPLATES: [CodeTemplate; 5] = [
    CodeTemplate {
        key: "code-template-wifi",
        name: "Wi-Fi network",
        detail: "QR · joins a network",
        kind: CodeKind::Qr,
        payload: "WIFI:T:WPA;S:MyNetwork;P:password;;",
    },
    CodeTemplate {
        key: "code-template-url",
        name: "Website URL",
        detail: "QR · opens a link",
        kind: CodeKind::Qr,
        payload: "https://",
    },
    CodeTemplate {
        key: "code-template-contact",
        name: "Contact card",
        detail: "QR · vCard contact",
        kind: CodeKind::Qr,
        payload: "BEGIN:VCARD\nVERSION:3.0\nN:Doe;Jane\nFN:Jane Doe\nTEL:+33123456789\nEND:VCARD",
    },
    CodeTemplate {
        key: "code-template-product",
        name: "Product barcode",
        detail: "EAN-13 · retail product",
        kind: CodeKind::Ean13,
        payload: "3017620422003",
    },
    CodeTemplate {
        key: "code-template-inventory",
        name: "Inventory tag",
        detail: "Code 128 · internal stock label",
        kind: CodeKind::Code128,
        payload: "TRONIC-001",
    },
];

/// One clickable template card. The kind it will pick is highlighted so the library shows what
/// the sheet is already using.
fn template_card(t: CodeTemplate, picked: bool) -> El {
    col()
        .key(t.key)
        .w_full()
        .role("button")
        .label(t.name)
        .focusable(true)
        .gap(2.0)
        .padding(10.0)
        .radius(12.0)
        .fill(if picked { coral().alpha(0.16) } else { panel() })
        .border(if picked { 2.0 } else { 1.0 }, if picked { coral() } else { Color::WHITE.alpha(0.08) })
        .hover(Color::WHITE.alpha(0.06))
        .on_press(move |s: &mut App| {
            s.code_text = rune::TextEdit::new(t.payload);
            s.code_opts.kind = t.kind;
            s.touch();
        })
        .child(text(t.name.to_string()).font(type_::BODY).color(ink()))
        .child(text(t.detail.to_string()).font(type_::LABEL).color(dim()).wrap())
}

/// What each code type accepts, shown under the templates so a bad payload is fixed before printing.
fn format_hint(kind: CodeKind) -> &'static str {
    match kind {
        CodeKind::Qr => "QR codes hold any text: a link, a Wi-Fi network or a contact card. Keep it short so the dots stay big and easy to scan.",
        CodeKind::Code128 => "Code 128 takes letters, digits and punctuation (ASCII). Good for inventory tags such as TRONIC-001.",
        CodeKind::Code39 => "Code 39 uses uppercase A-Z, digits 0-9 and - . space $ / + %. Lowercase letters are converted to uppercase.",
        CodeKind::Ean13 => "EAN-13 expects 12 or 13 digits. With 12 digits the check digit is added for you; a 13th digit must be the valid check digit.",
    }
}

/// The Codes library, beside the gallery: one-click templates and a format hint for the code type
/// currently chosen. Cards use the standard 12 pt radius and wrap their text at 280 pt.
pub(super) fn library_panel(s: &App) -> El {
    let mut templates = col().w_full().gap(8.0);
    for t in TEMPLATES {
        templates = templates.child(template_card(t, s.code_opts.kind == t.kind));
    }
    let kind = s.code_opts.kind;
    col()
        .w_full()
        .gap(SECTION_GAP)
        .child(card(
            col()
                .w_full()
                .gap(8.0)
                .child(text("Code templates".to_string()).font(type_::BODY).color(ink()))
                .child(text("Pick one to fill the sheet with a ready-made payload.".to_string()).font(type_::LABEL).color(dim()).wrap())
                .child(templates),
        ))
        .child(card(
            col()
                .w_full()
                .gap(4.0)
                .child(text(format!("Format hint · {}", kind.label())).font(type_::BODY).color(ink()))
                .child(text(format_hint(kind).to_string()).font(type_::LABEL).color(dim()).wrap()),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toolbar_view(s: &App, _cx: &mut rune::Cx<App>) -> El {
        row().w(700.0).padding(12.0).child(toolbar_controls(s))
    }

    fn library_view(s: &App, _cx: &mut rune::Cx<App>) -> El {
        col().w(280.0).padding(12.0).child(library_panel(s))
    }

    fn render(app: App, view: fn(&App, &mut rune::Cx<App>) -> El) -> rune::Runtime<App> {
        let mut rt = rune::Runtime::new(app, view, (700.0, 940.0), rune::Env::new(false, 1.0));
        for _ in 0..3 {
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    fn center(rt: &rune::Runtime<App>, key: &str) -> (f32, f32) {
        let e = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element keyed {key}"));
        (e.rect[0] + e.rect[2] * 0.5, e.rect[1] + e.rect[3] * 0.5)
    }

    fn click(rt: &mut rune::Runtime<App>, at: (f32, f32)) {
        rt.pointer_down(at.0, at.1);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(at.0, at.1);
        rt.frame(1.0 / 60.0);
    }

    fn texts(rt: &rune::Runtime<App>) -> Vec<String> {
        rt.elements().into_iter().filter_map(|e| e.text).collect()
    }

    #[test]
    fn clicking_code_templates_sets_kind_and_payload() {
        let mut rt = render(App::default(), library_view);
        let copy = [
            ("code-template-wifi", CodeKind::Qr, "WIFI:T:WPA;S:MyNetwork;P:password;;"),
            ("code-template-url", CodeKind::Qr, "https://"),
            (
                "code-template-contact",
                CodeKind::Qr,
                "BEGIN:VCARD\nVERSION:3.0\nN:Doe;Jane\nFN:Jane Doe\nTEL:+33123456789\nEND:VCARD",
            ),
            ("code-template-product", CodeKind::Ean13, "3017620422003"),
            ("code-template-inventory", CodeKind::Code128, "TRONIC-001"),
        ];
        for (key, kind, payload) in copy {
            let at = center(&rt, key);
            click(&mut rt, at);
            assert_eq!(rt.state.code_opts.kind, kind, "{key} set the code type");
            assert_eq!(rt.state.code_text.display().0, payload, "{key} filled the sheet payload");
        }
        // The two templates the brief names explicitly, checked from a fresh sheet.
        let mut rt = render(App::default(), library_view);
        let at = center(&rt, "code-template-wifi");
        click(&mut rt, at);
        assert_eq!(rt.state.code_opts.kind, CodeKind::Qr);
        assert_eq!(rt.state.code_text.display().0, "WIFI:T:WPA;S:MyNetwork;P:password;;");
        let at = center(&rt, "code-template-product");
        click(&mut rt, at);
        assert_eq!(rt.state.code_opts.kind, CodeKind::Ean13);
        assert_eq!(rt.state.code_text.display().0, "3017620422003");
    }

    #[test]
    fn ec_level_is_offered_only_for_qr_codes() {
        let mut app = App::default();
        app.code_opts.kind = CodeKind::Qr;
        let rt = render(app, toolbar_view);
        for level in ["L", "M", "Q", "H"] {
            assert!(
                rt.elements().iter().any(|e| e.role == "radio" && e.label.as_deref() == Some(level)),
                "a QR code offers error correction {level}"
            );
        }
        assert!(texts(&rt).iter().any(|t| t == "Correction"), "the Correction label is shown for QR");
        for kind in [CodeKind::Code128, CodeKind::Code39, CodeKind::Ean13] {
            let mut app = App::default();
            app.code_opts.kind = kind;
            let rt = render(app, toolbar_view);
            let elements = rt.elements();
            assert!(
                !elements.iter().any(|e| e.role == "radio" && matches!(e.label.as_deref(), Some("L" | "M" | "Q" | "H"))),
                "{} must not show error correction levels",
                kind.label()
            );
            let texts = texts(&rt);
            assert!(texts.iter().any(|t| t == kind.label()), "{} is still selectable", kind.label());
            assert!(!texts.iter().any(|t| t == "Correction"), "{} hides the Correction label", kind.label());
        }
    }

    #[test]
    fn format_hint_names_the_rules_of_the_selected_kind() {
        let mut app = App::default();
        app.code_opts.kind = CodeKind::Ean13;
        let rt = render(app, library_view);
        let all = texts(&rt);
        assert!(all.iter().any(|t| t == "Code templates"), "the library has its heading");
        assert!(all.iter().any(|t| t.contains("Format hint")), "the hint card is shown: {all:?}");
        assert!(all.iter().any(|t| t.contains("12 or 13 digits")), "EAN-13 rule is given");
    }

    #[test]
    fn production_code_uses_no_hex_colour_literals() {
        let src = include_str!("codes.rs");
        let production = src.split("mod tests {").next().unwrap();
        assert!(!production.contains("0x"), "codes.rs production code has a hex literal");
        assert!(!production.contains(".radius(14.0)"), "cards use radius 12");
    }
}

