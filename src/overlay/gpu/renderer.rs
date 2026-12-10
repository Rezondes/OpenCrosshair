//! The lens shader (`lens.hlsl`) and what drives it: its constants, the Direct3D 11
//! device, and the read-backs of the auto-levels samples and the motion share.

use super::*;

const HLSL: &str = include_str!("lens.hlsl");

/// Side of the auto-levels sample grid; must match `luma_ps`.
const LUMA_SIDE: u32 = 64;

/// Shader constants; the layout matches the HLSL `cbuffer P`.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Constants {
    out_center: [f32; 2],
    src_center: [f32; 2],
    src_size: [f32; 2],
    cross_size: [f32; 2],
    factor: f32,
    cross_ext: f32,
    levels_lo: f32,
    levels_hi: f32,
    contrast: f32,
    brightness: f32,
    gamma: f32,
    saturation: f32,
    sharpness: f32,
    pub(super) hdr_white: f32,
    opacity: f32,
    smoothing: f32,
    lens: [[f32; 4]; 4],
    border: [[f32; 4]; 4],
    vision: [[f32; 4]; 3],
    highlight: [f32; 4],
    extra: [f32; 4],
    pub(super) tint: [f32; 4],
    pub(super) motion: [f32; 4],
}

impl Constants {
    fn new(p: &Pipeline, sizes: Sizes, src_center: (i32, i32), src_size: (i32, i32), cross: Option<u32>) -> Self {
        let g = &p.grade;
        let (lo, hi) = if g.auto_levels { p.levels } else { (0.0, 1.0) };
        let mut c = Constants {
            out_center: [sizes.center.0 as f32, sizes.center.1 as f32],
            src_center: [src_center.0 as f32, src_center.1 as f32],
            src_size: [src_size.0 as f32, src_size.1 as f32],
            cross_size: cross.map_or([0.0; 2], |s| [s as f32; 2]),
            factor: p.factor(),
            cross_ext: cross.map_or(0.0, |s| (s / 2) as f32),
            levels_lo: lo,
            levels_hi: hi,
            contrast: g.contrast,
            brightness: g.brightness,
            gamma: g.gamma,
            saturation: g.saturation,
            sharpness: g.sharpness,
            opacity: p.opacity,
            smoothing: p.zoom.map_or(0.0, |z| z.smoothing as u8 as f32),
            highlight: [g.highlight as u8 as f32, g.highlight_hue, g.highlight_width, 0.0],
            extra: [g.edges, 0.0, sizes.zoom_at.0 as f32, sizes.zoom_at.1 as f32],
            ..Default::default()
        };
        let m = crate::render::vision_matrix(g.color_vision);
        c.vision = m.map(|row| [row[0], row[1], row[2], 0.0]);
        for (i, lens) in [p.zoom, p.invert, p.filter, p.motion].into_iter().enumerate() {
            if let Some(l) = lens {
                let (w, h) = l.half();
                let shape = match l.shape {
                    crate::config::LensShape::Circle => 1.0,
                    crate::config::LensShape::Rect => 2.0,
                };
                c.lens[i] = [shape, w as f32, h as f32, l.border as f32];
                c.border[i] = crate::render::premultiplied(l.border_color, 1.0);
            }
        }
        if let Some(m) = p.motion {
            c.tint = crate::render::premultiplied(m.tint, 1.0);
            // Sensitivity 90 % counts a change of more than 3 % of the full range; any share may change.
            c.motion = [100u32.saturating_sub(m.sensitivity) as f32 * 0.003, 1.0, 0.0, 0.0];
        }
        c
    }
}

