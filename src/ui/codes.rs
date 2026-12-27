//! The Codes toolbar controls and library panel.

use rune::tok::type_;
use rune::{Color, El, col, row, text};
use crate::app::App;
use crate::render::{CodeKind, EcLevel};
use crate::style::{coral, dim, ink, panel};

use super::{SECTION_GAP, STRIP_GAP, card, choice_fit, strip_switch};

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
/// (only when the type is QR), and the caption switch.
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

/// Whether the sheet is already showing template `t`: both its kind and its exact payload must
/// match. Kind alone would light every QR template (Wi-Fi, URL and contact card) at once; the
/// payloads are all distinct, so at most one card is ever picked, and a hand-typed payload that
/// differs from every template picks none.
fn template_picked(kind: CodeKind, current_payload: &str, t: CodeTemplate) -> bool {
    kind == t.kind && current_payload == t.payload
}

/// Apply template `t` to the sheet, without silently destroying text the user typed by hand.
/// The payload is replaced only when the field is empty or still holds a template payload
/// byte-for-byte (nothing typed since a template filled it, whatever kind is now selected), so
/// hopping from one template to the next keeps working as before. Any other text is custom:
/// keep it, its kind, and say so in the status line instead of pairing the typed payload with
/// the clicked template's kind. Clicking the already-picked template changes nothing.
fn apply_template(s: &mut App, t: CodeTemplate) {
    let current = s.code_text.display().0;
    if template_picked(s.code_opts.kind, &current, t) {
        return;
    }
    let replaceable = current.trim().is_empty() || TEMPLATES.iter().any(|known| current == known.payload);
    if !replaceable {
        s.status = "Custom payload kept".into();
        s.touch();
        return;
    }
    s.code_text = rune::TextEdit::new(t.payload);
    s.code_opts.kind = t.kind;
    s.touch();
}

