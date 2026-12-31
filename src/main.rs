//! Tronic Printer: print text, pictures and codes on the Lidl Tronic / Silvercrest 5890
//! "Mini Pocket Printer" from Windows, over Bluetooth LE. UI by Rune.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod ansi;
mod app;
mod ble;
mod chrome;
mod client;
mod egg;
mod fx;
mod gallery;
mod ipc;
mod jobs;
mod jobspec;
mod mcp;
mod mcp_http;
mod mcp_setup;
mod protocol;
mod render;
mod settings;
mod style;
mod term;
mod tray;
mod ui;
mod update;
mod version;
mod voice;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rune::{AppSpec, ImageCache, KeyEvent, Tx, Waker};

use crate::app::{App, Popover};

const TITLE: &str = "Tronic Printer";

/// The value of a `--flag value` pair in the process arguments, for the snapshot tries Rune leaves
/// to the app (`--palette`, say). Rune's own flags are read by Rune itself.
fn arg_after(flag: &str) -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == flag {
            return args.next();
        }
    }
    None
}

/// The moment `main` started, for dating startup phases that no `Instant` in `setup` can see
/// (the window and GPU coming up happens inside Rune, before `setup` runs).
static PROCESS_START: OnceLock<Instant> = OnceLock::new();

/// The text `profile` prints, as a pure function so the format is tested without stderr.
fn profile_line(phase: &str, ms: f64) -> String {
    format!("tp-profile: {phase}: {ms:.0} ms")
}

/// One startup timing line, and only when `TP_PROFILE` is set: a normal run writes nothing.
/// `started` is the `Instant` the phase was entered at, so a phase costs no measurable time when
/// the variable is unset, beyond the `Instant::now()` that marks it. Rune writes its own
/// `rune:` line, which covers its window and GPU work either way.
fn profile(phase: &str, started: Instant) {
    if std::env::var_os("TP_PROFILE").is_some() {
        eprintln!("{}", profile_line(phase, started.elapsed().as_secs_f64() * 1000.0));
    }
}

/// Same line, dated from `main`'s start rather than from the phase's own entry: for the first
/// poll, which says how long the window took to ask for its first frame.
fn profile_from_start(phase: &str) {
    if let Some(start) = PROCESS_START.get() {
        profile(phase, *start);
    }
}

/// Set by the first poll, so the first-poll line is written once whatever `clock` is: a real
/// window's first poll does not come with `clock == 0.0` (Rune's clock has already stepped).
static FIRST_POLL: AtomicBool = AtomicBool::new(false);

fn note_first_poll() {
    if FIRST_POLL.swap(true, Ordering::Relaxed) == false {
        profile_from_start("first-poll");
    }
}

