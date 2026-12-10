//! Small Windows queries: monitors, the foreground program, autostart.

use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Null-terminated UTF-16 for Win32 `W` functions.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

pub struct Monitor {
    /// Device name like `\\.\DISPLAY1`, stable across restarts.
    pub name: String,
    rect: RECT,
    pub primary: bool,
}

impl Monitor {
    fn center(&self) -> (i32, i32) {
        ((self.rect.left + self.rect.right) / 2, (self.rect.top + self.rect.bottom) / 2)
    }

    /// Top-left corner on the virtual desktop.
    pub fn position(&self) -> (i32, i32) {
        (self.rect.left, self.rect.top)
    }

    pub fn size(&self) -> (i32, i32) {
        (self.rect.right - self.rect.left, self.rect.bottom - self.rect.top)
    }
}

unsafe extern "system" fn collect(hmon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows_sys::core::BOOL {
    unsafe {
        let list = &mut *(data as *mut Vec<Monitor>);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info as *mut _ as *mut MONITORINFO) != 0 {
            list.push(Monitor {
                name: from_wide(&info.szDevice),
                rect: info.monitorInfo.rcMonitor,
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        1
    }
}

/// All monitors, primary first.
pub fn monitors() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(collect), &mut list as *mut _ as LPARAM) };
    list.sort_by_key(|m| (!m.primary, m.name.clone()));
    list
}

/// The monitor the overlay uses for a saved name: that one if it is plugged in,
/// otherwise the primary. The settings list marks the same one as selected.
pub fn resolve_monitor<'a>(list: &'a [Monitor], name: &str) -> Option<&'a Monitor> {
    list.iter().find(|m| m.name == name).or_else(|| list.iter().find(|m| m.primary))
}

/// Center and size of the named monitor, or of the primary one if it is gone.
pub fn monitor_bounds(name: &str) -> ((i32, i32), (i32, i32)) {
    resolve_monitor(&monitors(), name).map(|m| (m.center(), m.size())).unwrap_or_else(|| unsafe {
        let size = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        ((size.0 / 2, size.1 / 2), size)
    })
}

/// The DPI of the monitor at screen point `at` (or the nearest one); 96 if Windows cannot say.
pub fn dpi_at(at: (i32, i32)) -> u32 {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let (mut x, mut y) = (0, 0);
    let hmon = unsafe { MonitorFromPoint(POINT { x: at.0, y: at.1 }, MONITOR_DEFAULTTONEAREST) };
    if unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut x, &mut y) } < 0 || x == 0 {
        return 96;
    }
    x
}

/// Device name of the monitor that holds most of the foreground window, if any.
pub fn foreground_monitor() -> Option<String> {
    unsafe {
        let hmon = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONULL);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        (!hmon.is_null() && GetMonitorInfoW(hmon, &mut info as *mut _ as *mut MONITORINFO) != 0).then(|| from_wide(&info.szDevice))
    }
}

/// File name of the program owning the foreground window, lowercase (`cs2.exe`).
pub fn foreground_exe() -> Option<String> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    exe_name(pid)
}

/// File names of the other programs with a visible, titled top-level window, lowercase,
/// sorted, each once.
pub fn window_programs() -> Vec<String> {
    unsafe extern "system" fn add(hwnd: HWND, data: LPARAM) -> windows_sys::core::BOOL {
        unsafe {
            if IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 && GetWindow(hwnd, GW_OWNER).is_null() {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                (*(data as *mut Vec<u32>)).push(pid);
            }
            1
        }
    }
    let mut pids: Vec<u32> = Vec::new();
    unsafe { EnumWindows(Some(add), &mut pids as *mut _ as LPARAM) };
    pids.sort_unstable();
    pids.dedup();
    let me = unsafe { GetCurrentProcessId() };
    let mut names: Vec<String> = pids.into_iter().filter(|&p| p != me).filter_map(exe_name).collect();
    names.sort();
    names.dedup();
    names
}

/// Why the overlay may not work over the program in front.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Trouble {
    /// Exclusive Direct3D fullscreen draws over every overlay.
    Fullscreen,
    /// It runs as administrator and this program does not, so the keys do not reach us.
    Elevated,
}

impl Trouble {
    /// The hint shown once for `exe`.
    pub fn advice(self, exe: &str) -> String {
        match self {
            Trouble::Fullscreen => format!("{exe} {}", crate::i18n::t(
                "runs in exclusive fullscreen, which draws over the crosshair. Switch it to borderless (windowed fullscreen) in its video settings.",
                "läuft im exklusiven Vollbild, das über das Crosshair zeichnet. Stelle es in seinen Grafikeinstellungen auf randlos (Vollbild im Fenster).",
            )),
            Trouble::Elevated => format!("{exe} {}", crate::i18n::t(
                "runs as administrator, so the hotkeys do not reach OpenCrosshair while it is in front. Start OpenCrosshair as administrator too (right-click, \"Run as administrator\").",
                "läuft als Administrator, deshalb kommen die Hotkeys nicht bei OpenCrosshair an, solange es im Vordergrund ist. Starte OpenCrosshair ebenfalls als Administrator (Rechtsklick, \"Als Administrator ausführen\").",
            )),
        }
    }
}

