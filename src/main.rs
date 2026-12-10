#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod cs_code;
mod gui;
mod i18n;
mod icon;
mod input;
mod overlay;
mod render;
mod sonar;
mod state;
mod system;
mod theme;
mod tray;
mod update;

use std::sync::Arc;
use system::wide;
use std::sync::atomic::Ordering;
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;

/// Also the lookup key for the second-instance handoff, so keep it distinct
/// from a likely Explorer folder title.
const TITLE: &str = "OpenCrosshair Settings";

fn main() -> eframe::Result {
    unsafe {
        // Physical pixels everywhere, before any window exists, so the screen center is exact.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // One instance only: a second launch brings the hidden settings window back.
        CreateMutexW(std::ptr::null(), 0, wide("OpenCrosshair.SingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let hwnd = FindWindowW(std::ptr::null(), wide(TITLE).as_ptr());
            if !hwnd.is_null() {
                system::bring_to_front(hwnd);
            }
            return Ok(());
        }
    }

    let (cfg, existed, broken) = config::Config::load();
    i18n::set(cfg.language);
    // Keeps the autostart entry valid after the exe was moved.
    // Debug builds leave it alone, or a test run would repoint it at target\debug.
    if !cfg!(debug_assertions) && system::autostart_enabled() {
        let _ = system::set_autostart(true);
    }
    // Autostart passes --minimized; the very first start always shows the window.
    let minimized = existed && std::env::args().any(|a| a == "--minimized");
    // The settings window says so when it opens; started in the tray, the tray says so first.
    if minimized && let Some(copy) = &broken {
        let name = copy.file_name().unwrap_or_default().to_string_lossy();
        let text = format!("{} {name}. {}", i18n::t("The settings could not be read and start from the defaults. A copy is kept as", "Die Einstellungen ließen sich nicht lesen und beginnen beim Standard. Eine Kopie ist gespeichert als"), i18n::t("Click to restore it.", "Klicken zum Wiederherstellen."));
        tray::balloon("OpenCrosshair", &text);
    }

    let shared = Arc::new(state::Shared::new(cfg));
    let overlay_shared = shared.clone();
    std::thread::spawn(move || overlay::run(overlay_shared));
    if shared.lock().cfg.check_updates {
        update::check(shared.clone());
    }

    let icon_side = 64;
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size([1200.0, 760.0])
            .with_min_inner_size([860.0, 560.0])
            // Own title bar in gui/chrome.rs; DWM still rounds the corners below.
            .with_decorations(false)
            .with_icon(eframe::egui::IconData { rgba: icon::rgba(icon_side), width: icon_side, height: icon_side }),
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = cc.window_handle()
                && let RawWindowHandle::Win32(w) = h.as_raw()
            {
                shared.settings_hwnd.store(w.hwnd.get(), Ordering::Relaxed);
                round_corners(w.hwnd.get());
            }
            theme::install_fonts(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx);
            let _ = shared.egui.set(cc.egui_ctx.clone());
            Ok(Box::new(gui::App::new(shared, minimized, broken)))
        }),
    )
}

/// Windows 11 rounds and outlines undecorated windows only on request.
/// Older Windows ignores the attribute and keeps square corners.
fn round_corners(hwnd: isize) {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
    let pref = DWMWCP_ROUND;
    unsafe { DwmSetWindowAttribute(hwnd as _, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &pref as *const _ as _, size_of_val(&pref) as u32) };
}