fn setup(s: &mut App, waker: Waker) {
    // Marked once, then re-marked before each phase: with `TP_PROFILE` unset this is all the
    // instrumentation costs.
    let mut t = Instant::now();
    let images = ImageCache::new(waker.clone());
    s.logo = Some(images.load(&include_bytes!("../assets/logo-96.png")[..]));
    // The printer bodies are drawn as SVGs, rasterized sharp for high-DPI screens.
    s.printer_art = Some(images.svg(&include_bytes!("../assets/printer.svg")[..], 600.0, 3.0));
    s.printer_art_label = Some(images.svg(&include_bytes!("../assets/label-printer.svg")[..], 600.0, 3.0));
    s.images = Some(images);
    profile("art", t);
    t = Instant::now();
    s.reload_themes();
    profile("themes", t);
    // A snapshot draws one frame, so it needs every theme's picture now. A real window leaves
    // them to `tick_theme_thumbs`, which spreads the 93 of them over the first frames.
    if rune::is_headless() {
        t = Instant::now();
        s.make_theme_thumbs(true);
        profile("thumbs", t);
    }
    t = Instant::now();
    let review = std::env::args().any(|a| a == "--review");
    let headless = std::env::args().any(|a| a.starts_with("--snap") || a.starts_with("--tree"));
    // `--print-label` is a QA flag that arms a real print: it has no meaning in review mode.
    let print_label_once = std::env::args().any(|a| a == "--print-label") && !review;
    if review {
        // Safety gate for an automated agent clicking the real window: no Bluetooth worker, no
        // IPC/MCP server and no update check are started at all, so no thread exists that could
        // reach a printer. The saved look is still loaded so the window is the familiar one.
        s.review_mode = true;
        // Guard persistence here as well: view code can call `settings::save` directly (the
        // "restore defaults" buttons), and none of those writes may survive the session.
        settings::set_review_mode(true);
        s.cmd = None;
        s.events = None;
        s.ipc = None;
        s.update_rx = None;
        s.auto_connect = false;
        // The watched folder would only queue pictures nothing may print.
        s.gallery.auto = false;
        // `error` is what makes the footer line and the banner name the mode: without it the
        // footer falls back to the rotating tagline (see `brand` and `error_banner` in the view).
        s.status = app::REVIEW_STATUS.into();
        s.error = Some(app::REVIEW_STATUS.into());
        let saved = settings::load();
        s.fx_on = saved.effects.unwrap_or_else(chrome::animations_enabled);
        if let Some(dir) = saved.gallery {
            s.gallery.set_dir(dir);
        }
        s.fav_themes = saved.fav_themes;
        s.space_after = saved.space_after;
        s.gallery.favorites = saved.fav_pictures;
        s.palette = style::PaletteId::from_id(&saved.palette).unwrap_or_default();
        style::set_palette(s.palette);
    } else {
        s.ipc = Some(ipc::spawn(waker.clone()));
        let (tx, rx) = ble::spawn(waker.clone());
        s.cmd = Some(tx);
        s.events = Some(rx);
        // Snapshots render one frame and must not go scanning for Bluetooth.
        if headless {
            s.auto_connect = false;
        } else {
            // Effects follow the last choice, or Windows' "Show animations" when there is none yet.
            let saved = settings::load();
            s.fx_on = saved.effects.unwrap_or_else(chrome::animations_enabled);
            if let Some(dir) = saved.gallery {
                s.gallery.set_dir(dir);
            }
            s.gallery.auto = saved.auto_print;
            s.fav_themes = saved.fav_themes;
            s.space_after = saved.space_after;
            s.gallery.favorites = saved.fav_pictures;
            s.palette = style::PaletteId::from_id(&saved.palette).unwrap_or_default();
            style::set_palette(s.palette);
            s.update_rx = Some(update::spawn(waker));
        }
    }
    profile("settings", t);
    t = Instant::now();
    // For snapshots (and tries): `TRONIC_PALETTE=matrix` wears that palette whatever was saved.
    if let Some(id) = std::env::var("TRONIC_PALETTE").ok().and_then(|v| style::PaletteId::from_id(&v)) {
        s.palette = id;
        style::set_palette(id);
    }
    // `--palette night`, next to `--snap` and `--scene`: the same ids as the chips, and the last
    // word over what the saved settings or TRONIC_PALETTE say.
    if let Some(id) = arg_after("--palette").and_then(|v| style::PaletteId::from_id(&v)) {
        s.palette = id;
        style::set_palette(id);
    }
    profile("palette", t);
    // QA/dev flag (`--print-label`): arm a single automatic label print once the label printer
    // connects. Not for normal use.
    if print_label_once {
        scene_image(s);
        s.preferred = Some("ML Printer_BLE".into());
        s.preferred_kind = Some(crate::protocol::Kind::Label);
        s.auto_connect = true;
        s.print_label_once = true;
        s.status = "Label test print armed".into();
    }
    // No printer is remembered between runs: with nothing chosen, the window opens on the printer
    // list and scans, and nothing connects until the user picks a device. Snapshots do neither.
    if !rune::is_headless() && s.preferred.is_none() {
        if review {
            // Open the same printer space as a normal run, but do not start a scan: there is no
            // worker to answer it and no radio to scan with.
            s.drawer_open = true;
            s.drawer_space = app::DrawerSpace::Printer;
            s.touch();
        } else {
            s.startup_chooser();
        }
    }
    // The chooser and the `--print-label` arming above ran since the palette mark was taken.
    t = Instant::now();
    // The frame thread paints the palette it finds when the window appears; this covers a frame
    // that already existed while the saved palette, `TRONIC_PALETTE` or `--palette` overrode it.
    chrome::repaint();
    // The notification-area icon: the printer's state at a glance, and a click that brings the
    // window back. A headless snapshot has no window to come back to, and no notification area.
    if !rune::is_headless() {
        let tray_at = Instant::now();
        tray::start(TITLE, &tray_status(s));
        profile("tray", tray_at);
    }
    profile("setup-done", *PROCESS_START.get().unwrap_or(&t));
}

/// The window gained or lost keyboard focus (Rune's `App::on_focus`, Perf 317d): losing it
/// pauses the ambient effects at once, gaining it wakes them — see `App::set_window_focused`.
/// That handler is the one focus entry point: it also syncs `App::window_active`, so the
/// gallery tick stops walking its folder while the window is put away and rescans on return.
fn on_focus(s: &mut App, focused: bool, _: &mut Tx) {
    s.set_window_focused(focused);
}

/// The Konami code, typed anywhere a text field does not have the keys.
fn on_key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    // A key reached this handler: that is activity, so the ambient pause lifts. Keys a focused
    // text editor takes do NOT pass through here — the editor consumes them first — so typing
    // is stamped separately: `on_input_change` handlers where an editor has one, and otherwise
    // `poll`'s `note_text_input_activity` comparison for `mcp_port` / `preset_name` / `code_text`.
    s.note_activity();
    // The Tx-aware entry: only here can a chord see the physical key (AZERTY digits) and
    // select the theme search text. A chord this claims never reaches the Konami feed below;
    // plain keys still do, as typing them always has.
    if s.key_shortcut_tx(e, tx) {
        return true;
    }
    match egg::pad_of(&e.key) {
        Some(pad) if s.konami.feed(pad) => {
            s.egg_fire();
            true
        }
        _ => false,
    }
}

/// Ask to be polled again in `every`, unless a timer that fires that soon is already out: every
/// poll used to start a timer of its own, and the timers piled up into a redraw storm.
fn schedule(s: &mut App, clock: f64, tx: &mut Tx, every: std::time::Duration) {
    let due = clock + every.as_secs_f64();
    if s.wake_pending.is_some_and(|d| d > clock && d <= due + 0.001) {
        return;
    }
    s.wake_pending = Some(due);
    tx.wake_after(every);
}

/// Whether an animation tick (`tick_interval`: the ghost's bob, flames fading) may ask Rune to
/// commit a fresh frame. Perf 317c: while the user drags the window by its frame, the answer is
/// no — each commit rebuilds the whole view tree, and the move repaints the throttled chrome is
/// already asking for must not grow a commit apiece. The tick's wake-up timer is kept either
/// way, so polls keep arriving during the drag and the first poll after it ends commits and
/// repaints the animated effects again; real events and `dirty` still commit at any time.
fn tick_commits(moving: bool, every: Option<std::time::Duration>) -> bool {
    every.is_some() && !moving
}

