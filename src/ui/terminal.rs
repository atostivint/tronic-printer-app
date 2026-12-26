//! The Terminal settings card and the MCP section.

use rune::tok::type_;
use rune::{Color, El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, TextInput};
use crate::app::App;
use crate::style::{coral, dim, ink};

use super::{SECTION_GAP, STRIP_GAP, card, kit, field, row_label, choice_fit, strip_item, strip_switch, print_key};

/// The Terminal settings, on the strip under the paper: how big its lines print, and whether a
/// live command prints as it runs.
pub(crate) fn terminal_settings(s: &App) -> El {
    row()
        .w_full()
        .gap(STRIP_GAP)
        .center_y()
        .flex_wrap()
        .child(strip_item(
            "Text size",
            choice_fit(&["Small", "Medium", "Large"], Some(s.term.size), |s, i| {
                s.term.size = i;
                s.touch();
            }),
            true,
        ))
        .child(strip_switch("Print live output", s.term.auto, |s: &mut App| {
            s.term.auto = !s.term.auto;
            s.touch();
        }))
}

/// How to let an AI assistant print: copy the command for Claude Code, or the JSON for Claude
/// Desktop, Cursor and the others. The paths are those of the program that is running.
pub(crate) fn mcp_section(s: &App) -> El {
    let listening = crate::mcp_http::LISTENING.load(std::sync::atomic::Ordering::Relaxed);
    let (state, state_color) = if listening { ("Listening", dim()) } else { ("Port busy: pick another", coral()) };
    let exe = crate::mcp_setup::mcp_exe();
    let (code_cmd, json) = (crate::mcp_setup::claude_code_command(&exe), crate::mcp_setup::json_config(&exe));
    let (http_url, http_cmd, http_json) = (crate::mcp_setup::http_url(), crate::mcp_setup::claude_code_http_command(), crate::mcp_setup::json_http_config());
    let copy = |label: &'static str, what: String, note: &'static str| {
        Button::new(label)
            .on_press_tx(move |s: &mut App, tx: &mut Tx| {
                tx.copy(what.clone());
                s.status = note.into();
                s.touch();
            })
            .build(kit())
    };
    field(
        "From an AI assistant (MCP)",
        col()
            .gap(8.0)
            .child(text("Let Claude or another assistant print: tools to print text, QR codes, pictures and check the printer.".to_string()).font(type_::LABEL).color(dim()).wrap())
            .child(text(format!("While the app is open it is an MCP server at {http_url} (this computer only).")).font(type_::LABEL).color(dim()).wrap())
            .child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(text("Port".to_string()).font(type_::LABEL).color(dim()))
                    .child(
                        TextInput::new(&s.mcp_port)
                            .placeholder("7391")
                            .width(None)
                            .on_key(print_key)
                            .on_edit(|s: &mut App| &mut s.mcp_port)
                            .build(kit())
                            .w(110.0),
                    )
                    .child(Button::new("Apply").on_press(|s: &mut App| s.apply_mcp_port()).build(kit())),
            )
            // The state line used to end the row above and run past the card: it gets a line of
            // its own, whole ("Port busy: pick another" was cut to "pick a").
            .child(text(state.to_string()).font(type_::LABEL).color(state_color).wrap())
            .child(
                row()
                    .gap(8.0)
                    .child(copy("Copy URL", http_url, "MCP URL copied: paste it in any app that takes an MCP server URL"))
                    .child(copy("Copy command", http_cmd, "Claude Code command copied: paste it in a terminal"))
                    .child(copy("Copy JSON", http_json, "JSON config copied: paste it in your assistant's MCP settings")),
            )
            .child(text("Or run it through the helper program (stdio):".to_string()).font(type_::LABEL).color(dim()))
            .child(
                row()
                    .gap(8.0)
                    .child(copy("Copy stdio command", code_cmd, "Claude Code command copied: paste it in a terminal"))
                    .child(copy("Copy stdio JSON", json, "JSON config copied: paste it in your assistant's MCP settings")),
            )
            .child(text("Claude Desktop, Cursor and others take the JSON. Run tronic-mcp --config for the full steps.".to_string()).font(type_::LABEL).color(dim()).wrap()),
    )
}

