//! Notification area icon with a context menu. Lives on the overlay thread,
//! whose message pump delivers its window messages.

use crate::i18n::t;
use crate::state::Shared;
use crate::system::wide;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();
static HWND_TRAY: AtomicIsize = AtomicIsize::new(0);
/// A notification asked for before the icon existed, shown once it does. Also guards
/// `HWND_TRAY` being set, so no notification falls between the two.
static PENDING_BALLOON: Mutex<Option<(String, String)>> = Mutex::new(None);
/// Explorer broadcasts this after a restart; the icon must then be added again.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

const WM_TRAY: u32 = WM_APP + 1;
const ID_OPEN: usize = 1;
const ID_TOGGLE: usize = 2;
const ID_QUIT: usize = 3;
const ID_SONAR: usize = 4;
const ID_HIDE_FROM_CAPTURE: usize = 5;
/// Below `ID_PROFILE`, which takes every id from there on.
const ID_MORE_PROFILES: usize = 6;
const ID_PROFILE: usize = 100;
const MAX_MENU_PROFILES: usize = 40;

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid
}

fn add_icon(hwnd: HWND) {
    unsafe {
        let mut nid = icon_data(hwnd);
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        // Resource 1 is the app icon embedded by build.rs. LR_SHARED: Windows owns the
        // handle and hands back the same one, so re-adding after an Explorer restart
        // does not leak an icon each time.
        nid.hIcon = LoadImageW(GetModuleHandleW(null()), 1 as _, IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_SHARED) as HICON;
        write_tip(&mut nid, "OpenCrosshair");
        Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn write_tip(nid: &mut NOTIFYICONDATAW, text: &str) {
    write_wide(&mut nid.szTip, text);
}

/// Null-terminated UTF-16 into a fixed buffer, cut to fit.
fn write_wide(buf: &mut [u16], text: &str) {
    let w: Vec<u16> = text.encode_utf16().take(buf.len() - 1).collect();
    buf[..w.len()].copy_from_slice(&w);
    buf[w.len()] = 0;
}

/// A warning notification from the tray icon; a click on it opens the settings window.
/// Asked for before the icon exists, it shows once the icon is added.
pub fn balloon(title: &str, text: &str) {
    let mut pending = PENDING_BALLOON.lock().unwrap_or_else(|e| e.into_inner());
    let hwnd = HWND_TRAY.load(Ordering::Relaxed) as HWND;
    if hwnd.is_null() {
        *pending = Some((title.into(), text.into()));
    } else {
        show_balloon(hwnd, title, text);
    }
}

fn show_balloon(hwnd: HWND, title: &str, text: &str) {
    let mut nid = icon_data(hwnd);
    nid.uFlags = NIF_INFO;
    nid.dwInfoFlags = NIIF_WARNING;
    write_wide(&mut nid.szInfoTitle, title);
    write_wide(&mut nid.szInfo, text);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
}

pub fn create(shared: Arc<Shared>) {
    let _ = SHARED.set(shared);
    unsafe {
        TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
        let class = wide("OpenCrosshairTray");
        let hinst = GetModuleHandleW(null());
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        // A real (never shown) window: menus need a window that can take the foreground.
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), hinst, null());
        let mut pending = PENDING_BALLOON.lock().unwrap_or_else(|e| e.into_inner());
        HWND_TRAY.store(hwnd as isize, Ordering::Relaxed);
        add_icon(hwnd);
        if let Some((title, text)) = pending.take() {
            show_balloon(hwnd, &title, &text);
        }
    }
}

pub fn set_tooltip(text: &str) {
    let hwnd = HWND_TRAY.load(Ordering::Relaxed) as HWND;
    if hwnd.is_null() {
        return;
    }
    let mut nid = icon_data(hwnd);
    nid.uFlags = NIF_TIP;
    write_tip(&mut nid, text);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
}

/// Saves, removes the tray icon (or it lingers until hovered) and ends the process.
pub fn quit(shared: &Shared) -> ! {
    shared.save_pending(std::time::Duration::ZERO);
    let hwnd = HWND_TRAY.load(Ordering::Relaxed) as HWND;
    if !hwnd.is_null() {
        unsafe { Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd)) };
    }
    std::process::exit(0)
}

fn show_menu(hwnd: HWND, shared: &Shared) {
    let (visible, names, more, active, sonar, hidden_from_capture) = {
        let st = shared.lock();
        let names: Vec<String> = st.cfg.profiles.iter().take(MAX_MENU_PROFILES).map(|p| p.name.clone()).collect();
        let more = st.cfg.profiles.len() > MAX_MENU_PROFILES;
        (st.visible, names, more, st.cfg.active, st.cfg.sonar.enabled, st.cfg.hide_from_capture)
    };
    let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, ID_OPEN, wide(t("Open settings", "Einstellungen öffnen")).as_ptr());
        SetMenuDefaultItem(menu, ID_OPEN as u32, 0);
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING | check(visible), ID_TOGGLE, wide(t("Show crosshair", "Crosshair anzeigen")).as_ptr());
        AppendMenuW(menu, MF_STRING | check(sonar), ID_SONAR, wide(t("Sonar", "Sonar")).as_ptr());
        // The setting, not whether the crosshair is hidden now: lenses and adaptive colors hide it anyway.
        AppendMenuW(menu, MF_STRING | check(hidden_from_capture), ID_HIDE_FROM_CAPTURE, wide(t("Hide from recordings", "In Aufnahmen ausblenden")).as_ptr());
        let profiles = CreatePopupMenu();
        for (i, name) in names.iter().enumerate() {
            // A single & would underline the next letter.
            AppendMenuW(profiles, MF_STRING | check(i == active), ID_PROFILE + i, wide(&name.replace('&', "&&")).as_ptr());
        }
        if more {
            AppendMenuW(profiles, MF_SEPARATOR, 0, null());
            AppendMenuW(profiles, MF_STRING, ID_MORE_PROFILES, wide(t("More...", "Weitere...")).as_ptr());
        }
        AppendMenuW(menu, MF_POPUP, profiles as usize, wide(t("Profile", "Profil")).as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, ID_QUIT, wide(t("Quit", "Beenden")).as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        // Without this the menu does not close when clicking elsewhere.
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, null()) as usize;
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);

        match cmd {
            ID_OPEN | ID_MORE_PROFILES => shared.show_settings(),
            ID_TOGGLE => shared.lock().visible = !visible,
            ID_QUIT => quit(shared),
            // Flipped live, not from the menu's snapshot: a hotkey may have changed it meanwhile.
            ID_SONAR => shared.lock().flip_sonar(),
            ID_HIDE_FROM_CAPTURE => shared.lock().flip_hide_from_capture(),
            c if c >= ID_PROFILE => {
                // Checked against the live list: the menu's snapshot may be stale.
                let mut st = shared.lock();
                if c - ID_PROFILE < st.cfg.profiles.len() {
                    st.switch_profile(c - ID_PROFILE);
                }
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(shared) = SHARED.get() {
        if msg == WM_TRAY {
            match lp as u32 & 0xFFFF {
                WM_LBUTTONUP | NIN_BALLOONUSERCLICK => shared.show_settings(),
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd, shared),
                _ => {}
            }
            return 0;
        }
        if msg == TASKBAR_CREATED.load(Ordering::Relaxed) {
            add_icon(hwnd);
            return 0;
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