/// What the notification-area icon says: the window title's words, with the app's name kept apart
/// by a dash. Offline is stated plainly, since from the tray that is the one thing worth a glance.
fn tray_status(s: &App) -> String {
    if s.link == app::Link::Offline && !s.printing.is_busy() {
        return "Offline".into();
    }
    s.window_title().replacen(" · ", " — ", 1)
}

fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    // Once per process, at the first poll whatever its clock: how long from `main` to the window
    // asking for its first frame.
    note_first_poll();
    s.clock = clock;
    if s.wake_pending.is_some_and(|d| d <= clock) {
        s.wake_pending = None;
    }
    // The pointer moved since the last poll: that is activity (Perf 317d), so the ambient
    // pause's idle clock restarts — suspending the bob while somebody is moving the mouse
    // over the window would freeze the ghost under their hand. `pointer_at` itself is stamped
    // by the view's pointer-move handler; only a genuine change counts, once per poll.
    if s.pointer_at.is_some() && s.pointer_at != s.pointer_seen {
        s.pointer_seen = s.pointer_at;
        s.note_activity();
    }
    // Typing in a small editor (`mcp_port`, `preset_name`, `code_text`) is activity too, even
    // though the focused editor takes those keys before `on_key` (see `note_text_input_activity`).
    s.note_text_input_activity();
    let now = Instant::now();
    let events: Vec<ble::Event> = s.events.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
    let messages: Vec<ipc::IpcMsg> = s.ipc.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
    let mut changed = !events.is_empty() || !messages.is_empty();
    if let Some(found) = s.update_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        s.update = Some(found);
        changed = true;
    }
    for e in events {
        s.apply(e);
    }
    for m in messages {
        s.handle_ipc(m, now);
    }
    let (was_busy, was_link) = (s.printing.is_busy(), s.link.clone());
    for again in [s.tick_connection(now), s.tick_terminal(now), s.tick_gallery(now), s.tick_custom_themes(now)].into_iter().flatten() {
        schedule(s, clock, tx, again);
    }
    // A small picture was drawn: the view must show it, but the ticket itself did not change.
    if let Some(again) = s.tick_theme_thumbs() {
        changed = true;
        schedule(s, clock, tx, again);
    }
    changed |= s.printing.is_busy() != was_busy || s.link != was_link;
    // Perf 317d: re-derive the ambient pause from where things stand now — focus, the time
    // since the last activity, a print in flight, a drag — before the tick is read, so a
    // just-lost focus stops the bob tick at once and a waking print or drag starts it again.
    // (The pointer stamp above and `note_activity` clear it eagerly; this pass is what puts
    // it back on in a background window, where nobody is looking at the effects.)
    s.refresh_ambient_pause();
    // Flames fading, an error shaking: the view moves with the clock for now. While the window
    // itself is being dragged the tick keeps its wake-up timer but stops committing frames
    // (Perf 317c, see tick_commits); real events and dirty above still commit during the drag.
    if let Some(every) = s.tick_interval() {
        changed |= tick_commits(chrome::window_moving(), Some(every));
        schedule(s, clock, tx, every);
    }
    // The line under the wordmark changes every minute, and types itself out only then.
    if s.tick_tagline(clock) {
        changed = true;
    }
    schedule(s, clock, tx, std::time::Duration::from_secs_f64(app::TAGLINE_TURN - clock % app::TAGLINE_TURN + 0.05));
    // The ghost drifts to another spot round the ticket every half minute, and only then is the
    // view redrawn for the move (the slow bob redraws it in between).
    if s.tick_ghost(clock) {
        changed = true;
    }
    if s.fx_on {
        let wait = (app::GHOST_MOVE - (clock - s.ghost_moved_at)).max(0.05);
        schedule(s, clock, tx, std::time::Duration::from_secs_f64(wait));
    }
    // The lean a drag gives the ghost fades on its own: a few frames of sway, then it rests. It
    // answers the hand, so it fades with effects off too.
    if let Some(every) = s.tick_ghost_swing(clock) {
        changed = true;
        schedule(s, clock, tx, every);
    }
    // The ghost says something else every quarter of an hour, and only then is the view redrawn.
    if s.composed.is_err() {
        let turn = (clock / app::GHOST_TURN) as u64;
        if turn != s.ghost_turn {
            s.ghost_turn = turn;
            changed = true;
        }
        schedule(s, clock, tx, std::time::Duration::from_secs_f64(app::GHOST_TURN - clock % app::GHOST_TURN + 0.05));
    }
    // QA/dev: one-shot label test print once the label printer comes online.
    if s.print_label_once && matches!(s.link, app::Link::Online(_)) {
        s.print_label_once = false;
        s.refresh();
        s.print();
        s.touch();
        changed = true;
    }
    // A click may have cleared `error` (the ghost bubble) or overwritten `status` on the way
    // through a refused Connect/Print. Keep naming the mode, but leave genuine later errors alone.
    s.reaffirm_review_banner();
    let title = s.window_title();
    if title != s.title_shown {
        tx.set_title(title.clone());
        s.title_shown = title;
    }
    // The tray icon says what the title bar says, at a glance. `announce` ignores an unchanged
    // status, so calling it every frame costs a comparison.
    tray::announce(&tray_status(s));
    if s.dirty {
        s.refresh();
        changed = true;
    }
    changed
}