/// What the Terminal drawer still holds: how to feed it from a command line and from an assistant,
/// and what the live session is doing. The size and the live switch moved to the strip.
pub(crate) fn terminal_info(s: &App) -> El {
    let usage = |line: &str| {
        row().px(10.0).h(30.0).center_y().radius(8.0).fill(Color::BLACK.alpha(0.35)).child(text(line.to_string()).font(type_::BODY).color(coral()))
    };
    let state = if s.term.live { "Live session connected" } else { "No live session" };
    col()
        .gap(SECTION_GAP)
        .child(field(
            "From a terminal",
            col()
                .gap(4.0)
                .child(usage("dir | tronic-print"))
                .child(usage("tronic-print -- git log --oneline -5"))
                .child(usage("tronic-print --live -- cargo build"))
                .child(text("Keep the app open and connected.".to_string()).font(type_::LABEL).color(dim())),
        ))
        .child(mcp_section(s))
        .child(row_label(
            &format!("{state}  ·  {} lines, {} not printed", s.term.total(), s.term.unprinted()),
            dim(),
            Button::new("Clear").variant(ButtonVariant::Ghost).on_press(|s: &mut App| {
                s.term.clear();
                s.touch();
            }).build(kit()),
            false,
        ))
}

/// One named control on the compact Terminal toolbar: a small label right beside its control,
/// content-sized so the toolbar wraps as a whole instead of stacking full-width rows.
fn inline_item(title: &str, control: El) -> El {
    row()
        .gap(8.0)
        .center_y()
        .child(text(title.to_string()).font(type_::LABEL).color(dim()))
        .child(control)
}

/// Compact inline controls for the Terminal toolbar: text size, live auto-print, the session
/// status pill and Clear (disabled while there is nothing to clear). Mirrors `terminal_settings`
/// and `terminal_info`.
pub(super) fn toolbar_controls(s: &App) -> El {
    let lines = s.term.total();
    let (pill, pill_color) = if s.term.live {
        (format!("● Live · {lines} lines"), ink())
    } else {
        (format!("○ Idle · {lines} lines"), dim())
    };
    row()
        .gap(STRIP_GAP)
        .center_y()
        .flex_wrap()
        .child(inline_item(
            "Size",
            choice_fit(&["S", "M", "L"], Some(s.term.size), |s, i| {
                s.term.size = i;
                s.touch();
            }),
        ))
        .child(strip_switch("Live auto-print", s.term.auto, |s: &mut App| {
            s.term.auto = !s.term.auto;
            s.touch();
        }))
        .child(
            row()
                .key("term-status")
                .px(10.0)
                .h(28.0)
                .center_y()
                .radius(8.0)
                .fill(Color::BLACK.alpha(0.35))
                .border(1.0, pill_color.alpha(0.25))
                .child(text(pill).font(type_::LABEL).color(pill_color)),
        )
        .child(
            Button::new("Clear")
                .variant(ButtonVariant::Ghost)
                .disabled(lines == 0)
                .on_press(|s: &mut App| {
                    s.term.clear();
                    s.touch();
                })
                .build(kit())
                .key("term-clear"),
        )
}

/// One copyable command line: the snippet wraps in the room the Copy button leaves, so the
/// command stays whole at 280 pt rather than being cut at the card edge.
fn quick_command(snippet: &'static str, key: &'static str, note: &'static str) -> El {
    let copy = Button::new("Copy")
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            tx.copy(snippet.to_string());
            s.status = note.into();
            s.touch();
        })
        .build(kit())
        .key(key);
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(snippet.to_string()).font(type_::LABEL).color(coral()).wrap().grow(1.0).min_w(0.0))
        .child(copy)
}

