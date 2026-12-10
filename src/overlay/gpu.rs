//! The GPU lens path: Desktop Duplication hands the monitor over as a Direct3D 11
//! texture, one pixel shader applies filter, inversion, motion marks and zoom (the twin
//! of `render::lenses`, which skips the marks), and DirectComposition shows the result in a click-through
//! window that is excluded from capture, so the lens never captures itself.
//!
//! Anything unusual (Remote Desktop, a rotated monitor, a mode change, the lock
//! screen) surfaces as an error; the overlay then falls back to the CPU path.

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

const HLSL: &str = r#"
Texture2D<float4> screen : register(t0);
Texture2D<float4> cross : register(t1);
Texture2D<float4> previous : register(t2); // the frame captured before `screen`, bound only for the motion lens
Texture2D<float4> changedShare : register(t3); // 1 x 1 from share_ps: how much of the motion lens changed
cbuffer P : register(b0) {
    float2 outCenter; float2 srcCenter; // outCenter: render::Sizes::center
    float2 srcSize; float2 crossSize;
    float factor; float crossExt; float levelsLo; float levelsHi;
    float contrast; float brightness; float gamma; float saturation;
    float sharpness; float hdrWhite; float opacity; float smoothing; // hdrWhite: SDR white in scRGB units, 0 for SDR; smoothing: config::Smoothing in order
    float4 lens[4];   // zoom, invert, filter, motion: shape (0 off, 1 circle, 2 rect), half width, half height, border
    float4 border[4]; // premultiplied border colors
    float4 vision[3]; // daltonization matrix rows
    float4 highlight; // on, hue, width
    float4 extra;     // edge outline strength, unused, middle of the zoom lens from the screen center (render::Sizes::zoom_at)
    float4 tint;      // premultiplied color of the motion marks; 0 shows none
    float4 motion;    // change that starts to count, largest changed share of the lens before the view counts as moving (1: any)
};
static const float3 LUMA = float3(0.299, 0.587, 0.114);
// The CPU twin adds the same nudge, so a quotient a hair below .5 rounds alike.
static const float NUDGE = 1e-3;