/// Named states for headless snapshots: `--snap out.png --scene text`.
fn scene_text(s: &mut App) {
    s.drawer_open = false;
    s.text = rune::TextEdit::new("Hello from Windows!\nGroceries:\n- bread\n- coffee\n- more coffee");
}

/// Same Text state, but the App settings popover is open so the gallery controls can be
/// checked in a snapshot. `scene_text` already folds the left drawer.
fn scene_app_settings(s: &mut App) {
    scene_text(s);
    s.active_popover = Some(Popover::App);
}

/// Two pictograms on a composed Plain ticket, with the Pictograms popover open so the pictogram
/// chips - with the chosen ones lit coral - are on screen.
fn scene_icon(s: &mut App) {
    scene_online(s);
    s.set_theme(render::Theme::Plain);
    s.text = rune::TextEdit::new("Bonjour, la maison.");
    s.active_popover = Some(Popover::Pictograms);
    s.add_icon("heart-fill");
    s.add_icon("star-fill");
    s.move_icon(1, 200, 0);
    // `with_icon` adds the pictogram row in `refresh`, which a single headless frame may skip.
    s.refresh();
}

/// The Fonts popover, as the toolbar's Font trigger opens it on a Plain sheet (the trigger
/// itself only exists there). `set_theme` swaps in the new theme's own body, so the scene's
/// text goes back on after it, and `refresh` composes it for the single headless frame.
fn scene_fonts(s: &mut App) {
    scene_online(s);
    s.set_theme(render::Theme::Plain);
    s.text = rune::TextEdit::new("Hello from Windows!\nGroceries:\n- bread\n- coffee");
    s.active_popover = Some(Popover::Fonts);
    s.refresh();
}

/// The Frames popover over a Receipt: the Frame trigger is hidden on Plain, where a frame has
/// nothing to draw around, so the scene needs a themed ticket for its list to mean anything.
fn scene_frames(s: &mut App) {
    scene_online(s);
    s.set_theme(render::Theme::Receipt);
    s.active_popover = Some(Popover::Frames);
    s.refresh();
}

/// The Presets popover in Text mode: the name box and Save, over whatever ticket is on stage.
fn scene_presets(s: &mut App) {
    scene_online(s);
    s.active_popover = Some(Popover::Presets);
    s.refresh();
}

fn scene_theme(s: &mut App) {
    scene_online(s);
    s.text = rune::TextEdit::new("");
    s.set_theme(render::Theme::Receipt);
    s.fav_themes = vec![render::Theme::Receipt.id().into(), render::Theme::Fortune.id().into()];
}

/// A receipt whose own pictogram slot is filled, so the composed ticket carries the icon drawn
/// at `RECEIPT_ICON_X/Y` in `render/theme.rs`. The icon row is added in `refresh`, which a single
/// headless frame may skip, so it is called explicitly here.
fn scene_receipt_icon(s: &mut App) {
    scene_online(s);
    s.text = rune::TextEdit::new("");
    s.set_theme(render::Theme::Receipt);
    s.add_icon("heart-fill");
    s.refresh();
}

/// A silly form with its parts outlined, ready to be written on. The drawer is open: the theme
/// gallery is where a different form is picked.
fn scene_form(s: &mut App) {
    scene_online(s);
    s.drawer_open = true;
    s.text = rune::TextEdit::new("");
    s.set_theme(render::Theme::Complaint);
    s.text = rune::TextEdit::new("The coffee machine ate my coin and gave me nothing.");
    s.edit_for("name").replace_text("Alex");
    s.touch();
}

/// A long form whose whole ticket has to fit on the stage.
fn scene_butthurt(s: &mut App) {
    scene_online(s);
    s.set_theme(render::Theme::Butthurt);
    s.text = rune::TextEdit::new(render::Theme::Butthurt.sample());
    s.edit_for("user").replace_text("u/xX_prompt_Xx");
    s.edit_for("provider").replace_text("OpenCode");
    s.edit_for("model").replace_text("DeepSeek v4.1 Flash");
    s.touch();
}

/// The tweet: avatar placeholder, name, handle, text and numbers.
fn scene_tweet(s: &mut App) {
    scene_online(s);
    s.set_theme(render::Theme::Tweet);
    s.text = rune::TextEdit::new(render::Theme::Tweet.sample());
    s.edit_for("name").replace_text("Alex");
    s.edit_for("handle").replace_text("@alex");
    s.edit_for("stats").replace_text("1.2K likes · 348 reposts · 92 quotes");
    s.edit_for("footer").replace_text("printed, not posted");
    s.touch();
}

/// A fine: the amount box, its caption and the UNPAID stamp over the total.
fn scene_fine(s: &mut App) {
    scene_online(s);
    s.set_theme(render::Theme::Fine);
    s.text = rune::TextEdit::new(render::Theme::Fine.sample());
    s.edit_for("offender").replace_text("Citizen");
    s.edit_for("amount").replace_text("42.00");
    s.edit_for("number").replace_text("000123");
    s.touch();
}

/// Big lines in different typefaces.
fn scene_salad(s: &mut App) {
    scene_online(s);
    s.set_theme(render::Theme::FontSalad);
    s.text = rune::TextEdit::new(render::Theme::FontSalad.sample());
    s.touch();
}

/// The same form with the message being typed on the paper.
fn scene_write(s: &mut App) {
    scene_form(s);
    s.refresh();
    s.edit_region("body");
}