/// How to let an AI assistant print, in the library column: the live listening badge, the port,
/// and the real MCP command / URL / JSON copied with one click each. Data and notes mirror
/// `mcp_section`.
fn mcp_library(s: &App) -> El {
    let listening = crate::mcp_http::LISTENING.load(std::sync::atomic::Ordering::Relaxed);
    let (state, state_color, badge_fill) = if listening {
        ("Listening", ink(), coral().alpha(0.16))
    } else {
        ("Port busy: pick another", coral(), coral().alpha(0.12))
    };
    let exe = crate::mcp_setup::mcp_exe();
    let (code_cmd, json) = (crate::mcp_setup::claude_code_command(&exe), crate::mcp_setup::json_config(&exe));
    let (http_url, http_cmd, http_json) = (crate::mcp_setup::http_url(), crate::mcp_setup::claude_code_http_command(), crate::mcp_setup::json_http_config());
    let copy = |label: &'static str, key: &'static str, what: String, note: &'static str| {
        Button::new(label)
            .on_press_tx(move |s: &mut App, tx: &mut Tx| {
                tx.copy(what.clone());
                s.status = note.into();
                s.touch();
            })
            .build(kit())
            .key(key)
    };
    card(
        col()
            .w_full()
            .gap(8.0)
            .child(text("AI Assistant (MCP)".to_string()).font(type_::BODY).color(ink()))
            .child(
                row()
                    .px(8.0)
                    .h(22.0)
                    .center_y()
                    .radius(8.0)
                    .fill(badge_fill)
                    .child(text(state.to_string()).key("mcp-status").font(type_::LABEL).color(state_color).wrap()),
            )
            .child(text(format!("While the app is open it is an MCP server at {http_url} (this computer only).")).font(type_::LABEL).color(dim()).wrap())
            .child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(text("Port".to_string()).font(type_::LABEL).color(dim()))
                    .child(
                        TextInput::new(&s.mcp_port)
                            .placeholder("7391")
                            .width(None)
                            .on_key(print_key)
                            .on_edit(|s: &mut App| &mut s.mcp_port)
                            .build(kit())
                            .w(110.0)
                            .key("mcp-port-input"),
                    )
                    .child(Button::new("Apply").on_press(|s: &mut App| s.apply_mcp_port()).build(kit()).key("mcp-apply-port")),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .flex_wrap()
                    .child(copy("Copy URL", "mcp-copy-url", http_url, "MCP URL copied: paste it in any app that takes an MCP server URL"))
                    .child(copy("Copy Claude cmd", "mcp-copy-cmd", http_cmd, "Claude Code command copied: paste it in a terminal"))
                    .child(copy("Copy JSON", "mcp-copy-json", http_json, "JSON config copied: paste it in your assistant's MCP settings")),
            )
            .child(text("Or run it through the helper program (stdio):".to_string()).font(type_::LABEL).color(dim()).wrap())
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .flex_wrap()
                    .child(copy("Copy stdio command", "mcp-copy-stdio-cmd", code_cmd, "Claude Code command copied: paste it in a terminal"))
                    .child(copy("Copy stdio JSON", "mcp-copy-stdio-json", json, "JSON config copied: paste it in your assistant's MCP settings")),
            )
            .child(text("Claude Desktop, Cursor and others take the JSON. Run tronic-mcp --config for the full steps.".to_string()).font(type_::LABEL).color(dim()).wrap()),
    )
}

