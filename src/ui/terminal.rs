//! The Terminal settings card and the MCP section.

use rune::tok::type_;
use rune::{Color, El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, TextInput};
use crate::app::App;
use crate::style::{coral, dim};

use super::{SECTION_GAP, STRIP_GAP, kit, field, row_label, choice_fit, strip_item, strip_switch, print_key};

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