fn compile(entry: &str, target: &str) -> Result<Vec<u8>> {
    unsafe {
        let mut code = None;
        let mut errors = None;
        let entry = std::ffi::CString::new(entry).unwrap();
        let target = std::ffi::CString::new(target).unwrap();
        let r = D3DCompile(HLSL.as_ptr() as _, HLSL.len(), PCSTR::null(), None, None, PCSTR(entry.as_ptr() as _), PCSTR(target.as_ptr() as _), 0, 0, &mut code, Some(&mut errors));
        let bytes = |b: &ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec();
        if let Err(e) = r {
            let msg = errors.as_ref().map(|b| String::from_utf8_lossy(&bytes(b)).into_owned()).unwrap_or_default();
            return Err(Error::new(e.code(), msg));
        }
        Ok(bytes(&code.unwrap()))
    }
}

pub(super) fn texture(dev: &ID3D11Device, desc: &D3D11_TEXTURE2D_DESC, data: Option<(&[u8], u32)>) -> Result<ID3D11Texture2D> {
    let init = data.map(|(d, pitch)| D3D11_SUBRESOURCE_DATA { pSysMem: d.as_ptr() as _, SysMemPitch: pitch, SysMemSlicePitch: 0 });
    let mut t = None;
    unsafe { dev.CreateTexture2D(desc, init.as_ref().map(|i| i as *const _), Some(&mut t))? };
    Ok(t.unwrap())
}

pub(super) fn shader_view(dev: &ID3D11Device, t: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
    let mut v = None;
    unsafe { dev.CreateShaderResourceView(t, None, Some(&mut v))? };
    Ok(v.unwrap())
}

pub(super) fn target_view(dev: &ID3D11Device, t: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
    let mut v = None;
    unsafe { dev.CreateRenderTargetView(t, None, Some(&mut v))? };
    Ok(v.unwrap())
}

pub(super) fn desc_2d(size: (u32, u32), format: DXGI_FORMAT, bind: D3D11_BIND_FLAG) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind.0 as u32,
        ..Default::default()
    }
}

fn staging(desc: D3D11_TEXTURE2D_DESC) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..desc }
}

/// A small square render target the CPU reads back a few frames late. DXGI lets the GPU
/// run up to three frames behind, so the ring is one deeper and the CPU never waits for it.
pub(super) struct Readback {
    tex: ID3D11Texture2D,
    target: ID3D11RenderTargetView,
    view: ID3D11ShaderResourceView,
    staging: [ID3D11Texture2D; 4],
    pub(super) frame: usize,
}

impl Readback {
    fn new(dev: &ID3D11Device, side: u32) -> Result<Self> {
        let desc = desc_2d((side, side), DXGI_FORMAT_R8G8B8A8_UNORM, D3D11_BIND_FLAG(D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0));
        let tex = texture(dev, &desc, None)?;
        let [a, b, c, d] = [(); 4].map(|_| texture(dev, &staging(desc), None));
        Ok(Self { target: target_view(dev, &tex)?, view: shader_view(dev, &tex)?, staging: [a?, b?, c?, d?], frame: 0, tex })
    }

    /// Queues what was just drawn into the target and returns the red channel of the
    /// oldest queued image, row by row, if the GPU has it ready.
    fn read(&mut self, ctx: &ID3D11DeviceContext) -> Option<Vec<u8>> {
        self.frame += 1;
        let n = self.staging.len();
        let (now, last) = (&self.staging[self.frame % n], &self.staging[(self.frame + 1) % n]);
        unsafe {
            ctx.CopyResource(now, &self.tex);
            if self.frame < n {
                return None;
            }
            let mut d = D3D11_TEXTURE2D_DESC::default();
            self.tex.GetDesc(&mut d);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(last, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32, Some(&mut m)).ok()?;
            let rows = std::slice::from_raw_parts(m.pData as *const u8, (m.RowPitch * (d.Height - 1) + d.Width * 4) as usize);
            let out = rows.chunks(m.RowPitch as usize).flat_map(|r| r[..(d.Width * 4) as usize].iter().step_by(4).copied()).collect();
            ctx.Unmap(last, 0);
            Some(out)
        }
    }
}

