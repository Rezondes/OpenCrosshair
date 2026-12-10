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
    size: (i32, i32),
}

impl Dib {
    fn new() -> Self {
        unsafe {
            let screen = GetDC(null_mut());
            Self { screen, mem: CreateCompatibleDC(screen), bits: null_mut(), size: (0, 0) }
        }
    }

    /// Makes the bitmap `size` (width, height). False when GDI is out of memory; the old
    /// bitmap then stays, so callers skip a frame instead of touching a null buffer.
    fn ensure(&mut self, size: (i32, i32)) -> bool {
        if size == self.size {
            return true;
        }
        unsafe {
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = size.0;
            bi.bmiHeader.biHeight = -size.1; // top-down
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
            if self.size != (0, 0) {
                DeleteObject(old);
            }
            self.bits = bits as *mut u8;
            self.size = size;
        }
        true
    }

    /// BGRA pixels, `width * height * 4` bytes.
    fn pixels(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.size.0 * self.size.1 * 4) as usize) }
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

    /// Shows `pm` (odd sides) with its middle pixel on screen pixel `center`.
    pub fn present(&mut self, pm: &Pixmap, center: (i32, i32)) {
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let (x, y) = (center.0 - w / 2, center.1 - h / 2);
        if !self.dib.ensure((w, h)) {
            return;
        }
        for (d, s) in self.dib.pixels().chunks_exact_mut(4).zip(pm.data().chunks_exact(4)) {
            d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
        }
        unsafe {
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let size = SIZE { cx: w, cy: h };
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

/// GDI screen grab of a rectangle around a point: the lens fallback when Desktop
/// Duplication is unavailable (Remote Desktop, some multi-GPU laptops).
/// BitBlt waits for the next DWM frame (about one refresh), which also paces the lens loop.
pub struct Capture {
    dib: Dib,
}

impl Capture {
    pub fn new() -> Self {
        Self { dib: Dib::new() }
    }

    /// BGRA pixels of the `size` (width, height) rectangle centered on `center`,
    /// or `None` when GDI cannot allocate the buffer.
    pub fn grab(&mut self, center: (i32, i32), size: (i32, i32)) -> Option<&[u8]> {
        if !self.dib.ensure(size) {
            return None;
        }
        let (w, h) = size;
        unsafe { BitBlt(self.dib.mem, 0, 0, w, h, self.dib.screen, center.0 - w / 2, center.1 - h / 2, SRCCOPY) };
        Some(self.dib.pixels())
    }
}

/// Text for the overlay, drawn with GDI since tiny-skia has none.
pub struct TextPainter {
    dib: Dib,
}

impl TextPainter {
    pub fn new() -> Self {
        Self { dib: Dib::new() }
    }

    /// White `text`, `height` px tall, on a translucent dark plate, as a premultiplied
    /// pixmap with odd sides. `None` when GDI is out of memory.
    pub fn paint(&mut self, text: &str, height: i32) -> Option<Pixmap> {
        let w: Vec<u16> = text.encode_utf16().collect();
        let pad = height / 2;
        let size = unsafe {
            let font = CreateFontW(-height, 0, 0, 0, FW_SEMIBOLD as _, 0, 0, 0, DEFAULT_CHARSET as _, OUT_DEFAULT_PRECIS as _, CLIP_DEFAULT_PRECIS as _, ANTIALIASED_QUALITY as _, DEFAULT_PITCH as _, wide("Segoe UI").as_ptr());
            let old = SelectObject(self.dib.mem, font);
            let mut ext = SIZE { cx: 0, cy: 0 };
            GetTextExtentPoint32W(self.dib.mem, w.as_ptr(), w.len() as i32, &mut ext);
            let size = ((ext.cx + 2 * pad) | 1, (ext.cy + pad) | 1);
            let ok = self.dib.ensure(size);
            if ok {
                self.dib.pixels().fill(0);
                SetTextColor(self.dib.mem, 0x00FF_FFFF);
                SetBkMode(self.dib.mem, TRANSPARENT as _);
                TextOutW(self.dib.mem, pad, pad / 2, w.as_ptr(), w.len() as i32);
                GdiFlush();
            }
            SelectObject(self.dib.mem, old);
            DeleteObject(font);
            ok.then_some(size)?
        };
        // Grayscale antialiasing: any channel is the text's coverage.
        const PLATE: u32 = 150;
        let mut pm = Pixmap::new(size.0 as u32, size.1 as u32)?;
        for (d, s) in pm.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(self.dib.pixels().as_chunks::<4>().0) {
            let cov = s[0].max(s[1]).max(s[2]);
            let a = cov as u32 + PLATE * (255 - cov as u32) / 255;
            *d = [cov, cov, cov, a as u8];
        }
        Some(pm)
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
    fn text_comes_out_white_on_a_translucent_plate() {
        let pm = TextPainter::new().paint("Profile", 20).unwrap();
        assert!(pm.width() % 2 == 1 && pm.height() % 2 == 1, "odd sides");
        let px: Vec<&[u8]> = pm.data().chunks(4).collect();
        assert_eq!(px[0], [0, 0, 0, 150], "corner is the plate");
        assert!(px.iter().any(|p| p[0] == 255 && p[3] == 255), "some text pixel is solid white");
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
