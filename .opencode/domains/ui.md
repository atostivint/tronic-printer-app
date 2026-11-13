# Domain: ui

## Owns
- `src/main.rs` — setup, poll loop, snapshot scenes
- `src/ui/mod.rs` (+ `src/ui/ghost.rs`, `src/ui/write.rs`) — every view (Rune `fn(&S, &mut Cx<S>) -> El`)
- `src/style.rs` — colours and the Rune Kit
- `src/chrome.rs` — window chrome (Windows only)
- `src/voice.rs` — all microcopy
- editing state in `src/app.rs` (shared with print-path)
- `PRODUCT.md` and `DESIGN.md` at the root: product context and the design system. Read them before any visual change.

## Does not own
- `src/ble.rs`, `src/protocol.rs`, printing and connection logic in `src/app.rs` → print-path
- `src/render/**`, `themes/**` → render-themes
- `src/mcp*.rs`, `src/bin/**` → mcp-cli

## The window, as it is (2026-11-14)
- Top bar: the brand, and the device picker on the right. Nothing else.
- Left: the gallery folds. Shut, a 72 pt rail of four mode tiles and a caret; open, a 340 pt panel with the four mode tabs in its head, a caret, the theme gallery by family, "My themes" (folder + reload), "Surprise me" and the form switches.
- Stage: `title_card` at the preview's width (theme name in Text, mode name otherwise, the favourite star in Text only, `cm · fit NN %`), then the printer and its paper.
- Footer under the stage: one rounded block holding `status_pill` and its caret (which opens Scan, the choice and the discovered list), the Print key on the right.
- Right: one drawer, three sections in cards — Theme settings, Print settings, App settings — one open at a time (`App::right_open`), shared caret.

## Invariants
- The user is the QA; a visual change ends with `.\tools\qa.ps1` and a French line in `run\QA.md`.
- **Before asking the user to look: build, take `tronic-printer.exe --snap run\shot-NAME.png --scene NAME`, and READ the PNG.** The snapshot path is allowed in this environment; skipping it is how clipped controls shipped twice.
- Snapshot without a window: `--snap out.png --scene NAME`; scenes are in `src/main.rs` (`text`, `image`, `label-online`, `ghost`, `gallery`...). Snapshots never start Bluetooth scanning.
- Humour is welcome in microcopy; no AI-ish filler, sparkles or gradients.
- Ctrl+P / Cmd+P prints, including while a field is focused.
- Long tickets scale to fit ("fit NN%"); clicking a writable part returns to 100%.
- Keep Windows working.

## Known traps
- **`memo::layout*` answers `None` outside a view build** (`rune/src/memo.rs:438`, `read_outside_cx` at 475): never read a
  layout from an event closure (`on_press`, `on_drag`, `on_click`). Pass the size in from the view build instead — the ghost's
  drag was dead for exactly that reason (`63d5e33`).
- **`Drag::x/y` are local to the element**: an element that follows the pointer never sees them change. Use `Drag::dx/dy`.
- **A `flex_wrap()` row needs a width** (`w_full()` or a parent that gives one): without it the row never wraps and its last
  control overflows the card. Bit us twice (Image settings, theme tiles).
- **Workers sometimes edit the main tree instead of their worktree.** Check `git status` in both before trusting a report.
- `src/main.rs` is also touched by mcp-cli wiring: serialize.
- `src/app.rs` is the serialization point with print-path.
- `tools/qa.ps1` stamps the version **before** the build; reading git after it can name a commit the binary lacks.

## Proof
- `cargo test` via `.\tools\build.ps1 test`
- `$env:CARGO_TARGET_DIR="target\mine"; cargo build` via `.\tools\build.ps1 build`
- `.\tools\qa.ps1`
- the `--snap` PNG of each touched scene, looked at, with what it showed
- `run\QA.md` updated in French + explicit "not verified on screen" list

## Open threads
- The "save this preset as a theme" feature (user decisions: applies its values into the editor, name typed in a dialog, section at the head of the gallery).
- `startup_chooser()` opens the gallery on the first run without a remembered printer.
- Tray icon + global hotkey (print clipboard / screenshot) — not started (TP-03).
