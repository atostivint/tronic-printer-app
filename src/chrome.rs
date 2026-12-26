//! A title bar that belongs to the app. Rune keeps the native Windows frame, so once the window
//! exists we ask Windows 11's compositor to paint that frame in the app's colours: dark
//! controls, the palette's caption colour, a hairline border and round corners. The colours come
//! from `style::pal()`, so a palette change repaints the frame along with the body.
//!
//! Windows only. On Linux and macOS the window keeps the desktop's own frame and everything
//! here is a no-op.

// The fields are read by the Windows implementation only.
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Look {
    pub caption: u32,
    pub text: u32,
    pub border: u32,
}

/// Windows wants `0x00BBGGRR`.
#[cfg_attr(not(windows), allow(dead_code))]
pub const fn colorref(rgb: u32) -> u32 {
    ((rgb & 0xff) << 16) | (rgb & 0xff00) | ((rgb >> 16) & 0xff)
}

#[cfg(windows)]
pub use win::{animations_enabled, dress_when_ready, repaint, show_window, window_moving};

/// There is no "Show animations" setting to read here: effects start on.
#[cfg(not(windows))]
pub fn animations_enabled() -> bool {
    true
}

/// The desktop draws the frame; nothing to do.
#[cfg(not(windows))]
pub fn dress_when_ready(_title: &'static str) {}

/// The desktop draws the frame; there is nothing to repaint either.
#[cfg(not(windows))]
pub fn repaint() {}

/// The desktop has no enter/exit size-move pair to track: the window is never mid-drag here.
#[cfg(not(windows))]
pub fn window_moving() -> bool {
    false
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
    use windows::Win32::Graphics::Gdi::InvalidateRect;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, EnumWindows, GWLP_WNDPROC, GetSystemMetrics, GetWindowTextW, GetWindowThreadProcessId, IMAGE_ICON, IsIconic, IsWindow,
        IsWindowVisible, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON, SM_CXSMICON, SPI_GETCLIENTAREAANIMATION, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
        GetWindowRect, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, SystemParametersInfoW,
        WM_CLOSE, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_MOVE, WM_SETICON, WM_WINDOWPOSCHANGED, WNDPROC,
    };
    use windows::core::{BOOL, PCWSTR};

    use super::{Look, colorref};

    /// Whether Windows' "Show animations" setting is on. Effects default to off when it is not.
    pub fn animations_enabled() -> bool {
        let mut on = BOOL(1);
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut BOOL as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
        ok.is_err() || on.as_bool()
    }

    const DARK_MODE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(20);
    const CORNERS: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(33);
    const BORDER: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(34);
    const CAPTION: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(35);
    const CAPTION_TEXT: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(36);
    const ROUND: u32 = 2;

    /// The frame colours of the palette being worn, read now: `set_palette` changes the answer.
    fn look() -> Look {
        let frame = crate::style::pal().frame;
        Look { caption: frame.caption, text: frame.text, border: frame.border }
    }

    /// The window we dressed, as a raw handle so this thread-safe cell can hold it. 0 until the
    /// window has been found.
    static DRESSED: AtomicIsize = AtomicIsize::new(0);

    /// The procedure the window had before ours (the GUI toolkit's own), as a raw address: 0 until
    /// the subclass is installed. Kept so every message but the close goes where it used to.
    static OLD_PROC: AtomicIsize = AtomicIsize::new(0);

    /// Perf 317b: at most one move-triggered full repaint per this interval while the user is
    /// dragging the window. 16 ms is one 60 Hz frame: slower than that buys nothing on a typical
    /// display, faster than that mostly repaints frames the compositor has not shown yet. The
    /// price is the TP-167 trade-off in reverse: between two throttled repaints the presented
    /// pixels can lag the pointer by up to this interval, where repainting every message left no
    /// lag but paid a full Rune frame (acquire + compositor + present) for every move message
    /// pair of a drag.
    const MOVE_REPAINT_INTERVAL_MS: u64 = 16;

    /// Clock origin for the throttle timestamps, taken at the first move decision. A monotonic
    /// process-local origin is all the comparison needs; the values never leave this module.
    static MOVE_CLOCK: OnceLock<Instant> = OnceLock::new();

    /// Whether the window is inside a move/size drag (enter .. exit size-move). Only then is the
    /// throttle applied: a plain programmatic move has no exit message to lean on for a final
    /// paint, so it keeps painting immediately (position dedupe still applies). Perf 317c reads
    /// the same flag through `window_moving` to draw a cheap plain frame for the duration of the
    /// drag: this static is the single source of truth for both decisions.
    static IN_DRAG: AtomicBool = AtomicBool::new(false);

    /// Whether the window is being dragged by its frame right now: between the enter and exit
    /// size-move messages. Read from the UI thread (poll and the compositor), written only by
    /// the subclass on the window's own thread, so a relaxed atomic is enough.
    pub fn window_moving() -> bool {
        IN_DRAG.load(Ordering::Relaxed)
    }

    /// The drag state after one subclass message, kept pure so the transition can be tested
    /// without a window: entering a size-move starts a drag, leaving one ends it, and every
    /// other message leaves the state alone.
    pub(super) fn drag_after(msg: u32, current: bool) -> bool {
        if msg == WM_ENTERSIZEMOVE {
            true
        } else if msg == WM_EXITSIZEMOVE {
            false
        } else {
            current
        }
    }

    /// The outer position last seen on a move message, packed by pack_pos.
    static LAST_SEEN_POS: AtomicU64 = AtomicU64::new(0);
    static HAS_SEEN_POS: AtomicBool = AtomicBool::new(false);

    /// The outer position and clock time of the last move-triggered invalidation we issued. A
    /// repeated position means the second half of a windowposchanged/move pair for one step, so
    /// it must not cost another frame.
    ///
    /// These statics need no per-window cell: minimize_on_close subclasses exactly one window
    /// (it returns early once OLD_PROC is set), and subclass_proc only ever runs on that window's
    /// own thread, which serialises the updates; the atomics keep the dressing thread's install
    /// race-free regardless. GWLP_USERDATA was deliberately not used: it belongs to whoever
    /// created the window (winit/Rune), and clobbering it risks their state.
    static LAST_PAINT_POS: AtomicU64 = AtomicU64::new(0);
    static HAS_PAINT_POS: AtomicBool = AtomicBool::new(false);
    static LAST_PAINT_MS: AtomicU64 = AtomicU64::new(0);

    /// The one message our subclass takes for itself: closing the window.
    pub(super) fn is_close(msg: u32) -> bool {
        msg == WM_CLOSE
    }

    /// Whether a message means the window moved, so the client needs a fresh frame.
    ///
    /// Rune only queues a redraw for `Moved` when the DPI scale changes; winit sends `Moved` from
    /// `WM_WINDOWPOSCHANGED` and its window class invalidates on resize (`CS_HREDRAW|CS_VREDRAW`)
    /// but not on a plain move. During a drag the last GPU-presented pixels are left at the old
    /// position, so the window trails the pointer — worst when the compositor rests (effects off).
    /// Marking the client dirty makes Win32 send `WM_PAINT`, which winit turns into a
    /// `RedrawRequested`, so the surface is presented again at the new position.
    pub(super) fn needs_move_repaint(msg: u32) -> bool {
        msg == WM_MOVE || msg == WM_WINDOWPOSCHANGED
    }

    /// Pack an (x, y) position into one atomic word. Pure bit movement, sign preserved by the
    /// casts through u32.
    pub(super) fn pack_pos(pos: (i32, i32)) -> u64 {
        ((pos.0 as u32 as u64) << 32) | pos.1 as u32 as u64
    }

    pub(super) fn unpack_pos(packed: u64) -> (i32, i32) {
        ((packed >> 32) as u32 as i32, packed as u32 as i32)
    }

    /// The Perf 317b decision, kept pure so it can be tested without a window: given what we last
    /// painted and when, should this move message invalidate the whole client?
    ///
    /// - A final paint (the window leaves its drag) always invalidates, even at the same position
    ///   or inside the interval: the window must land cleanly and never keep an unpainted last
    ///   frame.
    /// - The same position as the last painted one is the other half of one step's message pair
    ///   (windowposchanged + move), so it never repaints — at any time, drag or not.
    /// - Inside a drag, a new position still waits out MOVE_REPAINT_INTERVAL_MS since the last
    ///   painted frame; outside a drag there is no exit message to guarantee the landing frame,
    ///   so every distinct position paints right away.
    pub(super) fn should_invalidate_move(
        last_painted_pos: Option<(i32, i32)>,
        new_pos: (i32, i32),
        last_paint_ms: Option<u64>,
        now_ms: u64,
        in_drag: bool,
        final_paint: bool,
    ) -> bool {
        if final_paint {
            return true;
        }
        if last_painted_pos == Some(new_pos) {
            return false;
        }
        if in_drag {
            if let Some(last) = last_paint_ms {
                if now_ms.saturating_sub(last) < MOVE_REPAINT_INTERVAL_MS {
                    return false;
                }
            }
        }
        true
    }

    /// Milliseconds since the first move decision, from a monotonic clock.
    fn move_now_ms() -> u64 {
        MOVE_CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64
    }

    /// The position both move messages agree on. Their own payloads do not: a move carries client
    /// coordinates in its lparam, windowposchanged carries the outer rectangle, and the two
    /// differ by the frame. The outer rect from GetWindowRect is the same number for both halves
    /// of one step, which is what the position dedupe compares. None only when the call fails
    /// (window going away), in which case there is nothing sensible to dedupe against.
    fn move_position(hwnd: HWND) -> Option<(i32, i32)> {
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
            return None;
        }
        Some((rect.left, rect.top))
    }

    /// The position the forced exit paint may record as painted: the window's real current outer
    /// rect, and nothing else. The last seen/painted positions are deliberately not fallbacks —
    /// a stale or fabricated position recorded here would dedupe a later genuine move to that
    /// spot away, leaving it unpainted. When the rect cannot be read (None) the exit paint still
    /// happens, but it records no position, so no later move can be wrongly skipped because of it.
    pub(super) fn exit_paint_position(
        _seen_pos: Option<(i32, i32)>,
        _painted_pos: Option<(i32, i32)>,
        current_rect: Option<(i32, i32)>,
    ) -> Option<(i32, i32)> {
        current_rect
    }

    /// Record a seen move position and ask should_invalidate_move whether this one should paint;
    /// when it should, remember the position and time as the new reference. Returns true when the
    /// caller must invalidate the client. The seen position is kept even when throttled, so the
    /// guaranteed final paint on WM_EXITSIZEMOVE can reference where the drag actually ended.
    fn claim_move_repaint(new_pos: (i32, i32), final_paint: bool) -> bool {
        LAST_SEEN_POS.store(pack_pos(new_pos), Ordering::Relaxed);
        HAS_SEEN_POS.store(true, Ordering::Relaxed);
        let now_ms = move_now_ms();
        let last_painted_pos =
            HAS_PAINT_POS.load(Ordering::Relaxed).then(|| unpack_pos(LAST_PAINT_POS.load(Ordering::Relaxed)));
        let last_paint_ms = HAS_PAINT_POS.load(Ordering::Relaxed).then(|| LAST_PAINT_MS.load(Ordering::Relaxed));
        let paint = should_invalidate_move(
            last_painted_pos,
            new_pos,
            last_paint_ms,
            now_ms,
            IN_DRAG.load(Ordering::Relaxed),
            final_paint,
        );
        if paint {
            LAST_PAINT_POS.store(pack_pos(new_pos), Ordering::Relaxed);
            HAS_PAINT_POS.store(true, Ordering::Relaxed);
            LAST_PAINT_MS.store(now_ms, Ordering::Relaxed);
        }
        paint
    }

    /// Closing the window minimises it instead of destroying it, so the app (its Bluetooth link,
    /// its MCP endpoint, the tray icon) keeps running and the tray is the way back. Winit never
    /// sees the close, so its event loop does not end.
    ///
    /// A minimised window, not a hidden one: Rune keeps polling for a window it knows is shown,
    /// but a hidden one stops its turns and the app goes deaf (no MCP reply, no printer tick). A
    /// minimised window still draws nothing and still keeps the taskbar button to come back with.
    ///
    /// A move may invalidate the client (deduped and, mid-drag, throttled — see
    /// should_invalidate_move); it is still chained below, so winit sees the move. Every other
    /// message is chained to the procedure that was there before, through `CallWindowProcW`, which
    /// is what knows how to call it (a procedure cannot be called directly from Rust).
    unsafe extern "system" fn subclass_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if is_close(msg) {
            let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
            return LRESULT(0);
        }
        IN_DRAG.store(drag_after(msg, IN_DRAG.load(Ordering::Relaxed)), Ordering::Relaxed);
        if needs_move_repaint(msg) {
            // A null rect means the whole client area; no erase, the GPU frame paints it all.
            if let Some(pos) = move_position(hwnd) {
                if claim_move_repaint(pos, false) {
                    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                }
            }
        }
        if msg == WM_EXITSIZEMOVE {
            IN_DRAG.store(false, Ordering::Relaxed);
            // The guaranteed landing paint: whatever the throttle skipped during the drag, the
            // window ends its move with a fresh frame at its final position. The position recorded
            // for it is the real current rect (see exit_paint_position): an exit with no move
            // before it, or even an exit with no enter before it, must never record a made-up
            // position. If the rect cannot be read we still invalidate, but record no position.
            let seen_pos = HAS_SEEN_POS.load(Ordering::Relaxed).then(|| unpack_pos(LAST_SEEN_POS.load(Ordering::Relaxed)));
            let painted_pos = HAS_PAINT_POS.load(Ordering::Relaxed).then(|| unpack_pos(LAST_PAINT_POS.load(Ordering::Relaxed)));
            let forced = match exit_paint_position(seen_pos, painted_pos, move_position(hwnd)) {
                Some(pos) => claim_move_repaint(pos, true),
                None => true,
            };
            if forced {
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            }
        }
        let old: WNDPROC = unsafe { std::mem::transmute(OLD_PROC.load(Ordering::Relaxed)) };
        unsafe { CallWindowProcW(old, hwnd, msg, wparam, lparam) }
    }

    /// Put `subclass_proc` in front of the window's procedure, once. Called from this module's
    /// dressing thread, not from the window's: changing a procedure of a window of this same
    /// process is allowed, and the chain keeps the toolkit's own behaviour for everything else.
    fn minimize_on_close(hwnd: HWND) {
        if OLD_PROC.load(Ordering::Relaxed) != 0 {
            return;
        }
        let proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT = subclass_proc;
        // A failed call returns 0 and installs nothing; a window always had a procedure, so a 0
        // here means the subclass is not in place and must not be chained to.
        let old = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc as usize as isize) };
        if old != 0 {
            OLD_PROC.store(old, Ordering::Relaxed);
        }
    }

    /// Dress the window called `title` once it appears. Runs on its own thread and gives up after
    /// a few seconds; on Windows 10 the colour attributes are simply ignored.
    pub fn dress_when_ready(title: &'static str) {
        std::thread::spawn(move || {
            for _ in 0..100 {
                if let Some(hwnd) = find_window(title) {
                    DRESSED.store(hwnd.0 as isize, Ordering::Relaxed);
                    apply(hwnd, &look());
                    minimize_on_close(hwnd);
                    // The frame is repainted a moment after creation: once more, to be sure. The
                    // palette is read again, in case it changed in the meantime.
                    std::thread::sleep(Duration::from_millis(400));
                    paint(hwnd, &look());
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }

    /// Repaint the frame in the colours of the palette being worn, so it switches with the body
    /// without a restart. Cheap and repeatable: it is one `DwmSetWindowAttribute` per colour on the
    /// window already found, nothing is queued, and before that window exists (or after it is gone)
    /// it does nothing. `DwmSetWindowAttribute` is a plain request to the compositor for a window of
    /// this process, so calling it from the UI thread is fine.
    pub fn repaint() {
        let raw = DRESSED.load(Ordering::Relaxed);
        if raw == 0 {
            return;
        }
        let hwnd = HWND(raw as *mut c_void);
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            DRESSED.store(0, Ordering::Relaxed);
            return;
        }
        paint(hwnd, &look());
    }

    fn set(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: u32) {
        // Failures are fine: an older Windows does not know the attribute.
        let _ = unsafe { DwmSetWindowAttribute(hwnd, attribute, &value as *const u32 as *const c_void, 4) };
    }

    /// The logo, from the icon resource `build.rs` embedded (id 1), at the sizes the title bar
    /// (small) and Alt+Tab (big) want on this display.
    fn set_icons(hwnd: HWND) {
        let Ok(module) = (unsafe { GetModuleHandleW(None) }) else { return };
        let instance = HINSTANCE(module.0);
        for (kind, metric) in [(0usize, SM_CXSMICON), (1usize, SM_CXICON)] {
            let size = unsafe { GetSystemMetrics(metric) };
            if let Ok(icon) = unsafe { LoadImageW(Some(instance), PCWSTR(1 as *const u16), IMAGE_ICON, size, size, LR_DEFAULTCOLOR) } {
                unsafe { SendMessageW(hwnd, WM_SETICON, Some(WPARAM(kind)), Some(LPARAM(icon.0 as isize))) };
            }
        }
    }

    fn apply(hwnd: HWND, look: &Look) {
        set_icons(hwnd);
        paint(hwnd, look);
    }

    /// The colours alone, without touching the icon: what a palette switch needs.
    fn paint(hwnd: HWND, look: &Look) {
        set(hwnd, DARK_MODE, 1);
        set(hwnd, CORNERS, ROUND);
        set(hwnd, CAPTION, colorref(look.caption));
        set(hwnd, CAPTION_TEXT, colorref(look.text));
        set(hwnd, BORDER, colorref(look.border));
    }

    struct Search {
        /// The window's title starts with this. Only the start is fixed: the rest of the title is
        /// the status line (`Tronic Printer · Connected · 87%`), so an exact match would only find
        /// the window while the printer is offline.
        caption: &'static str,
        pid: u32,
        /// A minimised window is still ours: the tray has to find one that its close button put
        /// away.
        visible_only: bool,
        found: Option<HWND>,
    }

    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> BOOL {
        let search = unsafe { &mut *(param.0 as *mut Search) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        let shown = !search.visible_only || unsafe { IsWindowVisible(hwnd) }.as_bool();
        if pid == search.pid && shown {
            let mut buf = [0u16; 128];
            let n = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
            if String::from_utf16_lossy(&buf[..n.min(buf.len())]).starts_with(search.caption) {
                search.found = Some(hwnd);
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    /// Bring the window called `title` back to the front: restore it if it was minimised, then
    /// raise it. False when it is not there (yet, or any more). A tray click is a user gesture, so
    /// Windows normally grants the foreground.
    pub fn show_window(title: &'static str) -> bool {
        let Some(hwnd) = find_any_window(title) else { return false };
        unsafe {
            let cmd = if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW };
            let _ = ShowWindow(hwnd, cmd);
            let _ = SetForegroundWindow(hwnd);
        }
        true
    }

    /// The window whose title starts with `title`, in this process and on screen: the one to dress.
    pub fn find_window(title: &'static str) -> Option<HWND> {
        search(title, true)
    }

    /// The window whose title starts with `title`, shown or not.
    fn find_any_window(title: &'static str) -> Option<HWND> {
        search(title, false)
    }

    fn search(caption: &'static str, visible_only: bool) -> Option<HWND> {
        let mut search = Search { caption, pid: unsafe { GetCurrentProcessId() }, visible_only, found: None };
        let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize)) };
        search.found
    }
}

#[cfg(test)]
mod tests {
    use super::colorref;

    #[test]
    fn night_keeps_the_frame_the_app_was_painted_with_before() {
        // These three numbers used to be hard-coded in `main.rs`: moving them into the palettes
        // must leave Night exactly as it was.
        let night = crate::style::PaletteId::Night.palette();
        assert_eq!((night.frame.caption, night.frame.text, night.frame.border), (0x1a1228, 0xf4effa, 0x3a2d52));
    }

    #[test]
    fn colours_are_swapped_into_windows_byte_order() {
        assert_eq!(colorref(0x1a1228), 0x28121a);
        assert_eq!(colorref(0xff0000), 0x0000ff);
        assert_eq!(colorref(0x00ff00), 0x00ff00);
    }

    /// The subclass itself can only be checked by hand (a `WndProc` needs a real window and a
    /// message loop); what it decides is a pure question, and this pins the answer: the close is
    /// swallowed, and everything else — the destroy above all — still reaches Win32.
    #[cfg(windows)]
    #[test]
    fn only_the_close_is_taken_by_the_subclass() {
        use windows::Win32::UI::WindowsAndMessaging::{WM_CLOSE, WM_DESTROY, WM_NULL, WM_SYSCOMMAND};
        assert!(super::win::is_close(WM_CLOSE));
        assert!(!super::win::is_close(WM_DESTROY));
        assert!(!super::win::is_close(WM_SYSCOMMAND));
        assert!(!super::win::is_close(WM_NULL));
    }

    /// Both flavours of move invalidate; a resize still reaches Win32's own redraw, and an
    /// unrelated message must not cost an extra frame. The real drag needs the user and a mouse.
    #[cfg(windows)]
    #[test]
    fn a_move_needs_a_repaint_but_other_messages_do_not() {
        use windows::Win32::UI::WindowsAndMessaging::{WM_CLOSE, WM_MOVE, WM_PAINT, WM_SIZE, WM_WINDOWPOSCHANGED};
        assert!(super::win::needs_move_repaint(WM_MOVE));
        assert!(super::win::needs_move_repaint(WM_WINDOWPOSCHANGED));
        assert!(!super::win::needs_move_repaint(WM_PAINT));
        assert!(!super::win::needs_move_repaint(WM_SIZE));
        assert!(!super::win::needs_move_repaint(WM_CLOSE));
    }

    /// Perf 317b, decision only (the real drag needs a window, a mouse and eyes): a first move
    /// always paints — initial placement included — and a repeated position never does, whatever
    /// the clock says, because that repeat is the second half of one step's message pair.
    #[cfg(windows)]
    #[test]
    fn a_first_move_paints_and_a_repeated_position_does_not() {
        use super::win::should_invalidate_move;
        assert!(should_invalidate_move(None, (10, 20), None, 0, false, false));
        assert!(should_invalidate_move(None, (10, 20), None, 0, true, false));
        assert!(!should_invalidate_move(Some((10, 20)), (10, 20), Some(0), 1_000, false, false));
        assert!(!should_invalidate_move(Some((10, 20)), (10, 20), Some(0), 1_000, true, false));
        assert_eq!(super::win::unpack_pos(super::win::pack_pos((-3, 42))), (-3, 42));
    }

    /// Mid-drag, distinct positions are throttled to one painted frame per interval (16 ms here,
    /// pinned on purpose: retuning the constant must retune this test), boundary included.
    #[cfg(windows)]
    #[test]
    fn a_drag_throttles_distinct_positions_to_the_interval() {
        use super::win::should_invalidate_move;
        assert!(!should_invalidate_move(Some((0, 0)), (9, 0), Some(100), 101, true, false));
        assert!(!should_invalidate_move(Some((0, 0)), (9, 0), Some(100), 115, true, false));
        assert!(should_invalidate_move(Some((0, 0)), (9, 0), Some(100), 116, true, false));
    }

    /// Outside a drag there is no exit message to land on, so a distinct position paints at once
    /// even inside the interval. The final paint of a drag overrides every other rule: same
    /// position, inside the interval, still repaints so the window never ends unpainted.
    #[cfg(windows)]
    #[test]
    fn only_a_drag_throttles_and_the_final_paint_always_lands() {
        use super::win::should_invalidate_move;
        assert!(should_invalidate_move(Some((0, 0)), (9, 0), Some(100), 101, false, false));
        assert!(should_invalidate_move(Some((9, 0)), (9, 0), Some(100), 101, true, true));
        assert!(should_invalidate_move(Some((0, 0)), (9, 0), Some(100), 101, true, true));
        assert!(should_invalidate_move(None, (9, 0), None, 101, true, true));
    }

    /// Perf 317b review fix: an exit before any move (enter, then exit, nothing seen in between)
    /// records the window's real current rect for its forced paint — never a fabricated position.
    /// A later move to (0, 0) is therefore not wrongly deduped, stale seen/painted positions are
    /// not fallbacks, and an unreadable rect records nothing at all. A forced exit also paints
    /// with no drag in progress (exit without enter), exactly as a drag exit does.
    #[cfg(windows)]
    #[test]
    fn an_exit_before_any_move_records_the_real_rect_not_zero_zero() {
        use super::win::{exit_paint_position, should_invalidate_move};
        let recorded = exit_paint_position(None, None, Some((120, 80)));
        assert_eq!(recorded, Some((120, 80)));
        assert!(should_invalidate_move(recorded, (0, 0), Some(100), 200, false, false));
        assert_eq!(exit_paint_position(Some((5, 5)), Some((7, 7)), Some((120, 80))), Some((120, 80)));
        assert_eq!(exit_paint_position(Some((5, 5)), Some((7, 7)), None), None);
        assert!(should_invalidate_move(None, (0, 0), None, 200, false, false));
        assert!(should_invalidate_move(recorded, recorded.unwrap(), Some(100), 101, false, true));
    }

    /// The mirror case: when the window really is at (0, 0), the forced exit paint does record
    /// (0, 0), and a later move to that same spot is correctly deduped — it genuinely was just
    /// painted there. Only a made-up position poisoned the state before.
    #[cfg(windows)]
    #[test]
    fn a_move_to_zero_zero_after_exit_is_skipped_only_when_the_window_really_was_there() {
        use super::win::{exit_paint_position, should_invalidate_move};
        let recorded = exit_paint_position(None, None, Some((0, 0)));
        assert_eq!(recorded, Some((0, 0)));
        assert!(!should_invalidate_move(recorded, (0, 0), Some(100), 200, false, false));
    }

    /// Perf 317c: the drag state the cheap-move decisions read. Entering a size-move starts the
    /// drag, leaving one ends it, and messages in between (moves included) keep whatever state
    /// they found — so a repeated enter or a stray exit cannot flip it the wrong way.
    #[cfg(windows)]
    #[test]
    fn entering_a_size_move_starts_a_drag_and_leaving_it_ends_one() {
        use windows::Win32::UI::WindowsAndMessaging::{WM_CLOSE, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_MOVE};
        let started = super::win::drag_after(WM_ENTERSIZEMOVE, false);
        assert!(started);
        assert!(super::win::drag_after(WM_ENTERSIZEMOVE, true));
        assert!(super::win::drag_after(WM_MOVE, started));
        assert!(super::win::drag_after(WM_CLOSE, started));
        let ended = super::win::drag_after(WM_EXITSIZEMOVE, started);
        assert!(!ended);
        assert!(!super::win::drag_after(WM_EXITSIZEMOVE, false));
        assert!(!super::win::drag_after(WM_MOVE, ended));
    }
}