/// A theme with one part being written on (or, for a theme that cannot be read, in the bar).
fn writing(s: &mut App, theme: render::Theme, key: &str) {
    scene_online(s);
    s.set_theme(theme);
    s.text = rune::TextEdit::new(theme.sample());
    s.refresh();
    s.edit_region(key);
}

fn scene_write_receipt(s: &mut App) {
    writing(s, render::Theme::Receipt, "store");
}

fn scene_write_parchment(s: &mut App) {
    writing(s, render::Theme::Parchment, "body");
}

fn scene_write_diploma(s: &mut App) {
    writing(s, render::Theme::Diploma, "name");
}

fn scene_write_flight(s: &mut App) {
    writing(s, render::Theme::Flight, "from");
}

fn scene_write_banner(s: &mut App) {
    writing(s, render::Theme::Banner, "body");
    s.text = rune::TextEdit::new("lolol");
}

fn scene_write_wanted(s: &mut App) {
    writing(s, render::Theme::Wanted, "reward");
}

fn scene_online(s: &mut App) {
    scene_text(s);
    s.link = app::Link::Online("Mini Pocket Printer_BLE".into());
    s.battery = Some(87);
    s.status = "Connected to Mini Pocket Printer_BLE".into();
}

/// The label printer: chosen by the user, connected. Photos print on it, text does not.
fn scene_label_online(s: &mut App) {
    scene_text(s);
    s.link = app::Link::Online("ML Printer_BLE".into());
    // A real "connected to a chosen label printer" state: preferred + kind are set, so
    // `label_online()` is true through the same check the print path uses.
    s.preferred = Some("ML Printer_BLE".into());
    s.preferred_kind = Some(crate::protocol::Kind::Label);
    s.rssi = Some(-51);
    s.battery = None;
    s.info = crate::ble::DeviceInfo { model: Some("A2Y".into()), firmware: Some("V1.06LY".into()), ..crate::ble::DeviceInfo::default() };
    s.status = voice::label_unprintable().into();
    // A blank `Plain` sheet would show an empty tag: put a label theme on the stage so the
    // snapshot shows what the label printer actually receives.
    s.set_theme(render::Theme::LabelAddress);
}

/// The opened-on label: the food pictogram sits in its reserved square, picked in the settings
/// drawer. The "Picture" field must not become a write box on the paper.
fn scene_label_opened(s: &mut App) {
    scene_label_online(s);
    s.set_theme(render::Theme::LabelOpened);
    s.edit_for("name").replace_text("YAOURT");
    s.edit_for("date").replace_text("20/11/2026");
    s.edit_for("icon").replace_text("cup-hot-fill");
    s.refresh();
}

/// The Printers popover: which device will print, over the label printer's ticket.
fn scene_printers(s: &mut App) {
    scene_label_online(s);
    s.active_popover = Some(Popover::Printers);
}

/// The Print options popover: density, copies and paper, with the label printer connected.
fn scene_print(s: &mut App) {
    scene_label_online(s);
    s.active_popover = Some(Popover::PrintOpts);
}

/// The same popover on a pocket printer, where Copies and Space after actually exist (the
/// label scene above hides both). The pick is spelled out — preferred name and Pocket kind —
/// so `on_a_label_printer` answers false through the same check the print path uses.
fn scene_print_pocket(s: &mut App) {
    scene_online(s);
    s.preferred = Some("Mini Pocket Printer_BLE".into());
    s.preferred_kind = Some(crate::protocol::Kind::Pocket);
    s.active_popover = Some(Popover::PrintOpts);
    s.refresh();
}

/// An image preview on the label printer (Mode Image, link label): photos print, text does not.
fn scene_label_image(s: &mut App) {
    scene_image(s);
    s.link = app::Link::Online("ML Printer_BLE".into());
    s.preferred = Some("ML Printer_BLE".into());
    s.preferred_kind = Some(crate::protocol::Kind::Label);
    s.rssi = Some(-51);
    s.battery = None;
    s.info = crate::ble::DeviceInfo { model: Some("A2Y".into()), firmware: Some("V1.06LY".into()), ..crate::ble::DeviceInfo::default() };
    s.status = "Connected to ML Printer_BLE".into();
}

fn scene_printing(s: &mut App) {
    scene_online(s);
    s.fx_on = true;
    s.printing = app::Printing::Running { progress: 0.45 };
    s.status = voice::printing(0.45).into();
}

fn scene_ghost(s: &mut App) {
    s.drawer_open = false;
    s.fx_on = true;
}

/// The ghost looking toward the top-left, for checking that the eyes follow the pointer.
fn scene_look(s: &mut App) {
    scene_ghost_online(s);
    s.pointer_at = Some((120.0, 120.0));
}

fn scene_ghost_online(s: &mut App) {
    s.fx_on = true;
    s.link = app::Link::Online("Mini Pocket Printer".into());
    s.text = rune::TextEdit::new("");
}

fn scene_connecting(s: &mut App) {
    s.fx_on = true;
    s.link = app::Link::Connecting;
    s.status = voice::connecting(1).into();
}

fn scene_done(s: &mut App) {
    scene_online(s);
    s.fx_on = true;
    s.printing = app::Printing::Done { at: 0.0 };
    s.press_at = Some(0.0);
}

fn scene_drag(s: &mut App) {
    scene_gallery(s);
    s.drag = Some(app::ThumbDrag { path: s.gallery.selected.clone().unwrap_or_default(), theme: None, travel: 120.0 });
    s.pointer = Some((1180.0, 640.0));
    s.over_stage = true;
}