/// Device, shaders and the crosshair texture; draws into any render target.
pub(super) struct Renderer {
    pub(super) dev: ID3D11Device,
    pub(super) ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    luma_ps: ID3D11PixelShader,
    share_ps: ID3D11PixelShader,
    cb: ID3D11Buffer,
    cross: Option<(ID3D11ShaderResourceView, u32)>,
    /// Bumped on every crosshair upload.
    pub(super) cross_rev: u64,
    /// Auto-levels samples.
    luma: Readback,
    /// How much of the motion lens changed, 1 x 1: the lens shader reads it in the same
    /// frame, the CPU a few frames later.
    pub(super) share: Readback,
}

impl Renderer {
    pub(super) fn new(adapter: Option<&IDXGIAdapter1>) -> Result<Self> {
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            let driver = if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_WARP };
            let adapter: Option<IDXGIAdapter> = adapter.map(|a| a.cast()).transpose()?;
            D3D11CreateDevice(adapter.as_ref(), driver, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
            let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (dev.unwrap(), ctx.unwrap());
            let (mut vs, mut ps, mut luma_ps, mut share_ps) = (None, None, None, None);
            dev.CreateVertexShader(&compile("vs", "vs_4_0")?, None, Some(&mut vs))?;
            dev.CreatePixelShader(&compile("ps", "ps_4_0")?, None, Some(&mut ps))?;
            dev.CreatePixelShader(&compile("luma_ps", "ps_4_0")?, None, Some(&mut luma_ps))?;
            dev.CreatePixelShader(&compile("share_ps", "ps_4_0")?, None, Some(&mut share_ps))?;
            let cb_desc = D3D11_BUFFER_DESC { ByteWidth: size_of::<Constants>() as u32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            let mut cb = None;
            dev.CreateBuffer(&cb_desc, None, Some(&mut cb))?;
            let (luma, share) = (Readback::new(&dev, LUMA_SIDE)?, Readback::new(&dev, 1)?);
            Ok(Self { vs: vs.unwrap(), ps: ps.unwrap(), luma_ps: luma_ps.unwrap(), share_ps: share_ps.unwrap(), cb: cb.unwrap(), cross: None, cross_rev: 0, luma, share, dev, ctx })
        }
    }

    /// Uploads the crosshair (premultiplied RGBA, square, odd side) for the zoom lens.
    pub(super) fn set_crosshair(&mut self, pm: &Pixmap) -> Result<()> {
        let desc = desc_2d((pm.width(), pm.height()), DXGI_FORMAT_R8G8B8A8_UNORM, D3D11_BIND_SHADER_RESOURCE);
        let t = texture(&self.dev, &desc, Some((pm.data(), pm.width() * 4)))?;
        self.cross = Some((shader_view(&self.dev, &t)?, pm.width()));
        self.cross_rev += 1;
        Ok(())
    }

    pub(super) fn constants(&self, p: &Pipeline, sizes: Sizes, src_center: (i32, i32), src_size: (i32, i32), with_cross: bool) -> Constants {
        Constants::new(p, sizes, src_center, src_size, self.cross.as_ref().filter(|_| with_cross).map(|c| c.1))
    }