float4 vs(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}
// render::outside: distance outside the shape edge, half a pixel beyond the last pixel.
float outside(float4 l, float2 d, float scale) {
    float2 h = (l.yz + 0.5) * scale;
    if (l.x < 1.5) return length(d) - h.x;
    float2 q = abs(d) - h;
    return max(q.x, q.y);
}
bool inside(float4 l, float2 d) { return l.x > 0.5 && outside(l, d, 1) <= 0; }
float2 zoomed(float2 d) { return sign(d) * floor(abs(d) / factor + 0.5 + NUDGE); }
float3 srgb(float3 c) { return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1 / 2.4) - 0.055; }
// An HDR desktop arrives as linear scRGB; map SDR white to 1 so lenses look as on an SDR screen.
float3 loadFrom(Texture2D<float4> t, float2 s) {
    float3 c = t.Load(int3(clamp(srcCenter + s, 0, srcSize - 1), 0)).rgb;
    return hdrWhite > 0 ? srgb(saturate(c / hdrWhite)) : c;
}
float3 load(float2 s) { return loadFrom(screen, s); }
float3 grade(float3 c) {
    c = saturate((c - levelsLo) / (levelsHi - levelsLo));
    c = pow(saturate((c - 0.5) * contrast + 0.5 + brightness), gamma);
    float l = dot(c, LUMA);
    c = saturate(l + (c - l) * saturation);
    c = saturate(float3(dot(vision[0].xyz, c), dot(vision[1].xyz, c), dot(vision[2].xyz, c)));
    if (highlight.x > 0.5) {
        // render::hue and render::highlight_factor.
        float mx = max(c.r, max(c.g, c.b)), d = mx - min(c.r, min(c.g, c.b));
        float h = 0;
        if (d > 0) {
            h = mx == c.r ? (c.g - c.b) / d : mx == c.g ? (c.b - c.r) / d + 2 : (c.r - c.g) / d + 4;
            h *= 60;
            if (h < 0) h += 360;
        }
        float dh = abs(h - highlight.y);
        float w = saturate((highlight.z - min(dh, 360 - dh)) / (highlight.z / 2));
        l = dot(c, LUMA);
        c = saturate(l + (c - l) * (0.15 + 1.45 * w));
    }
    return c;
}
float3 sharpen(float3 c, float2 s) {
    float3 blur = 0;
    [unroll] for (int y = -1; y <= 1; y++)
        [unroll] for (int x = -1; x <= 1; x++)
            blur += load(s + float2(x, y) * 2);
    return saturate(c + (c - blur / 9) * sharpness);
}
// Sobel on the screen luma around s; edges are drawn toward white, a flat area stays as it is.
float3 outline(float3 c, float2 s) {
    float2 g = 0;
    [unroll] for (int y = -1; y <= 1; y++)
        [unroll] for (int x = -1; x <= 1; x++)
            g += dot(load(s + float2(x, y)), LUMA) * float2(x * (2 - abs(y)), y * (2 - abs(x)));
    // Auto contrast stretches the image, so the edges are measured on the same scale.
    return lerp(c, 1, saturate(length(g) * 2 / (levelsHi - levelsLo)) * extra.x);
}
// How strongly the screen at s changed since the previous frame, 0..1.
float moved(float2 s) {
    float3 d = abs(load(s) - loadFrom(previous, s));
    return saturate((max(d.r, max(d.g, d.b)) - motion.x) * 8);
}
float4 over(float4 dst, float4 src) { return src + dst * (1 - src.a); }
// Zoom smoothing. Positions are in screen pixels from the center, a whole number at a pixel center.
float3 bilinear(float2 p, bool sharp) {
    float2 b = floor(p), t = p - b;
    // Sharp bilinear: a block stays flat and only blends over one output pixel at its edge.
    if (sharp) t = saturate((t - 0.5) * factor + 0.5);
    return lerp(lerp(load(b), load(b + float2(1, 0)), t.x), lerp(load(b + float2(0, 1)), load(b + 1), t.x), t.y);
}
float4 catmullRom(float t) {
    return float4(t * (-0.5 + t * (1 - 0.5 * t)), 1 + t * t * (-2.5 + 1.5 * t), t * (0.5 + t * (2 - 1.5 * t)), t * t * (-0.5 + 0.5 * t));
}
float3 bicubic(float2 p) {
    float2 b = floor(p), t = p - b;
    float4 wx = catmullRom(t.x), wy = catmullRom(t.y);
    float3 c = 0;
    [unroll] for (int y = 0; y < 4; y++)
        [unroll] for (int x = 0; x < 4; x++)
            c += wx[x] * wy[y] * load(b + float2(x - 1, y - 1));
    return saturate(c);
}
// The zoom's pixel blocks at an output offset between output pixels, bilinear over them.
float3 blocks(float2 q) {
    float2 b = floor(q), t = q - b;
    return lerp(lerp(load(zoomed(b)), load(zoomed(b + float2(1, 0))), t.x), lerp(load(zoomed(b + float2(0, 1))), load(zoomed(b + 1)), t.x), t.y);
}
// FXAA (the compact variant by Timothy Lottes) over the pixel blocks at output offset d.
float3 fxaa(float2 d) {
    float nw = dot(load(zoomed(d + float2(-1, -1))), LUMA), ne = dot(load(zoomed(d + float2(1, -1))), LUMA);
    float sw = dot(load(zoomed(d + float2(-1, 1))), LUMA), se = dot(load(zoomed(d + float2(1, 1))), LUMA);
    float m = dot(load(zoomed(d)), LUMA);
    float lo = min(m, min(min(nw, ne), min(sw, se))), hi = max(m, max(max(nw, ne), max(sw, se)));
    // Along the edge: across the luma gradient.
    float2 dir = float2((sw + se) - (nw + ne), (nw + sw) - (ne + se));
    float reduce = max((nw + ne + sw + se) * (0.25 / 8), 1.0 / 128);
    dir = clamp(dir / (min(abs(dir.x), abs(dir.y)) + reduce), -8, 8);
    float3 a = 0.5 * (blocks(d + dir * (1.0 / 3 - 0.5)) + blocks(d + dir * (2.0 / 3 - 0.5)));
    float3 b = a * 0.5 + 0.25 * (blocks(d - dir * 0.5) + blocks(d + dir * 0.5));
    float lb = dot(b, LUMA);
    return lb < lo || lb > hi ? a : b;
}
// Screen color in the zoom lens at output offset d; s is the screen pixel nearest to it.
float3 zoomColor(float2 d, float2 s) {
    if (smoothing < 0.5) return load(s);
    if (smoothing < 2.5) return bilinear(d / factor, smoothing < 1.5);
    if (smoothing < 3.5) return bicubic(d / factor);
    return fxaa(d);
}

