# Handoff (snapshot of 2026-11-17, after the sticker fit pass)

Read `AGENTS.md` first (rules, build, code map). This file is the state of the work and the backlog.
Update it when you finish something; keep it short and true.
- Working rule (every agent): on any UI/design decision, critique your own decision — two or three concrete
  objections, and what would change your mind — not just a description of what you did.

## Repository state
- Branch `feat/fx-revamp`, HEAD `abecfa4`, app copy `v1.2.0 #205`,
  **463 tests green**.
- Nothing pushed. The QA copy in `run\` is rebuilt by `.\tools\qa.ps1`.
- Build from PowerShell via `.\tools\build.ps1`, with your own `CARGO_TARGET_DIR`; one build at a time.
- Workers run on `opencode-go/hy4-flash-free`; the local `bc250` models are off for tonight by the
  user's request.

### Today's commits (2026-11-17, newest first)
- `34d9ed3` — danger sticker keeps one warning symbol.
- `b237fc8` — stickers: one big word at 40+, one readable caption, a long word shrinks instead of being cut.
- `f1f0194` — design doc: what a 14 mm sticker owes the reader.
- `3eb3621` — the footer gap comes from its helper.
- `b1d1e6b` — handoff pinned on 171.
- Previous day (2026-11-16): stage group centred, secondary ink colour, themed body box clipping,
  fresh-install connect, write-box type size and blue connected reads (`c15e73e`, `6a309e7`, `b75a3e9`,
  `9793f17`, `21bb5d4`).

## What works (verified by snapshots and tests through 2026-11-17)
- Top bar keeps only the brand and the device picker (Device: …); the four modes, the size readout, Options and FX have
  left it. The gallery folds on the left (64 pt rail of four mode tiles + caret when shut, 340 pt panel when open).
- No translucent card frames. Theme name, coral star, `cm · fit NN%` and the printer's name sit above the scene; under it
  a full-width footer holds the connection pill (caret opens the printer panel) and the Print key. The right column is
  three foldable panels: Theme settings, Print settings, App settings (shut by default). TK can be dragged under the top
  bar except over Print. The group is centred: the case sits close to the pill/Print and gives way to the stage.
- The write box matches the paper: `s.text_opts.px` for a Plain body, 22 pt for a themed body (clipped to its frame),
  `(h * 0.62).clamp(15, 26)` for fields. The drawing lives in `src/ui/write.rs` (`box_text_size`, `write_box`) —
  there is no `body.rs`.
- Connected reads `style::linked()` (`0x3a8bff`), not green. The disabled Print key and the version stamp use
  `style::dim_soft()` (opaque fade at the 4.5:1 contrast floor); dark controls get `control_border()` (white-16 % ring).
- The ticket is the form: theme fields live in `App::theme_edits`, keyed by field id and typed on the paper
  (`App::edit_for`); the duplicated sidebar inputs are gone. A slim bar under the ticket remains for parts with no region.
- Printing is one explicit `Printing` state with one guard; the job type is `JobKind`; `MAX_CM`/`MAX_COPIES` live in
  `jobs.rs` (the window stops at 5 copies). The title bar follows the palette.
- 43 built-in themes, including `greentext` and `banner`. Train tickets expose `operator`, `train`, `price`, `class`
  (`MAX_FIELDS = 8`), each with a writable region and a generated fallback; same text gives the same ticket (`Ctx::seed`).
- Fine ticket: the angled UNPAID stamp is gone (it muddied "42.00 EUR"); its caption clears the digits by 8 dots,
  the double frame and height stay, and the joke lives on in "PAY WITHIN 30 DAYS" / "Appeals: shout into a pillow."
- Long tickets are scaled to fit the stage whole ("fit NN%" turns coral); the ghost stands beside the printer on a wide
  stage; clicking a part to write on brings the ticket back to 100%.
- Unchanged and still true: printing on real hardware (text, pictures with 4 dithers, QR/barcodes, terminal one-shot and
  live tail, themes), auto-connect on a fresh install (`Cmd::Connect(None)`; `ble::pick_target` falls back to the
  strongest device when the scan holds no Pocket), battery/model/firmware (paper status is raw hex), CLI `tronic-print`,
  MCP (stdio + HTTP), 7 palettes, Ctrl+P, drag and drop, silly forms blank to write on, `tools/qa.ps1` and the French
  checklist in `run\QA.md`.

### Stickers
- A sticker is a 30 × 14 mm tag on a 240 × 112 dot page read lying down (1 dot = 0.125 mm). The seventeen
  templates in `assets/labels/` set the big line at 40–52 and every caption at 20 or none, keep 8 dots of
  margin and no stroke under 3 dots. Each big `<text>` carries `data-fit="x0,y0,x1,y1"`; `render_svg`
  (`src/render/svg.rs`) reads that box, draws the line alone on blank paper and steps the font size down
  (1.0, 0.92, 0.85, 0.78, 0.72; floor 22) until no ink touches the box edge. Measured: SOURDOUGH 34,
  Alex Dupont 28.8, SOY SAUCE 31.2, GREEN PEAS 28.8, MILK keeps 46.
- `THEME_SHEETS=dir` + `cargo test label_sheets -- --ignored` writes `labels-sheet.png`: all seventeen at
  2×, reading orientation. In PowerShell pass the args as an array or `--` gets eaten.
- The same tool writes `labels-sheet-1x.png` at real size (one dot = one pixel, die-cut masked). Judging at
  1:1 caught two defects the 2× sheet hid: SOURDOUGH nearly touched the jar's edges (safe box tightened,
  now 31.2 dots) and GREEN PEAS touched the oval (one more shrink step, `FIT_SCALES` ends at 0.65, now 26 dots).
- The Receipt SVG got back the address, the date row, CASH/CHANGE, the PAID stamp and the torn edge; its
  small captions went from 10–12 to 14–16 dots (seen on `run\e-theme.png` at `#176`).

