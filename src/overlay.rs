//! The overlay thread: two click-through layered windows (crosshair and lens),
//! hotkey polling, screen capture for the lenses, and config autosave.
//!
//! The lens window is excluded from screen capture, otherwise the lens would
//! capture itself. The crosshair window stays capturable (OBS sees it) unless
//! the user turns on `hide_from_capture`.

use crate::config::{Config, Hotkey, KeyMode, Lens};
use crate::input::{self, Keys};
use crate::system::wide;
use crate::{i18n, render, system, tray};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct State {
    pub cfg: Config,
    /// Bumped on every config change so readers can skip unchanged frames.
    pub revision: u64,
    pub changed_at: Option<Instant>,
    pub visible: bool,
    pub zoom_on: bool,
    pub invert_on: bool,
    /// The settings window is waiting for a key to bind.
    pub binding: bool,
    /// A text field in the settings window has keyboard focus.
    pub typing: bool,
    /// The settings window shows the lens tab: outline both lens radii on screen.
    pub lens_preview: bool,
}

impl State {
    pub fn mark_changed(&mut self) {
        self.revision += 1;
        self.changed_at = Some(Instant::now());
    }

    /// Applies what the settings window changed during one frame. The window edits a
    /// copy taken at the frame's start; a profile switch the overlay made meanwhile
    /// (hotkey, tray, game focus) survives unless the window switched profiles itself.
    pub fn apply_gui_edit(&mut self, before: &Config, mut edited: Config) {
        if edited == *before {
            return;
        }
        if edited.active == before.active {
            edited.active = self.cfg.active;
        }
        edited.sanitize();
        self.cfg = edited;
        self.mark_changed();
    }

    /// Saves now if anything changed since the last save.
    pub fn save_if_changed(&mut self) {
        if self.changed_at.take().is_some()
            && let Err(e) = self.cfg.save()
        {
            eprintln!("saving config failed: {e}");
        }
    }
}

pub struct Shared {
    pub state: Mutex<State>,
    pub settings_hwnd: AtomicIsize,
    pub egui: OnceLock<eframe::egui::Context>,
}

impl Shared {
    pub fn new(cfg: Config) -> Self {
        let state = State { cfg, revision: 0, changed_at: None, visible: true, zoom_on: false, invert_on: false, binding: false, typing: false, lens_preview: false };
        Self { state: Mutex::new(state), settings_hwnd: AtomicIsize::new(0), egui: OnceLock::new() }
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        // A panic elsewhere must not take the overlay down with it.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn show_settings(&self) {
        let hwnd = self.settings_hwnd.load(Ordering::Relaxed);
        if hwnd != 0 {
            bring_to_front(hwnd as HWND);
        }
        if let Some(ctx) = self.egui.get() {
            ctx.request_repaint();
        }
    }
}

/// SetForegroundWindow is refused for background processes unless we
/// share input state with the current foreground thread for a moment.
pub fn bring_to_front(hwnd: HWND) {
    unsafe {
        let fg = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        let me = GetCurrentThreadId();
        AttachThreadInput(me, fg, 1);
        ShowWindow(hwnd, SW_SHOW);
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
        BringWindowToTop(hwnd);
        AttachThreadInput(me, fg, 0);
    }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, wp, lp) }
}

/// A top-down 32-bit bitmap selected into its own memory DC, resized on demand.
struct Dib {
    screen: HDC,
    mem: HDC,
    bits: *mut u8,
    side: i32,
}

impl Dib {
    fn new() -> Self {
        unsafe {
            let screen = GetDC(null_mut());
            Self { screen, mem: CreateCompatibleDC(screen), bits: null_mut(), side: 0 }
        }
    }

    /// Makes the bitmap `side` x `side`. False when GDI is out of memory; the old
    /// bitmap then stays, so callers skip a frame instead of touching a null buffer.
    fn ensure(&mut self, side: i32) -> bool {
        if side == self.side {
            return true;
        }
        unsafe {
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = side;
            bi.bmiHeader.biHeight = -side; // top-down
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            let mut bits = null_mut();
            let dib = CreateDIBSection(self.screen, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if dib.is_null() {
                return false;
            }
            // Select the new bitmap first: GDI must not delete one still selected.
            // The first swap hands back the DC's stock bitmap, which is not ours to delete.
            let old = SelectObject(self.mem, dib);
            if self.side != 0 {
                DeleteObject(old);
            }
            self.bits = bits as *mut u8;
            self.side = side;
        }
        true
    }

    /// BGRA pixels, `side * side * 4` bytes.
    fn pixels(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.side * self.side * 4) as usize) }
    }
}

