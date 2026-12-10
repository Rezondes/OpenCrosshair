//! The GPU lens path: Desktop Duplication hands the monitor over as a Direct3D 11
//! texture, one pixel shader applies filter, inversion, motion marks and zoom (the twin
//! of `render::lenses`, which skips the marks), and DirectComposition shows the result in a click-through
//! window that is excluded from capture, so the lens never captures itself.
//!
//! Anything unusual (Remote Desktop, a rotated monitor, a mode change, the lock
//! screen) surfaces as an error; the overlay then falls back to the CPU path.

mod renderer;

use crate::render::{Pipeline, Sizes};
use crate::system::wide;
use tiny_skia::Pixmap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;
use renderer::*;

/// Windows' default SDR brightness on an HDR desktop (200 nits), in scRGB units of 80 nits.
const DEFAULT_SDR_WHITE: f32 = 2.5;

/// The "SDR content brightness" Windows uses for the monitor named `device`
/// (`\\.\DISPLAY1`), in scRGB units: SDR white is drawn at this value on an HDR desktop.
fn sdr_white(device: &[u16; 32]) -> Option<f32> {
    use windows::Win32::Devices::Display::*;
    unsafe {
        let (mut np, mut nm) = (0, 0);
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).ok().ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None).ok().ok()?;
        for path in &paths[..np as usize] {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            source.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            };
            if DisplayConfigGetDeviceInfo(&mut source.header) != 0 || source.viewGdiDeviceName != *device {
                continue;
            }
            let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
            white.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                size: size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            };
            // 1000 means 80 nits, which is scRGB 1.0.
            return (DisplayConfigGetDeviceInfo(&mut white.header) == 0).then(|| white.SDRWhiteLevel as f32 / 1000.0);
        }
        None
    }
}

/// Longest wait for a screen change per frame: hotkeys are polled between frames.
const WAIT_MS: u32 = 8;

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// The click-through, capture-excluded window the lens shows in.
struct Window {
    hwnd: HWND,
    swap: IDXGISwapChain1,
    target: Option<ID3D11RenderTargetView>,
    size: (u32, u32),
    /// Top-left on screen, to move the window only when it changes.
    pos: Option<(i32, i32)>,
    shown: bool,
    _composition: (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual),
}