### Pictograms
- 24 monochrome pictograms from Bootstrap Icons (MIT), vendored in `assets/icons/` with their `LICENSE`.
  `svg::ICONS` embeds them; `svg::icon_bitmap(name, dots)` renders one at 8–128 dots and `Page::icon` centres
  it in a page's margins. Six keep the plain name instead of `-fill`: a solid version blew past the ink gate
  (`arrow-right` alone hit 7.8 % and vanished, five `-fill` came in at 71–75 % and read as blobs).
- Pictograms are placements, not one fixed icon: `App.placements` is a list of `{name, x, y}` in paper dots.
  Clicking a picker chip adds one at (24, 24); there is no cap. A row of placed chips, each with a cross,
  removes one; the "none" chip removes all. An unknown name leaves the ticket bit-identical.
- Every pocket Text ticket can hold placements, themed ones included — the old "no place for a pictogram"
  restriction is gone. Labels, Codes, Image and the blank sheet never do. The `_icon` / `_icon.receipt` /
  `_icon.coupon` / `_icon.fridge` slots and the Plain-only free row are gone with it.
- Each placement has a draggable 40 × 40 faint-coral handle on the paper. The drag delta is divided by the
  stage's `fit` so the icon follows the pointer when the ticket is shown at 87–93 %. Coordinates are clamped
  to the paper; on a short ticket the icon is clamped back onto the sheet instead of being silently skipped.
- A placement may cover printed ink — the user's explicit choice after being warned, so an icon dropped on the
  Fine ticket's total covers it. Self-critique: an icon over the amount makes the fine unreadable (I would gate
  drops on writable regions if asked); free placement can crowd a short ticket (clamping saves it, a nudge-back
  would be friendlier); no cap can turn a ticket into a wall of icons (a visible count or undo would change my
  mind about leaving it uncapped).
- Picker in Theme settings (Text mode): a "Pictogram" caption, a "none" cross chip, then the icons as
  24 pt paper swatches holding a 20 pt preview, each with its name as a tooltip. The viewport is fixed at three
  lines (80 pt) and scrolls through all chips, with a `SCROLL FOR MORE ⌄` caption in the palette's secondary ink.
