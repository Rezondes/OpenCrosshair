//! Win32 and GDI plumbing for the overlay: layered windows, their bitmaps and
//! the screen capture for the lenses.

use crate::system::wide;
use std::ptr::null_mut;
use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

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
pub struct LayeredWindow {
    hwnd: HWND,
    dib: Dib,
    shown: bool,
}

impl LayeredWindow {
    pub fn new(title: &str) -> Self {
        unsafe {
            let class = wide("OpenCrosshairOverlay");
            let hinst = GetModuleHandleW(null_mut());
            // Click-through windows handle no messages themselves.
            let wc = WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: hinst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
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

    pub fn exclude_from_capture(&self, on: bool) {
        unsafe { SetWindowDisplayAffinity(self.hwnd, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
    }

    /// Shows `pm` (square, odd side) with its middle pixel on screen pixel `center`.
    pub fn present(&mut self, pm: &Pixmap, center: (i32, i32)) {
        let side = pm.width() as i32;
        let (x, y) = (center.0 - side / 2, center.1 - side / 2);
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

    pub fn shown(&self) -> bool {
        self.shown
    }

    pub fn hide(&mut self) {
        if self.shown {
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.shown = false;
        }
    }

    pub fn raise(&self) {
        unsafe { SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

/// GDI screen grab of a square around a point.
// ponytail: BitBlt waits for the next DWM frame (about one refresh), which also paces the lens loop.
// Switch to DXGI Desktop Duplication if lens latency ever matters more than code size.
pub struct Capture {
    dib: Dib,
}

impl Capture {
    pub fn new() -> Self {
        Self { dib: Dib::new() }
    }

    /// BGRA pixels of the `side` x `side` square centered on (`cx`, `cy`),
    /// or `None` when GDI cannot allocate the buffer.
    pub fn grab(&mut self, cx: i32, cy: i32, side: i32) -> Option<&[u8]> {
        if !self.dib.ensure(side) {
            return None;
        }
        unsafe { BitBlt(self.dib.mem, 0, 0, side, side, self.dib.screen, cx - side / 2, cy - side / 2, SRCCOPY) };
        Some(self.dib.pixels())
    }
}

pub fn pump_messages() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gdi_objects() -> u32 {
        use windows_sys::Win32::System::Threading::{GR_GDIOBJECTS, GetCurrentProcess, GetGuiResources};
        unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) }
    }

    #[test]
    fn resizing_the_window_frees_old_bitmaps() {
        let mut win = LayeredWindow::new("leak test");
        let (small, big) = (Pixmap::new(11, 11).unwrap(), Pixmap::new(21, 21).unwrap());
        win.present(&small, (0, 0));
        let before = gdi_objects();
        for _ in 0..100 {
            win.present(&big, (0, 0));
            win.present(&small, (0, 0));
        }
        assert!(gdi_objects() <= before + 2, "GDI objects grew from {before} to {}", gdi_objects());
        win.hide();
    }
}