/// The program in front, if the overlay likely fails over it (see [`Trouble`]): its exe
/// name, or its window title, lowercase, when Windows refuses to name it (a protected
/// process), and whether it was named. Exclusive fullscreen comes first.
pub fn foreground_trouble() -> Option<(String, Trouble, bool)> {
    use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    let hwnd = unsafe { GetForegroundWindow() };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 || pid == unsafe { GetCurrentProcessId() } {
        return None;
    }
    let mut state = 0;
    let fullscreen = unsafe { SHQueryUserNotificationState(&mut state) } >= 0 && state == QUNS_RUNNING_D3D_FULL_SCREEN;
    let trouble = if fullscreen {
        Trouble::Fullscreen
    } else if unsafe { IsUserAnAdmin() } == 0 && elevated(pid) {
        Trouble::Elevated
    } else {
        return None;
    };
    if let Some(name) = exe_name(pid) {
        return Some((name, trouble, true));
    }
    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    (len > 0).then(|| (from_wide(&buf).to_lowercase(), trouble, false))
}

/// Whether process `pid` runs elevated. One this program may not look into counts too:
/// a medium-integrity process cannot query an elevated one's token.
fn elevated(pid: u32) -> bool {
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return true;
        }
        let mut token = null_mut();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token) != 0;
        CloseHandle(process);
        if !opened {
            return true;
        }
        let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0;
        let ok = GetTokenInformation(token, TokenElevation, &mut e as *mut _ as _, size_of::<TOKEN_ELEVATION>() as u32, &mut len) != 0;
        CloseHandle(token);
        ok && e.TokenIsElevated != 0
    }
}

/// File name of process `pid`'s exe, lowercase.
fn exe_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit(['\\', '/']).next().map(str::to_lowercase)
    }
}

/// Whether the foreground window belongs to this program (settings window, its file
/// dialogs, the tray menu).
pub fn foreground_is_ours() -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid != 0 && pid == unsafe { GetCurrentProcessId() }
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "OpenCrosshair";

fn run_key(access: REG_SAM_FLAGS) -> Option<HKEY> {
    let mut key = null_mut();
    let r = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, access, &mut key) };
    (r == ERROR_SUCCESS).then_some(key)
}

pub fn autostart_enabled() -> bool {
    let Some(key) = run_key(KEY_QUERY_VALUE) else { return false };
    unsafe {
        let found = RegQueryValueExW(key, wide(RUN_VALUE).as_ptr(), null(), null_mut(), null_mut(), null_mut()) == ERROR_SUCCESS;
        RegCloseKey(key);
        found
    }
}

/// Points the autostart entry at the current exe, or removes it.
pub fn set_autostart(on: bool) -> Result<(), String> {
    // Everything that can fail with `?` runs before the key is open, so it is always closed.
    let cmd = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Some(wide(&format!("\"{}\" --minimized", exe.display())))
    } else {
        None
    };
    let key = run_key(KEY_SET_VALUE).ok_or("Cannot open the autostart registry key.")?;
    let r = unsafe {
        if let Some(cmd) = cmd {
            RegSetValueExW(key, wide(RUN_VALUE).as_ptr(), 0, REG_SZ, cmd.as_ptr() as *const u8, (cmd.len() * 2) as u32)
        } else {
            let r = RegDeleteValueW(key, wide(RUN_VALUE).as_ptr());
            if r == ERROR_FILE_NOT_FOUND { ERROR_SUCCESS } else { r }
        }
    };
    unsafe { RegCloseKey(key) };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(format!("Registry error {r}")) }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(name: &str, primary: bool) -> Monitor {
        Monitor { name: name.into(), rect: RECT { left: 0, top: 0, right: 100, bottom: 100 }, primary }
    }

    #[test]
    fn a_missing_monitor_falls_back_to_the_primary() {
        let list = [monitor("\\\\.\\DISPLAY1", true), monitor("\\\\.\\DISPLAY2", false)];
        assert_eq!(resolve_monitor(&list, "\\\\.\\DISPLAY2").unwrap().name, list[1].name);
        assert!(resolve_monitor(&list, "\\\\.\\DISPLAY9").unwrap().primary, "unplugged");
        assert!(resolve_monitor(&list, "").unwrap().primary, "not chosen");
        assert!(resolve_monitor(&[], "").is_none());
    }

    /// Touches the real autostart entry, so it only runs on request:
    /// `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn autostart_roundtrip() {
        if super::autostart_enabled() {
            return; // leave a real user setting alone
        }
        super::set_autostart(true).unwrap();
        assert!(super::autostart_enabled());
        super::set_autostart(false).unwrap();
        assert!(!super::autostart_enabled());
        super::set_autostart(false).unwrap(); // removing twice is fine
    }
}