fn scene_egg(s: &mut App) {
    scene_online(s);
    s.fx_on = true;
    s.egg_fire();
}

fn scene_error(s: &mut App) {
    scene_text(s);
    s.error = Some("Printer not found. Switch it on, close the phone app, turn the phone's Bluetooth off and keep the printer close to the PC.".into());
}

/// Serializes the gallery scenes' setup: both write the same temp folder, and the two gallery
/// tests run on parallel threads — one must not read a picture the other is rewriting.
static SCENE_GALLERY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// One made-up scene picture at `path`, so the gallery scenes can be photographed without
/// anyone's memes. The hue turns with `i`, so neighbours stay tellable apart.
fn save_scene_meme(path: &std::path::Path, i: u32) {
    use image::{Rgba, RgbaImage};
    let img = RgbaImage::from_fn(160, 160, |x, y| {
        let (fx, fy) = (x as f32 / 160.0, y as f32 / 160.0);
        let hue = (i as f32 * 0.11 + fx * 0.3) % 1.0;
        let ring = (((fx - 0.5).powi(2) + (fy - 0.5).powi(2)).sqrt() * (6.0 + i as f32)).sin() * 0.5 + 0.5;
        let v = (0.25 + 0.75 * ring) * (0.6 + 0.4 * fy);
        Rgba([(255.0 * v * (0.5 + 0.5 * hue)) as u8, (255.0 * v * (1.0 - hue)) as u8, (255.0 * v * (0.3 + 0.7 * fx)) as u8, 255])
    });
    let _ = img.save(path);
}

/// The scene gallery's root folder in the temp dir, (re)filled with ten made-up pictures.
/// Recreated from scratch each time: a snap must show this scene's pictures, never leftovers
/// an earlier run dropped in the shared temp folder.
fn scene_gallery_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("tronic-scene-gallery");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    for i in 0..10u32 {
        save_scene_meme(&dir.join(format!("meme-{i:02}.png")), i);
    }
    dir
}

/// The gallery with a picture picked, as a thumbnail click leaves it: the picked picture on
/// the paper, the drawer open, effects on. Two traps made the old setup photograph blank —
/// setting `gallery.selected` alone never loads `source` (the paper then holds the blank
/// sheet an empty Image tab shows), and `switch_mode` stamps the ghost's typewriter at the
/// snapshot's clock 0, so with effects on its bubble had typed out nothing. Picking through
/// `pick_from_gallery` — the click's own path — loads the source and sets the mode without
/// that stamp, so the first line sits there whole; `refresh` then composes the picture for
/// the single headless frame, whose poll may skip the dirty rebuild.
fn scene_gallery(s: &mut App) {
    let _guard = SCENE_GALLERY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = scene_gallery_dir();
    scene_online(s);
    s.drawer_open = true;
    s.gallery.set_dir(dir.clone());
    s.gallery.auto = true;
    s.pick_from_gallery(dir.join("meme-03.png"));
    s.gallery.favorites = vec![dir.join("meme-07.png"), dir.join("meme-02.png")];
    s.fx_on = true;
    s.refresh();
}

/// Inside the gallery's `holidays` sub-folder: breadcrumb and Back button over that folder's
/// own pictures, one of them picked onto the paper. The folder is entered here but deliberately
/// not walked: `set_dir` forces the poll's first rescan, and that walk finding `changed` is
/// what makes the thumbnails (`tick_gallery`). Walking it here instead made the poll see no
/// change and skip them, leaving blank tiles on the single headless frame.
fn scene_gallery_subdir(s: &mut App) {
    let _guard = SCENE_GALLERY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = scene_gallery_dir();
    let sub = dir.join("holidays");
    let _ = std::fs::create_dir_all(&sub);
    for i in 0..4u32 {
        save_scene_meme(&sub.join(format!("meme-{:02}.png", 20 + i)), 20 + i);
    }
    scene_online(s);
    s.drawer_open = true;
    s.gallery.set_dir(dir.clone());
    s.gallery.auto = true;
    s.gallery.favorites = vec![sub.join("meme-23.png")];
    s.enter_gallery_folder(std::path::PathBuf::from("holidays"));
    s.pick_from_gallery(sub.join("meme-21.png"));
    s.fx_on = true;
    s.refresh();
}

fn scene_qr(s: &mut App) {
    s.switch_mode(app::Mode::Codes);
    s.code_text = rune::TextEdit::new("https://github.com/dimer47/PocketPrinter5890");
}

fn scene_image(s: &mut App) {
    use image::{DynamicImage, Rgba, RgbaImage};
    let gradient = RgbaImage::from_fn(256, 160, |x, y| {
        let v = ((x as f32 / 255.0) * 200.0 + (y as f32 / 160.0) * 55.0) as u8;
        Rgba([v, v, v, 255])
    });
    s.switch_mode(app::Mode::Image);
    s.source = Some(render::Source::from_image("gradient.png", DynamicImage::ImageRgba8(gradient)));
}

/// The Image "More" popover over the gradient picture, with the 30×14 label crop already on
/// so its Crop X/Y sliders are on screen, not just the switch that turns the crop on. The
/// popover is set after `scene_image` because `switch_mode` closes whatever popover is open.
fn scene_image_more(s: &mut App) {
    scene_image(s);
    s.pic_opts.crop = Some(render::Crop::centered(30.0 / 14.0));
    s.active_popover = Some(Popover::ImageMore);
    s.refresh();
}

