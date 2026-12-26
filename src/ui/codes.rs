//! The Codes settings card.

use rune::{El, row};
use crate::app::App;
use crate::render::{CodeKind, EcLevel};

use super::{STRIP_GAP, choice_fit, strip_item, strip_switch};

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