/// The Terminal library, beside the gallery: copyable CLI quick commands and the MCP connection
/// helpers. Every line wraps inside the 280 pt column instead of being cut.
pub(super) fn library_panel(s: &App) -> El {
    let cli = card(
        col()
            .w_full()
            .gap(8.0)
            .child(text("CLI quick commands".to_string()).font(type_::BODY).color(ink()))
            .child(text("Keep the app open and connected, then run one of these in a terminal.".to_string()).font(type_::LABEL).color(dim()).wrap())
            .child(quick_command("dir | tronic-print", "term-copy-dir", "Command copied: paste it in a terminal"))
            .child(quick_command("tronic-print -- git log --oneline -5", "term-copy-git", "Command copied: paste it in a terminal"))
            .child(quick_command("tronic-print --live -- cargo build", "term-copy-build", "Command copied: paste it in a terminal")),
    );
    col().w_full().gap(SECTION_GAP).child(cli).child(mcp_library(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const FITS_W: f32 = 280.0;

    fn toolbar_view(s: &App, _cx: &mut rune::Cx<App>) -> El {
        row().w(700.0).padding(12.0).child(toolbar_controls(s))
    }

    fn library_view(s: &App, _cx: &mut rune::Cx<App>) -> El {
        col().w(FITS_W).padding(12.0).child(library_panel(s))
    }

    fn render(app: App, view: fn(&App, &mut rune::Cx<App>) -> El, width: f32) -> rune::Runtime<App> {
        let mut rt = rune::Runtime::new(app, view, (width, 940.0), rune::Env::new(false, 1.0));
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
    fn terminal_toolbar_controls_toggle_live_auto_print_and_clear_lines() {
        let mut app = App::default();
        let t0 = Instant::now();
        app.term.push("one", t0);
        app.term.push("two", t0);
        app.term.push("three", t0);
        assert!(app.term.auto, "live auto-print starts on");
        let mut rt = render(app, toolbar_view, 700.0);
        let pill = texts(&rt).into_iter().find(|t| t.contains("lines")).expect("a status pill");
        assert_eq!(pill, "○ Idle · 3 lines", "the idle pill counts the terminal lines");

        let sw = rt.elements().into_iter().find(|e| e.role == "switch").expect("a live auto-print switch");
        let sw_at = (sw.rect[0] + sw.rect[2] * 0.5, sw.rect[1] + sw.rect[3] * 0.5);
        click(&mut rt, sw_at);
        assert!(!rt.state.term.auto, "clicking the switch turns live auto-print off");
        let sw = rt.elements().into_iter().find(|e| e.role == "switch").expect("the switch is still there");
        let sw_at = (sw.rect[0] + sw.rect[2] * 0.5, sw.rect[1] + sw.rect[3] * 0.5);
        click(&mut rt, sw_at);
        assert!(rt.state.term.auto, "clicking it again turns live auto-print back on");

        let at = center(&rt, "term-clear");
        click(&mut rt, at);
        assert_eq!(rt.state.term.total(), 0, "Clear empties the terminal");
        rt.frame(1.0 / 60.0);
        let pill = texts(&rt).into_iter().find(|t| t.contains("lines")).expect("a status pill after clearing");
        assert_eq!(pill, "○ Idle · 0 lines", "the pill counts zero after clearing");

        rt.state.term.live = true;
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        let pill = texts(&rt).into_iter().find(|t| t.contains("lines")).expect("a live status pill");
        assert_eq!(pill, "● Live · 0 lines", "the live pill replaces the idle one");
    }

    #[test]
    fn terminal_library_panel_copy_actions_and_status_fit_280_points() {
        let rt = render(App::default(), library_view, FITS_W);
        let all = texts(&rt);
        for expected in [
            "CLI quick commands",
            "dir | tronic-print",
            "tronic-print -- git log --oneline -5",
            "tronic-print --live -- cargo build",
            "AI Assistant (MCP)",
        ] {
            assert!(all.iter().any(|t| t == expected), "missing {expected:?} in {all:?}");
        }
        let listening = crate::mcp_http::LISTENING.load(std::sync::atomic::Ordering::Relaxed);
        let state = if listening { "Listening" } else { "Port busy: pick another" };
        assert!(all.iter().any(|t| t == state), "the real MCP status badge is shown ({state}): {all:?}");

        let keys = [
            "term-copy-dir",
            "term-copy-git",
            "term-copy-build",
            "mcp-copy-url",
            "mcp-copy-cmd",
            "mcp-copy-json",
            "mcp-copy-stdio-cmd",
            "mcp-copy-stdio-json",
            "mcp-port-input",
            "mcp-apply-port",
        ];
        for key in keys {
            let e = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"));
            assert!(
                e.rect[0] >= -0.5 && e.rect[0] + e.rect[2] <= FITS_W + 0.5,
                "{key} runs past {FITS_W} pt: {:?}",
                e.rect
            );
        }
        // Every text block wraps inside the column: its box and its visible part both stay within
        // 280 pt, and no clip cuts into its reported width.
        let mut wrapped = 0;
        for e in rt.elements() {
            if let Some(t) = &e.text {
                let r = e.rect;
                let v = e.visible;
                assert!(r[0] >= -0.5 && r[0] + r[2] <= FITS_W + 0.5, "text {t:?} runs past {FITS_W} pt: {r:?}");
                assert!(v[0] >= -0.5 && v[0] + v[2] <= FITS_W + 0.5, "text {t:?} is clipped past {FITS_W} pt: {v:?}");
                assert!(v[2] >= r[2] - 1.0, "text {t:?} is clipped horizontally: rect {r:?}, visible {v:?}");
                assert!(v[3] >= r[3] - 1.0, "text {t:?} is clipped vertically: rect {r:?}, visible {v:?}");
                if r[3] > 20.0 {
                    wrapped += 1;
                }
            }
        }
        assert!(wrapped > 0, "long MCP / CLI lines actually wrapped onto several lines");

        // Clicking each copy button copies for real and says so in the status line.
        let mut rt = rt;
        for key in ["mcp-copy-url", "mcp-copy-cmd", "mcp-copy-json", "mcp-copy-stdio-cmd", "mcp-copy-stdio-json", "term-copy-dir"] {
            let at = center(&rt, key);
            click(&mut rt, at);
            assert!(rt.state.status.contains("copied"), "{key} set the status: {}", rt.state.status);
        }
    }

    #[test]
    fn terminal_production_code_uses_no_hex_colour_literals() {
        let src = include_str!("terminal.rs");
        let production = src.split("mod tests {").next().unwrap();
        assert!(!production.contains("0x"), "terminal.rs production code has a hex literal");
        assert!(!production.contains(".radius(14.0)"), "cards use radius 12");
    }
}