fn scene_terminal(s: &mut App) {
    s.switch_mode(app::Mode::Terminal);
    s.drawer_open = true;
    s.term.live = true;
    let now = Instant::now();
    // The crate version, so the fake build never advertises a release we shipped without.
    for line in [
        "$ cargo build",
        concat!("   Compiling tronic-printer v", env!("CARGO_PKG_VERSION")),
        "warning: unused variable `x`",
        "    Finished `dev` profile in 3.2s",
    ] {
        s.term.push(line, now);
    }
}

fn main() {
    let _ = PROCESS_START.set(Instant::now());
    // Only a real window has a frame to paint; headless snapshots skip it.
    if !std::env::args().any(|a| a.starts_with("--snap") || a.starts_with("--tree")) {
        chrome::dress_when_ready(TITLE);
    }
    let spec = AppSpec::<App> {
        scenes: &[("text", scene_text), ("app-settings", scene_app_settings), ("icon", scene_icon), ("fonts", scene_fonts), ("frames", scene_frames), ("presets", scene_presets), ("online", scene_online), ("label-online", scene_label_online), ("label-opened", scene_label_opened), ("label-image", scene_label_image), ("printers", scene_printers), ("print", scene_print), ("print-pocket", scene_print_pocket), ("gallery", scene_gallery), ("gallery-subdir", scene_gallery_subdir), ("drag", scene_drag), ("printing", scene_printing), ("ghost", scene_ghost), ("ghost-online", scene_ghost_online), ("look", scene_look), ("connecting", scene_connecting), ("done", scene_done), ("egg", scene_egg), ("error", scene_error), ("qr", scene_qr), ("image", scene_image), ("image-more", scene_image_more), ("terminal", scene_terminal), ("theme", scene_theme), ("receipt-icon", scene_receipt_icon), ("form", scene_form), ("butthurt", scene_butthurt), ("tweet", scene_tweet), ("fine", scene_fine), ("salad", scene_salad), ("write", scene_write), ("write-receipt", scene_write_receipt), ("write-parchment", scene_write_parchment), ("write-diploma", scene_write_diploma), ("write-flight", scene_write_flight), ("write-wanted", scene_write_wanted), ("write-banner", scene_write_banner)],
        min_size: Some((1140.0, 640.0)),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(TITLE, (1180.0, 940.0), App::default, ui::view)
    };
    // The compositor draws the frame, adding GPU effects at the view's effect slots. On focus
    // loss the ambient effects pause at once (Perf 317d); nobody is looking at a background
    // window, and its effects clock resumes where it stopped when focus returns.
    rune::App::new(spec).on_focus(on_focus).compositor(fx::Gfx::default()).run();
}

#[cfg(test)]
mod tests {
    use super::{
        profile_line, scene_fonts, scene_frames, scene_gallery, scene_gallery_subdir, scene_image_more, scene_label_online,
        scene_presets, scene_print_pocket, tick_commits, tray_status,
    };
    use crate::app::{App, Link, Mode, Popover};

    #[test]
    fn the_profiler_writes_one_line_of_whole_milliseconds() {
        // The line is `tp-profile: <phase>: <ms> ms`, a whole number of milliseconds, so a run can
        // be read with a grep and the numbers compared between passes.
        assert_eq!(profile_line("art", 0.0), "tp-profile: art: 0 ms");
        assert_eq!(profile_line("themes", 1.4), "tp-profile: themes: 1 ms");
        assert_eq!(profile_line("first-poll", 1165.0), "tp-profile: first-poll: 1165 ms");
        assert_eq!(profile_line("setup-done", 79.6), "tp-profile: setup-done: 80 ms", "rounded, not truncated");
        // Whole milliseconds, so the decimal point never appears between the phase and `ms`.
        let line = profile_line("thumbs", 3540.9);
        assert_eq!(line.matches(':').count(), 2, "{line}");
        assert!(line.ends_with(" ms") && !line.contains('.'), "{line}");
    }

    #[test]
    fn the_tray_says_offline_plainly_and_the_battery_when_connected() {
        // The tooltip is the window title with its separator swapped for a dash, so what the tray
        // shows is exactly what the taskbar button says. Offline is the one word worth a glance.
        let mut s = App::default();
        assert_eq!(tray_status(&s), "Offline");
        s.link = Link::Online("Mini Pocket Printer_BLE".into());
        s.battery = Some(87);
        assert_eq!(tray_status(&s), "Tronic Printer — Connected · 87%");
        s.battery = None;
        assert_eq!(tray_status(&s), "Tronic Printer — Connected");
        s.link = Link::Connecting;
        assert_eq!(tray_status(&s), "Tronic Printer — Connecting…");
    }

    #[test]
    fn the_label_snapshot_shows_a_label_theme() {
        // The snapshot is the only place the label state is looked at on screen, and a `Plain`
        // theme there draws an empty tag: the scene has to pick a label theme itself.
        let mut s = App::default();
        scene_label_online(&mut s);
        assert_eq!(s.theme, crate::render::Theme::LabelAddress, "the address tag, not a blank sheet");
        // Picking the theme must not lose the connection the scene exists to show.
        assert!(matches!(s.link, Link::Online(ref name) if name == "ML Printer_BLE"), "{:?}", s.link);
        assert_eq!(s.preferred.as_deref(), Some("ML Printer_BLE"));
        assert_eq!(s.preferred_kind, Some(crate::protocol::Kind::Label));
        assert_eq!(s.rssi, Some(-51));
        assert_eq!(s.status, crate::voice::label_unprintable());
    }