- Thumbnails use `render::icon_rgba`: one dot to one pixel, no quarter turn. The shared `thumb_rgba` turns
  anything that is not 384 dots wide (label thumbnails must lie down) — that made the arrow point up and the
  music note read as a "C".
- Snapshots: `--scene icon` shows two pictograms on a one-line Plain ticket; `--scene receipt-icon` shows one
  on a receipt. Still open: a physical print of a ticket with pictograms, and the user's inspiration screenshots
  (to be re-sent).
- Golden-table audit: 18 hashes deliberately moved (the receipt and the seventeen `label-*` designs), the
  other 44 themes unchanged and still matching — the coupon and the fridge among the unchanged; the comment
  says the table was audited, not pasted.
- The shelf grew to 42 icons: the 24 originals plus a silly set (faces, cake, cookie, fried egg, controller,
  dice, thumb, piggy bank, rocket, fire, lightning, bug, robot, headphones). `dice-5-fill` was refused at
  81.2 % ink and swapped for the outline `dice-5` at 35.2 %.

### Tests (audit 2026-11-17)
- UI tests now use Rune's real `Runtime::element_at` headless hit-test (which element a point hits), not just box comparisons.
- Five interaction tests: a pictogram handle wins the press over a field; all picker chips reachable by scrolling; three picks do not grow the card; a full drag at fit 0.87 moves only the placement and opens no write box; the chip highlight follows removals.
- The connected-lamp colour is a tested helper; the field-size assertion derives from the rule at two heights instead of one hardcoded value.
- Guard: `theme_fields()` sends no `_icon.*` key for Receipt/Coupon/Fridge — the renderer's `Theme::icon_slot`/`Ctx::icon_slot`/`Page::icon` mechanism is kept but no longer fed by the app.
- Self-critique: the hit test proves *a* handle wins over a field, not a specific handle (two placements in the test scene share the default coordinates); a pure state-sequence test does not prove Rune's actual pointer delivery.
- Functional tests now drive Rune's real `pointer_down` / `pointer_up` / `pointer_move` with hit-testing: clicking a pictogram chip adds a placement, dragging a handle moves the icon, "none" clears them, and clicking a field outline opens its write box (themed receipt, drawer shut).
- Ticket-customization tests assert on the **composed bitmap** that `print` sends: font/size/align/invert shift it in the expected direction, four themes draw distinct tickets and switching back is byte-identical, Reset restores the sample, and +3 mm of `space_after` adds exactly 24 blank rows.
- Honest limits: no real screen or GPU (headless hit-testing only, no pixels), no physical print — pictograms and the composed bitmap are checked as data, not on paper.

## What is left
- Saving a preset from the current settings is decided but not built.
- `startup_chooser()` still opens the drawer on first launch, which auto-connect has made mostly redundant.
- Remaining dead-code warnings: `contrast`, `invert`, `NAME`, `sort_printers`.

## Before starting any item
1. `git worktree list` and `git branch -a`: the work may already exist on a branch or in a worktree.
2. Read the domain note in `.opencode/domains/`.
3. Write the brief with GOAL / SCOPE / ACCEPTANCE / PROOF / STOP.
4. One item per domain at a time.

## Working with OpenCode and free models
- OpenCode reads `AGENTS.md` automatically; `CLAUDE.md` just imports it. `opencode.json` (untracked, local to this machine)
  sets the default model and is git-ignored.
- Give each agent: its own worktree, its own `CARGO_TARGET_DIR`, a short brief with the exact files, tests to run, and the
  hard rules. Good tasks for cheaper models: theme drawing (`render/theme/*.rs`, tests, sheets), docs, small bugs. Keep UI
  layout work (`ui.rs`) with one agent at a time and review its snapshots.
- Hard rules for every agent: no printing on the real printer without asking, no commit/push without asking, no secrets in
  files.