/// Click-through, always-on-top window showing a premultiplied pixmap.
struct LayeredWindow {
    hwnd: HWND,
    dib: Dib,
    shown: bool,
}

impl LayeredWindow {
    fn new(title: &str) -> Self {
        unsafe {
            let class = wide("OpenCrosshairOverlay");
            let hinst = GetModuleHandleW(null_mut());
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
            RegisterClassW(&wc); // fails harmlessly on the second window
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                wide(title).as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            );
            Self { hwnd, dib: Dib::new(), shown: false }
        }
    }

    fn exclude_from_capture(&self, on: bool) {
        unsafe { SetWindowDisplayAffinity(self.hwnd, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
    }

    /// Shows `pm` (square) with its top-left corner at screen (`x`, `y`).
    fn present(&mut self, pm: &Pixmap, x: i32, y: i32) {
        let side = pm.width() as i32;
        if !self.dib.ensure(side) {
            return;
        }
        for (d, s) in self.dib.pixels().chunks_exact_mut(4).zip(pm.data().chunks_exact(4)) {
            d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
        }
        unsafe {
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let size = SIZE { cx: side, cy: side };
            UpdateLayeredWindow(self.hwnd, self.dib.screen, &POINT { x, y }, &size, self.dib.mem, &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA);
            if !self.shown {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.shown = true;
            }
        }
    }

    fn hide(&mut self) {
        if self.shown {
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.shown = false;
        }
    }

    fn raise(&self) {
        unsafe { SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

/// GDI screen grab of a square around a point.
// ponytail: BitBlt waits for the next DWM frame (about one refresh), which also paces the lens loop.
// Switch to DXGI Desktop Duplication if lens latency ever matters more than code size.
struct Capture {
    dib: Dib,
}

impl Capture {
    fn new() -> Self {
        Self { dib: Dib::new() }
    }

    /// BGRA pixels of the `side` x `side` square centered on (`cx`, `cy`),
    /// or `None` when GDI cannot allocate the buffer.
    fn grab(&mut self, cx: i32, cy: i32, side: i32) -> Option<&[u8]> {
        if !self.dib.ensure(side) {
            return None;
        }
        unsafe { BitBlt(self.dib.mem, 0, 0, side, side, self.dib.screen, cx - side / 2, cy - side / 2, SRCCOPY) };
        Some(self.dib.pixels())
    }
}

fn pump_messages() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn lens_key(keys: &Keys, lens: &Lens, all: &[Hotkey], m: input::Mods, on: &mut bool, act: bool) {
    if lens.key.key == 0 {
        // Unbinding a toggled-on lens must not leave it stuck on.
        *on = false;
        return;
    }
    let meant = input::matches(&lens.key, all, m);
    match lens.mode {
        KeyMode::Hold => *on = act && meant && keys.is_down(lens.key.key),
        KeyMode::Toggle if act && meant && keys.went_down(lens.key.key) => *on = !*on,
        KeyMode::Toggle => {}
    }
}

/// Applies hotkeys to the state. Returns true if the settings window should open.
fn hotkeys(st: &mut State, keys: &mut Keys, settings_focused: bool) -> bool {
    let h = st.cfg.hotkeys;
    let (zoom, invert) = (st.cfg.zoom, st.cfg.invert);
    let all = st.cfg.hotkeys();
    // Sample even while suppressed so edges stay correct afterwards.
    keys.sample(&all);
    // Hotkeys also work in the settings window, except while typing there.
    let act = !st.binding && !(settings_focused && st.typing);
    let m = input::Mods::now();
    let fired = |k: &Hotkey| act && keys.went_down(k.key) && input::matches(k, &all, m);
    if fired(&h.toggle_crosshair) {
        st.visible = !st.visible;
    }
    let n = st.cfg.profiles.len();
    if fired(&h.next_profile) {
        st.cfg.active = (st.cfg.active + 1) % n;
        st.mark_changed();
    }
    if fired(&h.prev_profile) {
        st.cfg.active = (st.cfg.active + n - 1) % n;
        st.mark_changed();
    }
    lens_key(keys, &zoom, &all, m, &mut st.zoom_on, act);
    lens_key(keys, &invert, &all, m, &mut st.invert_on, act);
    fired(&h.open_settings)
}

/// Switches to the profile bound to a game when that game comes to the front.
/// Returns whether the foreground program is any bound game.
fn follow_game(st: &mut State, exe: Option<&str>, changed: bool) -> bool {
    let Some(exe) = exe else { return false };
    let hit = st.cfg.profiles.iter().position(|p| !p.game.is_empty() && p.game.eq_ignore_ascii_case(exe));
    // Only on a focus change, so a manual profile switch in-game sticks.
    if changed && let Some(i) = hit && i != st.cfg.active {
        st.cfg.active = i;
        st.mark_changed();
    }
    hit.is_some()
}

pub fn run(shared: Arc<Shared>) {
    let mut cross_win = LayeredWindow::new("OpenCrosshair crosshair");
    let mut lens_win = LayeredWindow::new("OpenCrosshair lens");
    lens_win.exclude_from_capture(true);
    tray::create(shared.clone());
    let mut capture = Capture::new();
    let mut keys = Keys::new();

    let mut seen_rev = u64::MAX;
    let mut cross = Pixmap::new(1, 1).unwrap();
    let mut cfg = Config::default();
    let mut drawn: Option<(u64, (i32, i32))> = None;
    let mut center = (0, 0);
    let mut cross_excluded = None;
    // None = never ran, so both fire on the first tick. (Subtracting from
    // Instant::now() would panic right after boot.)
    let mut last_housekeeping: Option<Instant> = None;
    let mut last_game_check: Option<Instant> = None;
    let mut fg_exe: Option<String> = None;
    let mut in_game = false;
    let mut preview_drawn: Option<(u64, (i32, i32))> = None;

    loop {
        pump_messages();

        let fg = unsafe { GetForegroundWindow() } as isize;
        let settings_hwnd = shared.settings_hwnd.load(Ordering::Relaxed);
        let settings_focused = fg != 0 && fg == settings_hwnd;
        // The settings window stops updating its state while hidden or minimized, so check here.
        let settings_shown = settings_hwnd != 0 && unsafe { IsWindowVisible(settings_hwnd as HWND) != 0 && IsIconic(settings_hwnd as HWND) == 0 };
        let game_check = last_game_check.is_none_or(|t| t.elapsed() > Duration::from_millis(250));
        let (exe_changed, exe) = if game_check {
            last_game_check = Some(Instant::now());
            let exe = system::foreground_exe();
            (exe != fg_exe, Some(exe))
        } else {
            (false, None)
        };
        if let Some(exe) = exe {
            fg_exe = exe;
        }
        // Only copies happen under the lock; rendering, disk and shell calls come after,
        // so a slow disk or a busy Explorer never stalls the settings window.
        let mut changed = None;
        let mut to_save = None;
        let (visible, zoom_on, invert_on, lens_preview, open_settings) = {
            let mut st = shared.lock();
            let open = hotkeys(&mut st, &mut keys, settings_focused);
            if game_check {
                in_game = follow_game(&mut st, fg_exe.as_deref(), exe_changed);
            }
            if st.revision != seen_rev {
                seen_rev = st.revision;
                changed = Some(st.cfg.clone());
            }
            if st.changed_at.is_some_and(|t| t.elapsed() > Duration::from_millis(500)) {
                st.changed_at = None;
                to_save = Some(st.cfg.clone());
            }
            (st.visible, st.zoom_on, st.invert_on, st.lens_preview && settings_shown, open)
        };
        let mut monitor_moved = false;
        if let Some(new) = changed {
            monitor_moved = new.monitor != cfg.monitor;
            cfg = new;
            cross = render::crosshair(cfg.crosshair());
            i18n::set(cfg.language);
            tray::set_tooltip(&format!("OpenCrosshair: {}", cfg.crosshair().name));
        }
        if let Some(cfg) = to_save
            && let Err(e) = cfg.save()
        {
            eprintln!("saving config failed: {e}");
        }
        if open_settings {
            shared.show_settings();
        }

        if monitor_moved || last_housekeeping.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            last_housekeeping = Some(Instant::now());
            center = system::monitor_center(&cfg.monitor);
            // Games and other overlays fight for the top; the crosshair must win over our lens too.
            lens_win.raise();
            cross_win.raise();
        }

        // "Only in games" still shows the crosshair while it is being edited.
        let allowed = !cfg.only_in_games || in_game || settings_focused;
        let lenses_allowed = !cfg.only_in_games || in_game;
        let zoom = (zoom_on && lenses_allowed).then_some(&cfg.zoom);
        let invert = (invert_on && lenses_allowed).then_some(&cfg.invert);
        // While zooming, the lens draws the crosshair magnified instead of this window.
        let cross_in_lens = visible && allowed && zoom.is_some();
        if !visible || !allowed || cross_in_lens {
            cross_win.hide();
            drawn = None;
        } else if drawn != Some((seen_rev, center)) {
            let half = cross.width() as i32 / 2;
            cross_win.present(&cross, center.0 - half, center.1 - half);
            drawn = Some((seen_rev, center));
        }

        // Screen capture sees layered windows, so the lens would magnify our own crosshair.
        let exclude = cfg.hide_from_capture || zoom.is_some() || invert.is_some();
        if cross_excluded != Some(exclude) {
            cross_win.exclude_from_capture(exclude);
            cross_excluded = Some(exclude);
        }
        if zoom.is_none() && invert.is_none() {
            if lens_preview {
                if preview_drawn != Some((seen_rev, center)) {
                    let outlines = render::lens_outlines(&cfg.zoom, &cfg.invert);
                    let half = outlines.width() as i32 / 2;
                    lens_win.present(&outlines, center.0 - half, center.1 - half);
                    cross_win.raise();
                    preview_drawn = Some((seen_rev, center));
                }
            } else {
                lens_win.hide();
                preview_drawn = None;
            }
            std::thread::sleep(Duration::from_millis(4));
            continue;
        }
        preview_drawn = None;
        let (cap_side, out_side) = render::lens_sizes(zoom, invert);
        let Some(grab) = capture.grab(center.0, center.1, cap_side) else {
            std::thread::sleep(Duration::from_millis(4));
            continue;
        };
        let mut out = Pixmap::new(out_side as u32, out_side as u32).expect("lens radius is clamped");
        render::lenses(&mut out, grab, cap_side, zoom, invert, cross_in_lens.then_some(&cross));
        let was_shown = lens_win.shown;
        lens_win.present(&out, center.0 - out_side / 2, center.1 - out_side / 2);
        if !was_shown {
            cross_win.raise();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Crosshair;

    fn gdi_objects() -> u32 {
        use windows_sys::Win32::System::Threading::{GR_GDIOBJECTS, GetCurrentProcess, GetGuiResources};
        unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) }
    }

    #[test]
    fn resizing_the_window_frees_old_bitmaps() {
        let mut win = LayeredWindow::new("leak test");
        let (small, big) = (Pixmap::new(11, 11).unwrap(), Pixmap::new(21, 21).unwrap());
        win.present(&small, 0, 0);
        let before = gdi_objects();
        for _ in 0..100 {
            win.present(&big, 0, 0);
            win.present(&small, 0, 0);
        }
        assert!(gdi_objects() <= before + 2, "GDI objects grew from {before} to {}", gdi_objects());
        win.hide();
    }

    #[test]
    fn gui_edit_keeps_a_profile_switch_made_meanwhile() {
        let mut cfg = Config::default();
        cfg.profiles.push(Crosshair { name: "B".into(), ..Crosshair::default() });
        let shared = Shared::new(cfg.clone());
        let mut st = shared.lock();
        let before = st.cfg.clone();
        // The settings window edits a slider on profile 0 ...
        let mut edited = before.clone();
        edited.profiles[0].lines.length = 30;
        // ... while a hotkey switches to profile 1 during that frame.
        st.cfg.active = 1;
        st.apply_gui_edit(&before, edited);
        assert_eq!(st.cfg.active, 1, "the switch survives");
        assert_eq!(st.cfg.profiles[0].lines.length, 30, "the edit lands");

        // A switch made in the window itself still wins.
        let before = st.cfg.clone();
        let mut edited = before.clone();
        edited.active = 0;
        st.apply_gui_edit(&before, edited);
        assert_eq!(st.cfg.active, 0);
    }

    #[test]
    fn game_profile_follows_focus_but_manual_switch_sticks() {
        let mut cfg = Config::default();
        cfg.profiles.push(Crosshair { name: "CS".into(), game: "cs2.exe".into(), ..Crosshair::default() });
        let shared = Shared::new(cfg);
        let mut st = shared.lock();
        assert!(follow_game(&mut st, Some("CS2.EXE"), true), "case-insensitive match");
        assert_eq!(st.cfg.active, 1);
        st.cfg.active = 0; // manual switch while the game stays in front
        assert!(follow_game(&mut st, Some("cs2.exe"), false));
        assert_eq!(st.cfg.active, 0, "no focus change, no override");
        assert!(!follow_game(&mut st, Some("explorer.exe"), true));
        assert!(!follow_game(&mut st, None, true));
    }
}