/// One clickable template card. The template the sheet is already showing is highlighted so the
/// library shows what the sheet is using; see `template_picked` for what "showing" means.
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
        .on_press(move |s: &mut App| apply_template(s, t))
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
    let current_payload = s.code_text.display().0;
    for t in TEMPLATES {
        templates = templates.child(template_card(t, template_picked(s.code_opts.kind, &current_payload, t)));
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

    /// Rebuild the view after a click or a state change done by hand, so the element tree
    /// carries the new picked fills, then run frames until the fill springs rest:
    /// `elements()` reports the presented (spring-smoothed) fill, so after a rebuild a picked
    /// card is still travelling towards its accent fill, and only at rest does the presented
    /// fill equal the authored one. (`frame` reports whether another frame is needed.)
    fn settle(rt: &mut rune::Runtime<App>) {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        for _ in 0..600 {
            if !rt.frame(1.0 / 60.0) {
                break;
            }
        }
    }

    /// Keys of the template cards wearing a picked fill (an accent at 16%), in tree order.
    /// Any palette's accent counts, not just the one worn right now: the worn palette is a
    /// process-wide atomic other tests flip in parallel, while a card's authored fill follows
    /// the palette at its last build — comparing against `coral()` alone then finds no picked
    /// card whenever a flip lands between that build and this read.
    fn picked_template_keys(rt: &rune::Runtime<App>) -> Vec<String> {
        let accents: Vec<Color> = crate::style::PALETTES
            .iter()
            .map(|p| crate::style::rgb(p.accent).alpha(0.16))
            .collect();
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && accents.contains(&e.fill))
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("code-template-"))
            .collect()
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
    fn only_the_chosen_qr_template_card_is_picked() {
        let mut rt = render(App::default(), library_view);
        assert_eq!(
            picked_template_keys(&rt),
            Vec::<String>::new(),
            "an empty sheet picks no QR template, however many share the QR kind"
        );
        let copy = [
            ("code-template-wifi", "WIFI:T:WPA;S:MyNetwork;P:password;;"),
            ("code-template-url", "https://"),
            (
                "code-template-contact",
                "BEGIN:VCARD\nVERSION:3.0\nN:Doe;Jane\nFN:Jane Doe\nTEL:+33123456789\nEND:VCARD",
            ),
        ];
        for (key, payload) in copy {
            let at = center(&rt, key);
            click(&mut rt, at);
            settle(&mut rt);
            assert_eq!(rt.state.code_text.display().0, payload, "{key} filled the sheet payload");
            assert_eq!(
                picked_template_keys(&rt),
                vec![key.to_string()],
                "{key} is the only picked card after clicking it"
            );
        }
    }

    #[test]
    fn a_custom_code_payload_survives_a_template_click() {
        let mut app = App::default();
        app.code_opts.kind = CodeKind::Code128;
        app.code_text = rune::TextEdit::new("MY-CUSTOM-42");
        let mut rt = render(app, library_view);
        assert_eq!(picked_template_keys(&rt), Vec::<String>::new(), "a custom payload picks no template");

        let at = center(&rt, "code-template-product");
        click(&mut rt, at);
        settle(&mut rt);
        assert_eq!(rt.state.code_text.display().0, "MY-CUSTOM-42", "the typed payload is kept, not overwritten");
        assert_eq!(rt.state.code_opts.kind, CodeKind::Code128, "the kind is not swapped under the typed payload");
        assert_eq!(rt.state.status, "Custom payload kept", "the status line says why nothing changed");
        assert_eq!(picked_template_keys(&rt), Vec::<String>::new(), "clicking a template lights no card over a custom payload");

        // Cleared by hand: the next template click fills normally again.
        rt.state.code_text = rune::TextEdit::new("");
        settle(&mut rt);
        let at = center(&rt, "code-template-product");
        click(&mut rt, at);
        settle(&mut rt);
        assert_eq!(rt.state.code_opts.kind, CodeKind::Ean13);
        assert_eq!(rt.state.code_text.display().0, "3017620422003");
        assert_eq!(picked_template_keys(&rt), vec!["code-template-product".to_string()]);

        // Still holding the previous template's payload: picking another template moves on.
        let at = center(&rt, "code-template-inventory");
        click(&mut rt, at);
        settle(&mut rt);
        assert_eq!(rt.state.code_opts.kind, CodeKind::Code128);
        assert_eq!(rt.state.code_text.display().0, "TRONIC-001");
        assert_eq!(picked_template_keys(&rt), vec!["code-template-inventory".to_string()]);

        // Clicking the already-picked template again is a no-op.
        let at = center(&rt, "code-template-inventory");
        click(&mut rt, at);
        settle(&mut rt);
        assert_eq!(rt.state.code_opts.kind, CodeKind::Code128, "re-clicking the picked template keeps its kind");
        assert_eq!(rt.state.code_text.display().0, "TRONIC-001", "re-clicking the picked template keeps its payload");
        assert_eq!(picked_template_keys(&rt), vec!["code-template-inventory".to_string()]);
    }

    #[test]
    fn ean13_and_code128_templates_still_fill_kind_and_payload() {
        let mut rt = render(App::default(), library_view);
        let at = center(&rt, "code-template-product");
        click(&mut rt, at);
        settle(&mut rt);
        assert_eq!(rt.state.code_opts.kind, CodeKind::Ean13, "the product template picks EAN-13");
        assert_eq!(rt.state.code_text.display().0, "3017620422003", "the product template fills its payload");
        assert_eq!(picked_template_keys(&rt), vec!["code-template-product".to_string()]);

        let at = center(&rt, "code-template-inventory");
        click(&mut rt, at);
        settle(&mut rt);
        assert_eq!(rt.state.code_opts.kind, CodeKind::Code128, "the inventory template picks Code 128");
        assert_eq!(rt.state.code_text.display().0, "TRONIC-001", "the inventory template fills its payload");
        assert_eq!(picked_template_keys(&rt), vec!["code-template-inventory".to_string()]);

        let at = center(&rt, "code-template-product");
        click(&mut rt, at);
        settle(&mut rt);
        assert_eq!(rt.state.code_opts.kind, CodeKind::Ean13, "back to the product template picks EAN-13 again");
        assert_eq!(rt.state.code_text.display().0, "3017620422003");
        assert_eq!(picked_template_keys(&rt), vec!["code-template-product".to_string()]);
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

