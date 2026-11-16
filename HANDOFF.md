# Handoff (snapshot of 2026-11-16, after the stage/ink/blue pass)

Read `AGENTS.md` first (rules, build, code map). This file is the state of the work and the backlog.
Update it when you finish something; keep it short and true.

## Repository state
- Branch `feat/fx-revamp`, HEAD `c15e73e`, app copy `v1.2.0 #171`, **416 tests green**.
- Nothing pushed. The QA copy in `run\` is rebuilt by `.\tools\qa.ps1`.
- Build from PowerShell via `.\tools\build.ps1`, with your own `CARGO_TARGET_DIR`; one build at a time.
- Workers run on `opencode-go/hy4-flash-free`; the local `bc250` models are off for tonight by the
  user's request.

### Today's commits (2026-11-16, newest first)
- `c15e73e` — stage group centred, footer close, case gives way to the stage.
- `6a309e7` — secondary ink keeps its own colour; faded uses get a floor blend; dark controls get a ring.
- `b75a3e9` — themed body box keeps 22 pt and clips to its frame.
- `9793f17` — a fresh install reaches for the first printer the scan finds.
- `21bb5d4` — open write box uses the ticket's own type size; connected reads blue, not green.

## What works (verified by snapshots and tests on 2026-11-16)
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
- Long tickets are scaled to fit the stage whole ("fit NN%" turns coral); the ghost stands beside the printer on a wide
  stage; clicking a part to write on brings the ticket back to 100%.
- Unchanged and still true: printing on real hardware (text, pictures with 4 dithers, QR/barcodes, terminal one-shot and
  live tail, themes), auto-connect on a fresh install (`Cmd::Connect(None)`; `ble::pick_target` falls back to the
  strongest device when the scan holds no Pocket), battery/model/firmware (paper status is raw hex), CLI `tronic-print`,
  MCP (stdio + HTTP), 7 palettes, Ctrl+P, drag and drop, silly forms blank to write on, `tools/qa.ps1` and the French
  checklist in `run\QA.md`.

## What is left
- `stage_foot_gap()` is only used by its test — wire it into `out.gap(...)` to kill the dead-code warning.
- The Receipt SVG theme dropped the address, CASH/CHANGE, the PAID stamp and the torn edge — being restored under TP-104.
- Saving a preset from the current settings is decided but not built.
- `startup_chooser()` still opens the drawer on first launch, which auto-connect has made mostly redundant.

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