float4 ps(float4 pos : SV_Position) : SV_Target {
    float2 d = floor(pos.xy) - outCenter;
    float2 z = d - extra.zw; // from the middle of the zoom lens, which shows the screen center
    bool inZoom = inside(lens[0], z);
    float2 s = inZoom ? zoomed(z) : d;
    bool inInvert = inside(lens[1], s);
    bool inFilter = inside(lens[2], s);
    float4 px = 0;
    if (inZoom || inInvert || inFilter) {
        float3 c = inZoom ? zoomColor(z, s) : load(s);
        if (inFilter) {
            if (sharpness > 0) c = sharpen(c, s);
            c = grade(c);
            if (extra.x > 0) c = outline(c, s);
        }
        if (inInvert) c = 1 - c;
        px = float4(c, 1);
    }
    // The marks lie over the other lenses, or over the live screen outside them; none while
    // most of the lens changed at once (the camera moves).
    if (tint.a > 0 && inside(lens[3], s) && changedShare.Load(int3(0, 0, 0)).r <= motion.y) px = over(px, tint * moved(s));
    if (inZoom && crossSize.x > 0) {
        float2 u = floor(z / factor + crossExt + 0.5 + NUDGE);
        if (all(u >= 0) && all(u < crossSize)) px = over(px, cross.Load(int3(u, 0)));
    }
    float scale = inZoom ? factor : 1;
    [unroll] for (int i = 0; i < 4; i++) {
        if (lens[i].x > 0.5 && lens[i].w > 0) {
            float e = outside(lens[i], (i == 0 || inZoom) ? z : d, i == 0 ? 1 : scale) + 0.5;
            float cov = saturate(e) - saturate(e - lens[i].w);
            px = over(px, border[i] * cov);
        }
    }
    return px * opacity;
}

// Auto levels: a LUMA_SIDE square grid of screen samples over the filter lens.
float4 luma_ps(float4 pos : SV_Position) : SV_Target {
    float2 t = (floor(pos.xy) + 0.5) / 64 * 2 - 1;
    float2 s = sign(t) * floor(abs(t * lens[2].yz) + 0.5);
    return dot(load(s), LUMA).xxxx;
}

// Motion lens: the share of a 16 x 16 grid over it that changed since the previous frame.
float4 share_ps(float4 pos : SV_Position) : SV_Target {
    float changed = 0, n = 0;
    [loop] for (int y = 0; y < 16; y++) {
        [loop] for (int x = 0; x < 16; x++) {
            float2 t = (float2(x, y) + 0.5) / 16 * 2 - 1;
            float2 s = sign(t) * floor(abs(t * lens[3].yz) + 0.5);
            if (outside(lens[3], s, 1) <= 0) {
                n += 1;
                if (moved(s) > 0) changed += 1;
            }
        }
    }
    return (changed / max(n, 1)).xxxx;
}
"#;

/// Side of the auto-levels sample grid; must match `luma_ps`.
const LUMA_SIDE: u32 = 64;

/// Shader constants; the layout matches the HLSL `cbuffer P`.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct Constants {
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
    hdr_white: f32,
    opacity: f32,
    smoothing: f32,
    lens: [[f32; 4]; 4],
    border: [[f32; 4]; 4],
    vision: [[f32; 4]; 3],
    highlight: [f32; 4],
    extra: [f32; 4],
    tint: [f32; 4],
    motion: [f32; 4],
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

fn texture(dev: &ID3D11Device, desc: &D3D11_TEXTURE2D_DESC, data: Option<(&[u8], u32)>) -> Result<ID3D11Texture2D> {
    let init = data.map(|(d, pitch)| D3D11_SUBRESOURCE_DATA { pSysMem: d.as_ptr() as _, SysMemPitch: pitch, SysMemSlicePitch: 0 });
    let mut t = None;
    unsafe { dev.CreateTexture2D(desc, init.as_ref().map(|i| i as *const _), Some(&mut t))? };
    Ok(t.unwrap())
}

fn shader_view(dev: &ID3D11Device, t: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
    let mut v = None;
    unsafe { dev.CreateShaderResourceView(t, None, Some(&mut v))? };
    Ok(v.unwrap())
}

fn target_view(dev: &ID3D11Device, t: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
    let mut v = None;
    unsafe { dev.CreateRenderTargetView(t, None, Some(&mut v))? };
    Ok(v.unwrap())
}