    /// Perf 317c: an animation tick commits a frame only outside a window drag. Mid-drag the
    /// tick still exists (the wake-up timer is what `poll` schedules from it), it just must not
    /// ask Rune to rebuild the view tree for every move repaint; with no tick at all there is
    /// nothing to commit either way.
    #[test]
    fn an_animation_tick_commits_only_outside_a_window_drag() {
        let tick = Some(std::time::Duration::from_millis(16));
        assert!(tick_commits(false, tick));
        assert!(!tick_commits(true, tick));
        assert!(!tick_commits(false, None));
        assert!(!tick_commits(true, None));
    }

    /// The Atelier popover snapshots: each scene must leave exactly the state its toolbar
    /// trigger leaves — mode, theme or printer kind, and the popover open — with a composed
    /// ticket behind it, since a single headless frame rebuilds nothing on its own. Fonts
    /// only exists on Plain, Frames is hidden there, and PrintOpts shows Copies and Space
    /// after only off a label printer, so those pairings are the point of the scenes.
    #[test]
    fn the_popover_scenes_open_their_popover_on_the_state_that_shows_it() {
        let mut s = App::default();
        scene_fonts(&mut s);
        assert_eq!(s.mode, Mode::Text);
        assert_eq!(s.theme, crate::render::Theme::Plain, "the Font trigger only exists on Plain");
        assert_eq!(s.active_popover, Some(Popover::Fonts));
        assert!(s.composed.is_ok(), "the Plain sheet behind Fonts is composed: {:?}", s.composed.err());

        let mut s = App::default();
        scene_frames(&mut s);
        assert_eq!(s.mode, Mode::Text);
        assert_ne!(s.theme, crate::render::Theme::Plain, "the Frame trigger is hidden on Plain");
        assert_eq!(s.active_popover, Some(Popover::Frames));
        assert!(s.composed.is_ok(), "the themed ticket behind Frames is composed: {:?}", s.composed.err());

        let mut s = App::default();
        scene_presets(&mut s);
        assert_eq!(s.mode, Mode::Text);
        assert_eq!(s.active_popover, Some(Popover::Presets));
        assert!(s.composed.is_ok(), "the ticket behind Presets is composed: {:?}", s.composed.err());

        let mut s = App::default();
        scene_image_more(&mut s);
        assert_eq!(s.mode, Mode::Image);
        assert_eq!(s.active_popover, Some(Popover::ImageMore));
        assert!(s.source.is_some(), "the picture the More popover dresses is there");
        assert!(s.pic_opts.crop.is_some(), "the crop is on, so the Crop X/Y sliders show");
        assert!(s.composed.is_ok(), "the picture behind More is composed: {:?}", s.composed.err());

        let mut s = App::default();
        scene_print_pocket(&mut s);
        assert_eq!(s.active_popover, Some(Popover::PrintOpts));
        assert_eq!(s.preferred_kind, Some(crate::protocol::Kind::Pocket));
        assert!(!s.on_a_label_printer(), "Copies and Space after only show off a label printer");
        assert!(s.composed.is_ok(), "the ticket behind PrintOpts is composed: {:?}", s.composed.err());
    }

    /// The gallery snapshot regression: picking a thumbnail must put its picture on the paper
    /// and leave the ghost's bubble whole on the first frame. `selected` alone loaded no
    /// source (a blank sheet), and `switch_mode` started the typewriter at clock 0 (an empty
    /// bubble with effects on); the scene now picks like a click does. The sub-folder scene
    /// must additionally stand inside `holidays`, picture picked there too.
    #[test]
    fn the_gallery_scenes_pick_a_picture_and_leave_the_ghost_whole() {
        let mut s = App::default();
        scene_gallery(&mut s);
        assert_eq!(s.mode, Mode::Image);
        assert!(s.drawer_open);
        assert!(s.source.is_some(), "the picked picture is loaded as the source, not only selected");
        assert_eq!(
            s.gallery.selected.as_deref().and_then(|p| p.file_name()),
            Some(std::ffi::OsStr::new("meme-03.png")),
            "meme-03 is the picked one: {:?}",
            s.gallery.selected
        );
        assert!(s.composed.is_ok(), "the picked picture is composed on the paper: {:?}", s.composed.err());
        let (shown, typing) = s.ghost_line_shown();
        assert_eq!(shown, s.ghost_line(), "the bubble shows its full line on the single frame");
        assert!(!typing, "and is not mid-typewriter at clock 0");

        let mut s = App::default();
        scene_gallery_subdir(&mut s);
        assert_eq!(s.mode, Mode::Image);
        assert!(s.drawer_open);
        assert_eq!(
            s.gallery.view_folder.as_deref(),
            Some(std::path::Path::new("holidays")),
            "the view stands inside the sub-folder, breadcrumb and Back with it"
        );
        assert!(s.source.is_some(), "a sub-folder picture is picked onto the paper");
        assert!(
            s.gallery.selected.as_ref().is_some_and(|p| p.parent().is_some_and(|parent| parent.ends_with("holidays"))),
            "the pick comes from holidays itself: {:?}",
            s.gallery.selected
        );
        assert!(s.composed.is_ok(), "the sub-folder picture is composed: {:?}", s.composed.err());
        assert_eq!(s.ghost_line_shown().0, s.ghost_line(), "its bubble is whole too");
    }
}