    /// `views`: the previous frame and the changed share for the motion lens, where used.
    fn bind(&self, c: &Constants, screen: &ID3D11ShaderResourceView, views: [Option<&ID3D11ShaderResourceView>; 2], target: &ID3D11RenderTargetView, size: (u32, u32), ps: &ID3D11PixelShader) {
        unsafe {
            let ctx = &self.ctx;
            ctx.UpdateSubresource(&self.cb, 0, None, c as *const _ as _, 0, 0);
            ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: size.0 as f32, Height: size.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(ps, None);
            ctx.PSSetShaderResources(0, Some(&[Some(screen.clone()), self.cross.as_ref().map(|c| c.0.clone()), views[0].cloned(), views[1].cloned()]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.Draw(3, 0);
        }
    }

    pub(super) fn draw(&self, c: &Constants, screen: &ID3D11ShaderResourceView, previous: Option<&ID3D11ShaderResourceView>, target: &ID3D11RenderTargetView, size: (u32, u32)) {
        self.bind(c, screen, [previous, Some(&self.share.view)], target, size, &self.ps);
    }

    /// Queues this frame's auto-levels samples and returns the oldest queued ones,
    /// if the GPU has them ready.
    pub(super) fn luma_samples(&mut self, c: &Constants, screen: &ID3D11ShaderResourceView) -> Option<Vec<u8>> {
        self.bind(c, screen, [None, None], &self.luma.target, (LUMA_SIDE, LUMA_SIDE), &self.luma_ps);
        self.luma.read(&self.ctx)
    }

    /// Measures how much of the motion lens changed since `previous`, for `draw` in this
    /// frame; returns the share measured a few frames ago, if the GPU has it ready.
    pub(super) fn changed_share(&mut self, c: &Constants, screen: &ID3D11ShaderResourceView, previous: &ID3D11ShaderResourceView) -> Option<f32> {
        self.bind(c, screen, [Some(previous), None], &self.share.target, (1, 1), &self.share_ps);
        self.share.read(&self.ctx).map(|v| v[0] as f32 / 255.0)
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ColorGrade, Config, Crosshair, Lens, LensPosition, LensRadius, LensShape, Smoothing, ZoomFactor};
    use crate::render;

    /// Renders `p` on WARP over `cap` (BGRA) and reads the result back as RGBA.
    /// With `hdr_white` above 0 the capture is handed over as linear scRGB floats,
    /// like Desktop Duplication delivers an HDR desktop. `prev` is the frame captured before
    /// `cap` and the motion lens's `auto_pause` (1: off), as `GpuLens::frame` takes it.
    fn gpu_lenses(cap: &[u8], cap_size: (i32, i32), p: &Pipeline, sizes: Sizes, cross: Option<&Pixmap>, hdr_white: f32, prev: Option<(&[u8], f32)>) -> Vec<u8> {
        let mut r = Renderer::new(None).expect("WARP device");
        if let Some(c) = cross {
            r.set_crosshair(c).unwrap();
        }
        let (cw, ch) = (cap_size.0 as u32, cap_size.1 as u32);
        let upload = |cap: &[u8]| if hdr_white > 0.0 {
            let linear = |v: u8| {
                let v = v as f32 / 255.0;
                (if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }) * hdr_white
            };
            let floats: Vec<f32> = cap.chunks(4).flat_map(|p| [linear(p[2]), linear(p[1]), linear(p[0]), 1.0]).collect();
            let bytes: Vec<u8> = floats.iter().flat_map(|f| f.to_ne_bytes()).collect();
            texture(&r.dev, &desc_2d((cw, ch), DXGI_FORMAT_R32G32B32A32_FLOAT, D3D11_BIND_SHADER_RESOURCE), Some((&bytes, cw * 16))).unwrap()
        } else {
            texture(&r.dev, &desc_2d((cw, ch), DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_SHADER_RESOURCE), Some((cap, cw * 4))).unwrap()
        };
        let src_view = shader_view(&r.dev, &upload(cap)).unwrap();
        let prev_view = prev.map(|(p, _)| shader_view(&r.dev, &upload(p)).unwrap());
        let (w, h) = (sizes.out.0 as u32, sizes.out.1 as u32);
        let out_desc = desc_2d((w, h), DXGI_FORMAT_R8G8B8A8_UNORM, D3D11_BIND_RENDER_TARGET);
        let out = texture(&r.dev, &out_desc, None).unwrap();
        let mut c = r.constants(p, sizes, (cap_size.0 / 2, cap_size.1 / 2), cap_size, cross.is_some());
        c.hdr_white = hdr_white;
        match (prev, &prev_view) {
            (Some((_, limit)), Some(v)) => {
                c.motion[1] = limit;
                r.changed_share(&c, &src_view, v);
            }
            _ => c.tint = [0.0; 4],
        }
        r.draw(&c, &src_view, prev_view.as_ref(), &target_view(&r.dev, &out).unwrap(), (w, h));
        let read = texture(&r.dev, &staging(out_desc), None).unwrap();
        unsafe {
            r.ctx.CopyResource(&read, &out);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            r.ctx.Map(&read, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
            let rows = std::slice::from_raw_parts(m.pData as *const u8, (m.RowPitch * h) as usize);
            let px = rows.chunks(m.RowPitch as usize).flat_map(|row| row[..(w * 4) as usize].to_vec()).collect();
            r.ctx.Unmap(&read, 0);
            px
        }
    }

    #[test]
    fn sharpening_leaves_a_flat_area_alone_and_lifts_an_edge() {
        let filter = Lens { radius: LensRadius::new(30), border: 0, ..Lens::default() };
        let grade = ColorGrade { sharpness: 1.2, ..ColorGrade::NEUTRAL };
        let p = Pipeline { zoom: None, invert: None, filter: Some(&filter), motion: None, grade, levels: (0.0, 1.0), opacity: 1.0 };
        let sizes = p.sizes((1280, 720));
        let (cw, ch) = sizes.cap;
        // Left half dark gray, right half light gray.
        let cap: Vec<u8> = (0..cw * ch).flat_map(|i| if i % cw <= cw / 2 { [60u8, 60, 60, 255] } else { [180, 180, 180, 255] }).collect();
        let gpu = gpu_lenses(&cap, sizes.cap, &p, sizes, None, 0.0, None);
        let at = |x: i32| gpu[(((ch / 2) * sizes.out.0 + sizes.out.0 / 2 + x) * 4) as usize];
        assert_eq!(at(-10), 60, "flat area unchanged");
        assert!(at(1) > 180, "bright side of the edge gets brighter: {}", at(1));
        assert!(at(0) < 60, "dark side of the edge gets darker: {}", at(0));
    }

    #[test]
    fn edges_leave_a_flat_area_alone_and_outline_an_edge() {
        let filter = Lens { radius: LensRadius::new(30), border: 0, ..Lens::default() };
        let grade = ColorGrade { edges: 1.0, ..ColorGrade::NEUTRAL };
        let p = Pipeline { zoom: None, invert: None, filter: Some(&filter), motion: None, grade, levels: (0.0, 1.0), opacity: 1.0 };
        let sizes = p.sizes((1280, 720));
        let (cw, ch) = sizes.cap;
        let cap: Vec<u8> = (0..cw * ch).flat_map(|i| if i % cw <= cw / 2 { [60u8, 60, 60, 255] } else { [180, 180, 180, 255] }).collect();
        let gpu = gpu_lenses(&cap, sizes.cap, &p, sizes, None, 0.0, None);
        let at = |x: i32| gpu[(((ch / 2) * sizes.out.0 + sizes.out.0 / 2 + x) * 4) as usize];
        assert_eq!((at(-10), at(10)), (60, 180), "flat areas unchanged");
        assert!(at(0) > 60, "dark side of the edge gets outlined: {}", at(0));
        assert!(at(1) > 180, "bright side of the edge gets outlined: {}", at(1));
    }

    #[test]
    fn zoom_smoothing_blends_a_diagonal_edge_only_when_on() {
        // Black below the diagonal, white above it.
        let blended = |smoothing| {
            let zoom = Lens { radius: LensRadius::new(60), border: 0, factor: ZoomFactor::new(4.0), smoothing, ..Lens::default() };
            let p = Pipeline { zoom: Some(&zoom), invert: None, filter: None, motion: None, grade: ColorGrade::NEUTRAL, levels: (0.0, 1.0), opacity: 1.0 };
            let sizes = p.sizes((1280, 720));
            let (cw, ch) = sizes.cap;
            let cap: Vec<u8> = (0..cw * ch).flat_map(|i| if i % cw > i / cw { [255u8; 4] } else { [0, 0, 0, 255] }).collect();
            gpu_lenses(&cap, sizes.cap, &p, sizes, None, 0.0, None).chunks(4).filter(|px| px[3] == 255 && px[0] != 0 && px[0] != 255).count()
        };
        assert_eq!(blended(Smoothing::Off), 0, "off: only sharp pixel blocks");
        for s in [Smoothing::SharpBilinear, Smoothing::Bilinear, Smoothing::Bicubic, Smoothing::Fxaa] {
            assert!(blended(s) > 20, "{s:?} blends the edge: {}", blended(s));
        }
    }

    #[test]
    fn motion_lens_marks_only_changed_pixels_alone_and_with_the_other_lenses() {
        let motion = Lens { radius: LensRadius::new(30), border: 0, ..Lens::default() }; // magenta, sensitivity 90 %
        let other = Lens { radius: LensRadius::new(30), border: 0, ..Lens::default() };
        let zoom = Lens { radius: LensRadius::new(60), border: 0, factor: ZoomFactor::new(3.0), ..Lens::default() };
        let alone = Pipeline { zoom: None, invert: None, filter: None, motion: Some(&motion), grade: ColorGrade::NEUTRAL, levels: (0.0, 1.0), opacity: 1.0 };
        let (cw, ch) = alone.sizes((1280, 720)).cap;
        let gray = [100u8, 100, 100, 255].repeat((cw * ch) as usize);
        let changed = |v: u8| {
            let mut c = gray.clone();
            let mid = (((ch / 2) * cw + cw / 2) * 4) as usize;
            c[mid..mid + 3].copy_from_slice(&[v; 3]);
            c
        };
        // The output pixel `x` right of the screen center, as RGBA.
        let run = |p: &Pipeline, cap: &[u8], limit: f32, x: i32| {
            let s = p.sizes((1280, 720));
            assert_eq!(s.cap, (cw, ch), "every case reads the same capture");
            let px = gpu_lenses(cap, s.cap, p, s, None, 0.0, Some((&gray, limit)));
            let i = ((s.center.1 * s.out.0 + s.center.0 + x) * 4) as usize;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        let magenta = [255, 0, 255, 255];
        assert_eq!(run(&alone, &gray, 1.0, 0), [0; 4], "unchanged: nothing over the live screen");
        assert_eq!(run(&alone, &changed(250), 1.0, 0), magenta, "changed pixel: marked, with the filter off");
        assert_eq!(run(&alone, &changed(250), 1.0, 5), [0; 4], "unchanged neighbour stays clear");
        assert!(run(&alone, &changed(120), 1.0, 0)[3] > 0, "a small change counts at 90 %");
        let dull = Lens { sensitivity: 50, ..motion };
        assert_eq!(run(&Pipeline { motion: Some(&dull), ..alone }, &changed(120), 1.0, 0), [0; 4], "but not at 50 %");
        // Filtered and inverted first, so the marks keep their color.
        let both = Pipeline { invert: Some(&other), filter: Some(&other), ..alone };
        assert_eq!(run(&both, &changed(250), 1.0, 0), magenta);
        assert_eq!(run(&both, &changed(250), 1.0, 5), [155, 155, 155, 255], "the neighbour is inverted");
        // Magnified with the screen in the zoom: the 3x block of the center pixel.
        let zoomed = Pipeline { zoom: Some(&zoom), ..alone };
        assert_eq!((run(&zoomed, &changed(250), 1.0, -1), run(&zoomed, &changed(250), 1.0, 1)), (magenta, magenta));
        assert_eq!(run(&zoomed, &changed(250), 1.0, 3), [100, 100, 100, 255]);
        // Automatic pause: with the whole lens changed, the view moves and nothing is marked.
        let all = [250u8, 250, 250, 255].repeat((cw * ch) as usize);
        assert_eq!(run(&alone, &all, 1.0, 0), magenta, "no pause: marked");
        assert_eq!(run(&alone, &all, 0.3, 0), [0; 4], "more than 30 % changed: paused");
        assert_eq!(run(&alone, &changed(250), 0.3, 0), magenta, "one pixel is no camera movement");
    }

    #[test]
    fn gpu_matches_the_cpu_lenses() {
        let mut cfg = Config::default(); // zoom 3x circle 150 with a border
        cfg.zoom.factor = ZoomFactor::new(2.5);
        cfg.invert = Lens { shape: LensShape::Rect, half_width: LensRadius::new(40), half_height: LensRadius::new(25), border: 2, border_color: [255, 0, 0, 255], ..cfg.invert };
        cfg.filter = Lens { radius: LensRadius::new(90), border: 1, ..cfg.filter };
        cfg.filter.shape = LensShape::Circle;
        // Without a previous frame the motion lens shows only its border, as on the CPU.
        cfg.motion = Lens { shape: LensShape::Rect, half_width: LensRadius::new(50), half_height: LensRadius::new(30), border: 1, border_color: [0, 255, 0, 255], ..cfg.motion };
        let grade = ColorGrade { auto_levels: true, contrast: 1.3, brightness: 0.05, gamma: 1.35, saturation: 1.4, ..ColorGrade::NEUTRAL };
        let p = Pipeline { zoom: Some(&cfg.zoom), invert: Some(&cfg.invert), filter: Some(&cfg.filter), motion: Some(&cfg.motion), grade, levels: (0.1, 0.8), opacity: 1.0 };
        let sizes = p.sizes((1280, 720));
        let (cw, ch) = sizes.cap;
        // Deterministic noise, so every lookup lands on a distinct color.
        let cap: Vec<u8> = (0..(cw * ch * 4) as u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        let cross = render::crosshair(&Crosshair::default());

        let mut cpu = Pixmap::new(sizes.out.0 as u32, sizes.out.1 as u32).unwrap();
        render::lenses(&mut cpu, &cap, &sizes, &p, Some(&cross));
        for hdr_white in [0.0, 2.5] {
            let gpu = gpu_lenses(&cap, sizes.cap, &p, sizes, Some(&cross), hdr_white, None);
            let worst = cpu.data().iter().zip(&gpu).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(worst <= 2, "largest channel difference {worst} (HDR white {hdr_white})");
        }
        // The zoom in a corner, the other lenses still on the center (and magnified in the zoom).
        let corner = Lens { position: LensPosition::BottomLeft, ..cfg.zoom };
        let moved = Pipeline { zoom: Some(&corner), ..p };
        let moved_sizes = moved.sizes((400, 300));
        assert_eq!(moved_sizes.cap, sizes.cap, "same capture, so the same noise fits");
        assert!(moved_sizes.zoom_at.0 < -200 && moved_sizes.zoom_at.1 > 100, "moved: {:?}", moved_sizes.zoom_at);
        let mut cpu = Pixmap::new(moved_sizes.out.0 as u32, moved_sizes.out.1 as u32).unwrap();
        render::lenses(&mut cpu, &cap, &moved_sizes, &moved, Some(&cross));
        let gpu = gpu_lenses(&cap, sizes.cap, &moved, moved_sizes, Some(&cross), 0.0, None);
        let worst = cpu.data().iter().zip(&gpu).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(worst <= 2, "largest channel difference {worst} with the zoom in a corner");
        // Color vision aid and hue highlight, each on its own.
        for grade in [
            ColorGrade { color_vision: crate::config::ColorVision::Deutan, ..ColorGrade::NEUTRAL },
            ColorGrade { highlight: true, highlight_hue: 200.0, highlight_width: 60.0, ..ColorGrade::NEUTRAL },
        ] {
            let p = Pipeline { grade, ..p };
            let mut cpu = Pixmap::new(sizes.out.0 as u32, sizes.out.1 as u32).unwrap();
            render::lenses(&mut cpu, &cap, &sizes, &p, Some(&cross));
            let gpu = gpu_lenses(&cap, sizes.cap, &p, sizes, Some(&cross), 0.0, None);
            let off = cpu.data().iter().zip(&gpu).filter(|(a, b)| a.abs_diff(**b) > 2).count();
            // A hue exactly between two channel maxima can fall either way; allow a handful.
            assert!(off < cpu.data().len() / 1000, "{off} channels differ for {grade:?}");
        }
    }
}