fn desc_2d(size: (u32, u32), format: DXGI_FORMAT, bind: D3D11_BIND_FLAG) -> D3D11_TEXTURE2D_DESC {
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
struct Readback {
    tex: ID3D11Texture2D,
    target: ID3D11RenderTargetView,
    view: ID3D11ShaderResourceView,
    staging: [ID3D11Texture2D; 4],
    frame: usize,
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
struct Renderer {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    luma_ps: ID3D11PixelShader,
    share_ps: ID3D11PixelShader,
    cb: ID3D11Buffer,
    cross: Option<(ID3D11ShaderResourceView, u32)>,
    /// Bumped on every crosshair upload.
    cross_rev: u64,
    /// Auto-levels samples.
    luma: Readback,
    /// How much of the motion lens changed, 1 x 1: the lens shader reads it in the same
    /// frame, the CPU a few frames later.
    share: Readback,
}

impl Renderer {
    fn new(adapter: Option<&IDXGIAdapter1>) -> Result<Self> {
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
    fn set_crosshair(&mut self, pm: &Pixmap) -> Result<()> {
        let desc = desc_2d((pm.width(), pm.height()), DXGI_FORMAT_R8G8B8A8_UNORM, D3D11_BIND_SHADER_RESOURCE);
        let t = texture(&self.dev, &desc, Some((pm.data(), pm.width() * 4)))?;
        self.cross = Some((shader_view(&self.dev, &t)?, pm.width()));
        self.cross_rev += 1;
        Ok(())
    }

    fn constants(&self, p: &Pipeline, sizes: Sizes, src_center: (i32, i32), src_size: (i32, i32), with_cross: bool) -> Constants {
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

    fn draw(&self, c: &Constants, screen: &ID3D11ShaderResourceView, previous: Option<&ID3D11ShaderResourceView>, target: &ID3D11RenderTargetView, size: (u32, u32)) {
        self.bind(c, screen, [previous, Some(&self.share.view)], target, size, &self.ps);
    }

    /// Queues this frame's auto-levels samples and returns the oldest queued ones,
    /// if the GPU has them ready.
    fn luma_samples(&mut self, c: &Constants, screen: &ID3D11ShaderResourceView) -> Option<Vec<u8>> {
        self.bind(c, screen, [None, None], &self.luma.target, (LUMA_SIDE, LUMA_SIDE), &self.luma_ps);
        self.luma.read(&self.ctx)
    }

    /// Measures how much of the motion lens changed since `previous`, for `draw` in this
    /// frame; returns the share measured a few frames ago, if the GPU has it ready.
    fn changed_share(&mut self, c: &Constants, screen: &ID3D11ShaderResourceView, previous: &ID3D11ShaderResourceView) -> Option<f32> {
        self.bind(c, screen, [Some(previous), None], &self.share.target, (1, 1), &self.share_ps);
        self.share.read(&self.ctx).map(|v| v[0] as f32 / 255.0)
    }
}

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
    use crate::config::{ColorGrade, Config, Crosshair, Lens, LensPosition, LensShape, Smoothing};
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
        let filter = Lens { radius: 30, border: 0, ..Lens::default() };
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
        let filter = Lens { radius: 30, border: 0, ..Lens::default() };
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
            let zoom = Lens { radius: 60, border: 0, factor: 4.0, smoothing, ..Lens::default() };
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
        let motion = Lens { radius: 30, border: 0, ..Lens::default() }; // magenta, sensitivity 90 %
        let other = Lens { radius: 30, border: 0, ..Lens::default() };
        let zoom = Lens { radius: 60, border: 0, factor: 3.0, ..Lens::default() };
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
            cfg.zoom.radius = if i < 20 { 150 } else { 600 };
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

    #[test]
    fn gpu_matches_the_cpu_lenses() {
        let mut cfg = Config::default(); // zoom 3x circle 150 with a border
        cfg.zoom.factor = 2.5;
        cfg.invert = Lens { shape: LensShape::Rect, half_width: 40, half_height: 25, border: 2, border_color: [255, 0, 0, 255], ..cfg.invert };
        cfg.filter = Lens { radius: 90, border: 1, ..cfg.filter };
        cfg.filter.shape = LensShape::Circle;
        // Without a previous frame the motion lens shows only its border, as on the CPU.
        cfg.motion = Lens { shape: LensShape::Rect, half_width: 50, half_height: 30, border: 1, border_color: [0, 255, 0, 255], ..cfg.motion };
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