impl Window {
    fn new(dev: &ID3D11Device, factory: &IDXGIFactory2) -> Result<Self> {
        unsafe {
            let class = wide("OpenCrosshairGpuLens");
            let hinst = GetModuleHandleW(None)?;
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: PCWSTR(class.as_ptr()), ..Default::default() };
            RegisterClassW(&wc); // fails harmlessly after the first time
            let title = wide("OpenCrosshair lens");
            // No redirection bitmap: DirectComposition supplies every pixel, transparent ones included.
            let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
            let hwnd = CreateWindowExW(ex, PCWSTR(class.as_ptr()), PCWSTR(title.as_ptr()), WS_POPUP, 0, 0, 1, 1, None, None, Some(hinst.into()), None)?;
            let window = Self::compose(dev, factory, hwnd);
            if window.is_err() {
                let _ = DestroyWindow(hwnd);
            }
            window
        }
    }

    fn compose(dev: &ID3D11Device, factory: &IDXGIFactory2, hwnd: HWND) -> Result<Self> {
        unsafe {
            // Layered + transparent makes it click-through; alpha 255 leaves the pixels alone.
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: 1,
                Height: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForComposition(dev, &desc, None)?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dev.cast::<IDXGIDevice>()?)?;
            let target = dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = dcomp.CreateVisual()?;
            visual.SetContent(&swap)?;
            target.SetRoot(&visual)?;
            dcomp.Commit()?;
            Ok(Self { hwnd, swap, target: None, size: (1, 1), pos: None, shown: false, _composition: (dcomp, target, visual) })
        }
    }

    /// Sizes the window to `size` with its middle pixel on `center`; returns the render target.
    fn place(&mut self, dev: &ID3D11Device, center: (i32, i32), size: (u32, u32)) -> Result<ID3D11RenderTargetView> {
        unsafe {
            let resized = size != self.size || self.target.is_none();
            if resized {
                self.target = None; // the buffers cannot resize while a view holds them
                self.swap.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
                self.size = size;
                self.target = Some(target_view(dev, &self.swap.GetBuffer(0)?)?);
            }
            let (w, h) = (size.0 as i32, size.1 as i32);
            let pos = (center.0 - w / 2, center.1 - h / 2);
            if self.pos != Some(pos) || resized {
                SetWindowPos(self.hwnd, None, pos.0, pos.1, w, h, SWP_NOACTIVATE | SWP_NOZORDER)?;
                self.pos = Some(pos);
            }
        }
        Ok(self.target.clone().unwrap())
    }

    fn show(&mut self) -> bool {
        let first = !self.shown;
        if first {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.shown = true;
        }
        first
    }

    fn hide(&mut self) {
        if self.shown {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.shown = false;
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// One monitor captured by Desktop Duplication and drawn through the lens window.
pub struct GpuLens {
    renderer: Renderer,
    dup: IDXGIOutputDuplication,
    /// Last captured desktop image; Desktop Duplication only reports changes.
    desktop: Option<(ID3D11Texture2D, ID3D11ShaderResourceView, (i32, i32))>,
    /// The image captured before `desktop`, kept only while the motion lens is on.
    previous: Option<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
    /// When `desktop` last got a new image; `previous` differs from it while set.
    moved: Option<std::time::Instant>,
    /// Top-left of the monitor on the virtual desktop.
    origin: (i32, i32),
    /// The monitor's device name, to look up its SDR white level.
    device: [u16; 32],
    /// SDR white of an HDR desktop in scRGB units; 0 while the desktop is SDR.
    hdr_white: f32,
    window: Window,
    /// What the window shows now, to skip redrawing an unchanged lens.
    drawn: Option<(Constants, (i32, i32), Sizes, u64)>,
    /// Most of the motion lens changed at once a few frames ago: the view moves.
    moving: bool,
}

impl GpuLens {
    /// Sets up capture of the monitor that holds `center`, on the GPU driving it.
    pub fn new(center: (i32, i32)) -> Result<Self> {
        unsafe {
            let factory: IDXGIFactory2 = CreateDXGIFactory1()?;
            for a in 0.. {
                let Ok(adapter) = factory.EnumAdapters1(a) else { break };
                for o in 0.. {
                    let Ok(output) = adapter.EnumOutputs(o) else { break };
                    let r = output.GetDesc()?.DesktopCoordinates;
                    if !(r.left..r.right).contains(&center.0) || !(r.top..r.bottom).contains(&center.1) {
                        continue;
                    }
                    let renderer = Renderer::new(Some(&adapter))?;
                    // DuplicateOutput fails on an HDR desktop; DuplicateOutput1 hands it over as FP16,
                    // but needs per-monitor DPI awareness and Windows 10 1703.
                    let formats = [DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT];
                    let dup = match output.cast::<IDXGIOutput5>().and_then(|o5| o5.DuplicateOutput1(&renderer.dev, 0, &formats)) {
                        Ok(d) => d,
                        Err(_) => output.cast::<IDXGIOutput1>()?.DuplicateOutput(&renderer.dev)?,
                    };
                    let device = output.GetDesc()?.DeviceName;
                    // ponytail: rotated monitors take the CPU path; map the texture per rotation if anyone needs it.
                    if dup.GetDesc().Rotation != DXGI_MODE_ROTATION_IDENTITY {
                        return Err(Error::new(E_NOTIMPL, "rotated monitor"));
                    }
                    let window = Window::new(&renderer.dev, &factory)?;
                    return Ok(Self { renderer, dup, desktop: None, previous: None, moved: None, origin: (r.left, r.top), device, hdr_white: 0.0, window, drawn: None, moving: false });
                }
            }
            Err(Error::new(E_FAIL, "no output holds the screen center"))
        }
    }

    pub fn set_crosshair(&mut self, pm: &Pixmap) -> Result<()> {
        self.renderer.set_crosshair(pm)
    }

    /// Waits up to `timeout_ms` for the screen to change and copies the new image.
    /// Returns whether anything inside `region` (texture coordinates) changed.
    fn update_desktop(&mut self, timeout_ms: u32, region: RECT) -> Result<bool> {
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res = None;
            match self.dup.AcquireNextFrame(timeout_ms, &mut info, &mut res) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(self.settle_motion()),
                Err(e) => return Err(e),
            }
            // A frame without a present only moved the mouse pointer.
            let image = info.LastPresentTime != 0 || self.desktop.is_none();
            let frame: Result<ID3D11Texture2D> = res.unwrap().cast();
            let copied = frame.and_then(|frame| {
                if !image {
                    return Ok(false);
                }
                let first = self.desktop.is_none();
                if first {
                    let mut d = D3D11_TEXTURE2D_DESC::default();
                    frame.GetDesc(&mut d);
                    let desc = desc_2d((d.Width, d.Height), d.Format, D3D11_BIND_SHADER_RESOURCE);
                    let t = texture(&self.renderer.dev, &desc, None)?;
                    let v = shader_view(&self.renderer.dev, &t)?;
                    self.desktop = Some((t, v, (d.Width as i32, d.Height as i32)));
                    self.hdr_white = if d.Format == DXGI_FORMAT_R16G16B16A16_FLOAT { sdr_white(&self.device).unwrap_or(DEFAULT_SDR_WHITE) } else { 0.0 };
                }
                if let Some((prev, _)) = &self.previous {
                    self.renderer.ctx.CopyResource(prev, &self.desktop.as_ref().unwrap().0);
                    self.moved = Some(std::time::Instant::now());
                }
                // Always copied (cheap, on the GPU), so a lens that grows never shows stale pixels.
                self.renderer.ctx.CopyResource(&self.desktop.as_ref().unwrap().0, &frame);
                // With the motion lens a change anywhere can clear the old marks in it.
                Ok(first || self.previous.is_some() || self.changed_inside(&info, region))
            });
            self.dup.ReleaseFrame()?;
            if !image && copied.is_ok() {
                return Ok(self.settle_motion());
            }
            copied
        }
    }

    /// Keeps the previous image while the motion lens is on, else frees it. A new
    /// one starts as a copy of the current image, so nothing flashes up.
    fn track_motion(&mut self, on: bool) -> Result<()> {
        if !on {
            (self.previous, self.moved) = (None, None);
        } else if let (None, Some((cur, _, _))) = (&self.previous, &self.desktop) {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            unsafe { cur.GetDesc(&mut d) };
            let t = texture(&self.renderer.dev, &d, None)?;
            unsafe { self.renderer.ctx.CopyResource(&t, cur) };
            self.previous = Some((t.clone(), shader_view(&self.renderer.dev, &t)?));
        }
        Ok(())
    }

    /// On a screen that stood still for a moment the previous image catches up with the
    /// current one, so the marks go away; true when that needs a redraw.
    fn settle_motion(&mut self) -> bool {
        let (Some((prev, _)), Some((cur, _, _)), Some(at)) = (&self.previous, &self.desktop, self.moved) else { return false };
        if at.elapsed() < std::time::Duration::from_millis(100) {
            return false;
        }
        unsafe { self.renderer.ctx.CopyResource(prev, cur) };
        self.moved = None;
        true
    }

    /// Whether the frame's dirty or moved rectangles touch `region`; true when unknown.
    fn changed_inside(&self, info: &DXGI_OUTDUPL_FRAME_INFO, region: RECT) -> bool {
        let size = info.TotalMetadataBufferSize;
        if size == 0 {
            return true;
        }
        let touches = |r: &RECT| r.left < region.right && region.left < r.right && r.top < region.bottom && region.top < r.bottom;
        unsafe {
            let mut need = 0;
            let mut moves = vec![DXGI_OUTDUPL_MOVE_RECT::default(); size as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>() + 1];
            let bytes = (moves.len() * size_of::<DXGI_OUTDUPL_MOVE_RECT>()) as u32;
            if self.dup.GetFrameMoveRects(bytes, moves.as_mut_ptr(), &mut need).is_err() {
                return true;
            }
            if moves[..need as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>()].iter().any(|m| touches(&m.DestinationRect)) {
                return true;
            }
            let mut dirty = vec![RECT::default(); size as usize / size_of::<RECT>() + 1];
            let bytes = (dirty.len() * size_of::<RECT>()) as u32;
            if self.dup.GetFrameDirtyRects(bytes, dirty.as_mut_ptr(), &mut need).is_err() {
                return true;
            }
            dirty[..need as usize / size_of::<RECT>()].iter().any(touches)
        }
    }

    /// Draws one frame of the screen around `center`. Waits for the screen to
    /// change first (at most `WAIT_MS`), which paces the overlay loop to the refresh
    /// rate without spinning; with nothing new under the lens and nothing changed in
    /// the lenses it draws nothing. `auto_pause`: the motion lens shows no marks while more
    /// than this share of it changed at once. Returns the auto-levels samples the GPU has
    /// ready, if any.
    pub fn frame(&mut self, center: (i32, i32), p: &Pipeline, sizes: Sizes, with_cross: bool, auto_pause: Option<f32>) -> Result<Option<Vec<u8>>> {
        let src_center = (center.0 - self.origin.0, center.1 - self.origin.1);
        // What the shader reads: the capture area plus the sharpening reach.
        let (hw, hh) = (sizes.cap.0 / 2 + 3, sizes.cap.1 / 2 + 3);
        let region = RECT { left: src_center.0 - hw, top: src_center.1 - hh, right: src_center.0 + hw + 1, bottom: src_center.1 + hh + 1 };
        let fresh = self.update_desktop(WAIT_MS, region)?;
        // After the update, so a new previous image starts from the current one.
        self.track_motion(p.motion.is_some())?;
        let Some((_, screen, src_size)) = self.desktop.clone() else { return Ok(None) };
        let size = (sizes.out.0 as u32, sizes.out.1 as u32);
        let mut c = self.renderer.constants(p, sizes, src_center, src_size, with_cross);
        c.hdr_white = self.hdr_white;
        let previous = self.previous.as_ref().map(|p| p.1.clone());
        match &previous {
            None => c.tint = [0.0; 4], // nothing to compare with yet
            Some(_) => c.motion[1] = auto_pause.unwrap_or(1.0),
        }
        // Sampled even when nothing is drawn, so auto contrast settles on a still screen too.
        let samples = if p.filter.is_some() && p.grade.auto_levels { self.renderer.luma_samples(&c, &screen) } else { None };
        let same = self.drawn == Some((c, center, sizes, self.renderer.cross_rev));
        if !fresh && same && self.window.shown {
            self.moving = false; // nothing changed, so nothing moves
            return Ok(samples);
        }
        self.moving = match (&previous, auto_pause) {
            (Some(prev), Some(limit)) => self.renderer.changed_share(&c, &screen, prev).is_some_and(|share| share > limit),
            _ => false,
        };
        let target = self.window.place(&self.renderer.dev, sizes.middle(center), size)?;
        self.renderer.draw(&c, &screen, previous.as_ref(), &target, size);
        unsafe { self.window.swap.Present(0, DXGI_PRESENT(0)).ok()? };
        self.drawn = Some((c, center, sizes, self.renderer.cross_rev));
        Ok(samples)
    }

    /// Most of the motion lens changed at once a few frames ago: the view moves (see `frame`).
    pub fn moving(&self) -> bool {
        self.moving
    }

    /// Shows the window; true the first time, so the caller can put the crosshair back on top.
    pub fn show(&mut self) -> bool {
        self.window.show()
    }

    pub fn hide(&mut self) {
        self.window.hide();
        // The capture pauses while hidden; an old previous image would mark every change meanwhile.
        (self.previous, self.moved) = (None, None);
        // Nor may a view that moved before hiding pause the marks when the lens comes back:
        // the queued shares are dropped (`read` skips the first frames of a new count).
        self.moving = false;
        self.renderer.share.frame = 0;
    }

    pub fn raise(&self) {
        unsafe {
            let _ = SetWindowPos(self.window.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ColorGrade, Config, Crosshair, LensPosition, LensRadius};
    use crate::render;

    /// Runs the real path on this machine's desktop without ever showing the window.
    #[test]
    #[ignore = "needs a desktop with Desktop Duplication"]
    fn desktop_duplication_runs_hidden() {
        // As main() does; DuplicateOutput1 requires it.
        unsafe { windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).unwrap() };
        let (center, _) = crate::system::monitor_bounds("");
        let t = std::time::Instant::now();
        let mut lens = GpuLens::new(center).expect("GPU lens");
        println!("GpuLens::new took {:?}", t.elapsed());
        lens.set_crosshair(&render::crosshair(&Crosshair::default())).unwrap();
        let mut cfg = Config::default();
        cfg.filter.border = 1;
        let mut samples = 0;
        for i in 0..40 {
            cfg.zoom.radius = LensRadius::new(if i < 20 { 150 } else { 600 });
            // Every other ten frames in a corner: the window moves and resizes off the center.
            cfg.zoom.position = if i % 20 < 10 { LensPosition::Center } else { LensPosition::BottomRight };
            let p = Pipeline { zoom: Some(&cfg.zoom), invert: None, filter: Some(&cfg.filter), motion: Some(&cfg.motion), grade: ColorGrade { sharpness: 1.0, ..cfg.grade }, levels: (0.0, 1.0), opacity: 1.0 };
            let t = std::time::Instant::now();
            if lens.frame(center, &p, p.sizes((640, 360)), true, Some(0.3)).expect("frame").is_some() {
                samples += 1;
            }
            if i % 10 == 0 {
                println!("frame {i} took {:?}", t.elapsed());
            }
        }
        assert!(samples > 10, "auto-levels samples arrived {samples} times");
    }
}
