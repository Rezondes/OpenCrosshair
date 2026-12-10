//! The lenses on the CPU, twin of the GPU shader: sizes and placement, the color grade,
//! and the lens outlines shown while the lenses page is open.

use super::*;
use crate::config::{ColorGrade, ColorVision, Lens, LensShape};
use tiny_skia::{PathBuilder, Pixmap, Rect, Stroke, Transform};

/// The lenses that are on this frame. The screen is filtered, then inverted, then marked
/// where it moved, then zoomed: the filter, inversion and motion shapes are measured on
/// the screen, the zoom shape on the output, so the zoom magnifies the other three.
#[derive(Clone, Copy)]
pub struct Pipeline<'a> {
    pub zoom: Option<&'a Lens>,
    pub invert: Option<&'a Lens>,
    pub filter: Option<&'a Lens>,
    /// GPU path only: outside the other lenses it shows nothing but its marks.
    pub motion: Option<&'a Lens>,
    pub grade: ColorGrade,
    /// Black and white point for `grade.auto_levels`, 0..=1 (see [`levels`]).
    pub levels: (f32, f32),
    /// Of the whole lens window, for fading in and out.
    pub opacity: f32,
}

/// Capture and output rectangles, as (width, height). The capture has odd sides with
/// the screen center its middle pixel; the output holds every lens.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sizes {
    pub cap: (i32, i32),
    pub out: (i32, i32),
    /// The output pixel over the screen center; outside the output when only a moved zoom shows.
    pub center: (i32, i32),
    /// Middle of the zoom lens on the screen, from the screen center.
    pub zoom_at: (i32, i32),
}

impl Sizes {
    /// The screen pixel under the output's middle pixel, for a screen center at `center`.
    pub fn middle(&self, center: (i32, i32)) -> (i32, i32) {
        (center.0 - self.center.0 + self.out.0 / 2, center.1 - self.center.1 + self.out.1 / 2)
    }
}

/// Half extents of `l` with its border and two pixels for the anti-aliased edge.
fn padded(l: &Lens) -> (i32, i32) {
    let (w, h) = l.half();
    let pad = l.border as i32 + 2;
    (w as i32 + pad, h as i32 + pad)
}

/// Middle of the zoom lens `z` from the screen center: in its corner, `margin` inside a
/// monitor reaching `max_half` each way, or nearer the center where it does not fit.
pub fn zoom_at(z: &Lens, max_half: (i32, i32)) -> (i32, i32) {
    let (dx, dy) = z.position.direction();
    let (w, h) = padded(z);
    let room = |half: i32, w: i32| (half - z.margin.get() as i32 - w).max(0);
    (dx * room(max_half.0, w), dy * room(max_half.1, h))
}

/// Whether the zoom lens `z` (see [`zoom_at`]) lies over the screen center.
pub fn zoom_covers_center(z: &Lens, max_half: (i32, i32)) -> bool {
    let at = zoom_at(z, max_half);
    outside(z, -at.0 as f32, -at.1 as f32, 1.0) <= 0.0
}

/// Size of the smallest rectangle holding every box (middle and half extents, from the
/// screen center), cut at `max_half` each way, and its pixel over the screen center.
fn canvas(boxes: impl Iterator<Item = ((i32, i32), (i32, i32))>, max_half: (i32, i32)) -> ((i32, i32), (i32, i32)) {
    let (lo, hi) = boxes
        .map(|((x, y), (w, h))| ((x - w, y - h), (x + w, y + h)))
        .reduce(|(lo, hi), (a, b)| ((lo.0.min(a.0), lo.1.min(a.1)), max2(hi, b)))
        .unwrap_or_default();
    let (lo, hi) = ((lo.0.max(-max_half.0), lo.1.max(-max_half.1)), (hi.0.min(max_half.0), hi.1.min(max_half.1)));
    ((hi.0 - lo.0 + 1, hi.1 - lo.1 + 1), (-lo.0, -lo.1))
}

impl Pipeline<'_> {
    pub fn is_empty(&self) -> bool {
        self.zoom.is_none() && self.invert.is_none() && self.filter.is_none() && self.motion.is_none()
    }

    pub fn factor(&self) -> f32 {
        self.zoom.map_or(1.0, |z| z.factor.get())
    }

    /// What the lenses need around the center, at most `max_half` (half the monitor) each way.
    /// A zoom moved off the center shows in its corner (see [`zoom_at`]).
    pub fn sizes(&self, max_half: (i32, i32)) -> Sizes {
        let f = self.factor();
        let zoom_src = self.zoom.map(|z| {
            let (w, h) = z.half();
            ((w as f32 / f).ceil() as i32 + 1, (h as f32 / f).ceil() as i32 + 1)
        });
        let screen = [self.invert, self.filter, self.motion].into_iter().flatten().map(|l| (l.half().0 as i32, l.half().1 as i32));
        let src = zoom_src.into_iter().chain(screen).fold((0, 0), max2);
        let cap = (2 * src.0.min(max_half.0) + 1, 2 * src.1.min(max_half.1) + 1);
        let zoom_at = self.zoom.map_or((0, 0), |z| zoom_at(z, max_half));
        let boxes = [(self.zoom, zoom_at), (self.invert, (0, 0)), (self.filter, (0, 0)), (self.motion, (0, 0))];
        let (out, center) = canvas(boxes.into_iter().filter_map(|(l, at)| Some((at, padded(l?)))), max_half);
        Sizes { cap, out, center, zoom_at }
    }
}

fn max2(a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
    (a.0.max(b.0), a.1.max(b.1))
}

/// How far the pixel at (`dx`, `dy`) from the center lies outside `l`'s edge, with
/// the shape scaled by `scale`; zero or less is inside. The edge runs half a pixel
/// beyond the outermost pixel, so a rectangle of half width `w` covers `2w + 1` pixels.
/// The GPU shader repeats this rule.
pub fn outside(l: &Lens, dx: f32, dy: f32, scale: f32) -> f32 {
    let (w, h) = l.half();
    let (w, h) = ((w as f32 + 0.5) * scale, (h as f32 + 0.5) * scale);
    match l.shape {
        LensShape::Circle => (dx * dx + dy * dy).sqrt() - w,
        LensShape::Rect => (dx.abs() - w).max(dy.abs() - h),
    }
}

/// Share of a pixel covered by a border `width` wide just outside an edge `d` away.
pub fn border_coverage(d: f32, width: u32) -> f32 {
    (d + 0.5).clamp(0.0, 1.0) - (d + 0.5 - width as f32).clamp(0.0, 1.0)
}

/// Lifts a quotient that lands a hair below .5 (float division is not exact on
/// every GPU) over it, so both paths round it alike. The shader uses the same value.
const NUDGE: f32 = 1e-3;

/// Screen offset shown at output offset `d` inside the zoom lens: rounded half away from zero.
fn zoomed(d: i32, factor: f32) -> i32 {
    ((d.abs() as f32 / factor + 0.5 + NUDGE).floor() as i32) * d.signum()
}

/// Black and white point (1st and 99th percentile) of 8-bit luminance samples, 0..=1.
/// A nearly flat area gets none, or stretching would turn its noise into full contrast.
pub fn levels(lum: &mut [u8]) -> (f32, f32) {
    if lum.is_empty() {
        return (0.0, 1.0);
    }
    lum.sort_unstable();
    let n = lum.len() - 1;
    let (lo, hi) = (lum[n / 100] as f32 / 255.0, lum[n * 99 / 100] as f32 / 255.0);
    if hi - lo < 0.1 { (0.0, 1.0) } else { (lo, hi) }
}

/// Rec. 601 luma of 8-bit RGB, as the shader computes it.
pub fn luma(rgb: [u8; 3]) -> u8 {
    (0.299 * rgb[0] as f32 + 0.587 * rgb[1] as f32 + 0.114 * rgb[2] as f32).round() as u8
}

/// The per-channel part of `g` (levels, contrast, brightness, gamma) as a table.
fn grade_table(g: &ColorGrade, levels: (f32, f32)) -> [f32; 256] {
    let (lo, hi) = if g.auto_levels { levels } else { (0.0, 1.0) };
    std::array::from_fn(|i| {
        let v = ((i as f32 / 255.0 - lo) / (hi - lo)).clamp(0.0, 1.0);
        ((v - 0.5) * g.contrast + 0.5 + g.brightness).clamp(0.0, 1.0).powf(g.gamma)
    })
}

fn saturate(c: [f32; 3], s: f32) -> [f32; 3] {
    let l = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    c.map(|v| (l + (v - l) * s).clamp(0.0, 1.0))
}

pub type Mat3 = [[f32; 3]; 3];
const IDENTITY: Mat3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Daltonization for `v`: the Machado et al. (2009) simulation at full severity
/// tells what the viewer loses, and that difference is moved into channels they
/// still see (Fidaner et al.): `I + shift * (I - simulation)`. Identity for normal vision.
pub fn vision_matrix(v: ColorVision) -> Mat3 {
    const RED_GREEN: Mat3 = [[0.0, 0.0, 0.0], [0.7, 1.0, 0.0], [0.7, 0.0, 1.0]];
    const BLUE: Mat3 = [[1.0, 0.0, 0.7], [0.0, 1.0, 0.7], [0.0, 0.0, 0.0]];
    let (sim, shift) = match v {
        ColorVision::Normal => return IDENTITY,
        ColorVision::Protan => ([[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]], RED_GREEN),
        ColorVision::Deutan => ([[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]], RED_GREEN),
        ColorVision::Tritan => ([[1.255528, -0.076749, -0.178779], [-0.078411, 0.930809, 0.147602], [0.004733, 0.691367, 0.303900]], BLUE),
    };
    std::array::from_fn(|r| std::array::from_fn(|c| IDENTITY[r][c] + (0..3).map(|k| shift[r][k] * (IDENTITY[k][c] - sim[k][c])).sum::<f32>()))
}

/// Hue in degrees (0 red, 120 green, 240 blue); 0 for grays.
fn hue(c: [f32; 3]) -> f32 {
    let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = max - min;
    if d <= 0.0 {
        return 0.0;
    }
    let h = if max == c[0] {
        (c[1] - c[2]) / d
    } else if max == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    };
    (h * 60.0).rem_euclid(360.0)
}

/// Saturation factor of the hue highlight: vivid within half `width` of `center`,
/// fading to nearly gray at `width` away.
fn highlight_factor(c: [f32; 3], center: f32, width: f32) -> f32 {
    let d = (hue(c) - center).abs();
    let w = ((width - d.min(360.0 - d)) / (width / 2.0)).clamp(0.0, 1.0);
    0.15 + 1.45 * w
}

/// The filter's color grade of one pixel, as the shader's `grade` does it (minus sharpening).
fn grade_pixel(rgb: [u8; 3], table: &[f32; 256], g: &ColorGrade, vision: &Mat3) -> [f32; 3] {
    let c = saturate(rgb.map(|v| table[v as usize]), g.saturation);
    let c: [f32; 3] = std::array::from_fn(|r| (vision[r][0] * c[0] + vision[r][1] * c[1] + vision[r][2] * c[2]).clamp(0.0, 1.0));
    if g.highlight { saturate(c, highlight_factor(c, g.highlight_hue, g.highlight_width)) } else { c }
}

/// Premultiplied "over": `src` on top of `dst`.
fn over(dst: [f32; 4], src: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| src[i] + dst[i] * (1.0 - src[3]))
}

/// `c` at `coverage`, premultiplied, 0..=1; the GPU path uses it for its colors too.
pub fn premultiplied(c: Rgba, coverage: f32) -> [f32; 4] {
    let a = c[3] as f32 / 255.0 * coverage;
    [c[0] as f32 / 255.0 * a, c[1] as f32 / 255.0 * a, c[2] as f32 / 255.0 * a, a]
}

/// Draws the lenses of `p` into `out` (of `sizes.out`), the CPU twin of the GPU shader.
/// `cap` is a BGRA screen grab of `sizes.cap` with the screen center in its middle
/// pixel. `cross` (from [`crosshair`]) is magnified into the zoom lens like the screen
/// behind it. Sharpening, edge outlines and the motion marks are left to the GPU (the
/// CPU path keeps no previous frame), so the motion lens draws only its border here.
pub fn lenses(out: &mut Pixmap, cap: &[u8], sizes: &Sizes, p: &Pipeline, cross: Option<&Pixmap>) {
    let (w, h) = (out.width() as i32, out.height() as i32);
    let (ox, oy) = sizes.center;
    let (cw, ch) = sizes.cap;
    let (ax, ay) = sizes.zoom_at;
    let src = |x: i32, y: i32| -> [u8; 3] {
        let (x, y) = ((cw / 2 + x).clamp(0, cw - 1), (ch / 2 + y).clamp(0, ch - 1));
        let i = ((y * cw + x) * 4) as usize;
        [cap[i + 2], cap[i + 1], cap[i]]
    };
    let f = p.factor();
    let table = grade_table(&p.grade, p.levels);
    let vision = vision_matrix(p.grade.color_vision);
    let cross = cross.filter(|_| p.zoom.is_some());
    let data = out.data_mut();
    for y in 0..h {
        let dy = y - oy;
        for x in 0..w {
            let dx = x - ox;
            // From the middle of the zoom lens, which shows the screen center.
            let (zx, zy) = (dx - ax, dy - ay);
            let in_zoom = p.zoom.is_some_and(|z| outside(z, zx as f32, zy as f32, 1.0) <= 0.0);
            // Screen pixel shown here: magnified inside the zoom lens, 1:1 elsewhere.
            let (sx, sy) = if in_zoom { (zoomed(zx, f), zoomed(zy, f)) } else { (dx, dy) };
            let on_screen = |l: Option<&Lens>| l.is_some_and(|l| outside(l, sx as f32, sy as f32, 1.0) <= 0.0);
            let (in_invert, in_filter) = (on_screen(p.invert), on_screen(p.filter));
            let mut px = [0.0; 4];
            if in_zoom || in_invert || in_filter {
                let rgb = src(sx, sy);
                let mut c = rgb.map(|v| v as f32 / 255.0);
                if in_filter {
                    c = grade_pixel(rgb, &table, &p.grade, &vision);
                }
                if in_invert {
                    c = c.map(|v| 1.0 - v);
                }
                px = [c[0], c[1], c[2], 1.0];
                if in_zoom && let Some(cross) = cross {
                    // Nearest neighbour, the same cell the zoomed screen pixel uses.
                    let ext = cross.width() as i32 / 2;
                    let cell = |d: i32| (d as f32 / f + ext as f32 + 0.5 + NUDGE).floor() as i32;
                    let (u, v) = (cell(zx), cell(zy));
                    if (0..cross.width() as i32).contains(&u) && (0..cross.height() as i32).contains(&v) {
                        let i = ((v * cross.width() as i32 + u) * 4) as usize;
                        let c = &cross.data()[i..i + 4];
                        px = over(px, std::array::from_fn(|k| c[k] as f32 / 255.0));
                    }
                }
            }
            // Borders of the filter, inversion and motion lens are magnified with the screen inside the zoom lens.
            let (scale, at) = if in_zoom { (f, (zx, zy)) } else { (1.0, (dx, dy)) };
            for (lens, s, (bx, by)) in [(p.zoom, 1.0, (zx, zy)), (p.invert, scale, at), (p.filter, scale, at), (p.motion, scale, at)] {
                if let Some(l) = lens.filter(|l| l.border > 0) {
                    let cov = border_coverage(outside(l, bx as f32, by as f32, s), l.border);
                    if cov > 0.0 {
                        px = over(px, premultiplied(l.border_color, cov));
                    }
                }
            }
            let i = ((y * w + x) * 4) as usize;
            for k in 0..4 {
                data[i + k] = (px[k] * p.opacity * 255.0).round() as u8;
            }
        }
    }
}

/// Luminance of every `step`-th pixel of `cap` inside the half extents `half`
/// around its middle, for [`levels`].
pub fn luma_samples(cap: &[u8], cap_size: (i32, i32), half: (i32, i32), step: usize) -> Vec<u8> {
    let (cw, ch) = cap_size;
    let (x0, x1) = ((cw / 2 - half.0).max(0), (cw / 2 + half.0).min(cw - 1));
    let (y0, y1) = ((ch / 2 - half.1).max(0), (ch / 2 + half.1).min(ch - 1));
    let mut out = Vec::new();
    for y in (y0..=y1).step_by(step) {
        for x in (x0..=x1).step_by(step) {
            let i = ((y * cw + x) * 4) as usize;
            out.push(luma([cap[i + 2], cap[i + 1], cap[i]]));
        }
    }
    out
}

/// Average color of a BGRA capture, each channel 0..=1.
pub fn mean_rgb(cap: &[u8]) -> [f32; 3] {
    let mut sum = [0u64; 3];
    for p in cap.as_chunks::<4>().0 {
        (0..3).for_each(|k| sum[k] += p[2 - k] as u64);
    }
    let n = (cap.len() / 4).max(1) as f32 * 255.0;
    sum.map(|v| v as f32 / n)
}

/// Colors of the on-screen lens preview, shared with the settings window.
pub const ZOOM_PREVIEW: Rgba = [0, 200, 255, 255];
pub const INVERT_PREVIEW: Rgba = [255, 80, 200, 255];
pub const FILTER_PREVIEW: Rgba = [255, 196, 0, 255];
pub const MOTION_PREVIEW: Rgba = [140, 255, 60, 255];

/// Outline of `l`'s shape grown by `grow`, `width` wide, around point (`cx`, `cy`) of `pm`.
fn outline(pm: &mut Pixmap, l: &Lens, (cx, cy): (f32, f32), grow: f32, width: f32, color: Rgba) {
    let (w, h) = l.half();
    let (w, h) = (w as f32 + 0.5 + grow + width / 2.0, h as f32 + 0.5 + grow + width / 2.0);
    let path = match l.shape {
        LensShape::Circle => PathBuilder::from_circle(cx, cy, w),
        LensShape::Rect => Rect::from_ltrb(cx - w, cy - h, cx + w, cy + h).map(PathBuilder::from_rect),
    };
    if let Some(p) = path {
        pm.stroke_path(&p, &paint(color), &Stroke { width, ..Stroke::default() }, Transform::identity(), None);
    }
}

/// Each lens's shape as a colored outline around its middle (from the screen center),
/// for sizing them in the settings window. At most `max_half` (half the monitor) each
/// way from the center. Also returns the pixmap's middle pixel, from the screen center.
pub fn lens_outlines(lenses: &[(&Lens, (i32, i32), Rgba)], max_half: (i32, i32)) -> (Pixmap, (i32, i32)) {
    let boxes = lenses.iter().map(|(l, at, _)| (*at, (l.half().0 as i32 + 4, l.half().1 as i32 + 4)));
    let ((w, h), center) = canvas(boxes, max_half);
    let mut pm = Pixmap::new(w as u32, h as u32).expect("lens size is clamped");
    for (lens, at, color) in lenses {
        let mid = ((center.0 + at.0) as f32 + 0.5, (center.1 + at.1) as f32 + 0.5);
        // Dark halo under the color keeps the outline visible on any background.
        outline(&mut pm, lens, mid, -1.0, 4.0, [0, 0, 0, 150]);
        outline(&mut pm, lens, mid, 0.0, 2.0, *color);
    }
    (pm, (w / 2 - center.0, h / 2 - center.1))
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Crosshair, LensMargin, LensRadius};

    const SCREEN: (i32, i32) = (1280, 720);

    fn pipe<'a>(zoom: Option<&'a Lens>, invert: Option<&'a Lens>, filter: Option<&'a Lens>) -> Pipeline<'a> {
        Pipeline { zoom, invert, filter, motion: None, grade: ColorGrade::NEUTRAL, levels: (0.0, 1.0), opacity: 1.0 }
    }

    /// Runs the CPU lenses on a gray capture with a white center pixel.
    fn run(p: &Pipeline, cross: Option<&Pixmap>) -> (Pixmap, i32, i32) {
        let s = p.sizes(SCREEN);
        let (cw, ch) = s.cap;
        let mut cap = vec![100u8; (cw * ch * 4) as usize];
        let ci = ((ch / 2 * cw + cw / 2) * 4) as usize;
        cap[ci..ci + 3].copy_from_slice(&[255, 255, 255]);
        let mut out = Pixmap::new(s.out.0 as u32, s.out.1 as u32).unwrap();
        lenses(&mut out, &cap, &s, p, cross);
        (out, s.out.0 / 2, s.out.1 / 2)
    }

    #[test]
    fn invert_then_zoom() {
        let mut cfg = Config::default(); // zoom 3x, radius 150
        cfg.zoom.border = 0;
        cfg.invert.radius = LensRadius::new(30);
        let (out, m, _) = run(&pipe(Some(&cfg.zoom), Some(&cfg.invert), None), None);
        assert_eq!(px(&out, m, m), [0, 0, 0, 255], "white center, inverted");
        assert_eq!(px(&out, m + 1, m), [0, 0, 0, 255], "zoom 3x spreads the center pixel");
        assert_eq!(px(&out, m + 60, m), [155, 155, 155, 255], "screen px 20 is inside the inversion, shown at 60");
        assert_eq!(px(&out, m + 120, m), [100, 100, 100, 255], "screen px 40 is outside the inversion");
        assert_eq!(px(&out, 0, 0)[3], 0, "outside both lenses stays transparent");

        // An inversion wider than the zoom lens continues 1:1 around it.
        cfg.invert.radius = LensRadius::new(200);
        let (out, m, _) = run(&pipe(Some(&cfg.zoom), Some(&cfg.invert), None), None);
        assert_eq!(px(&out, m + 180, m), [155, 155, 155, 255]);
    }

    #[test]
    fn rectangles_cover_their_half_sizes() {
        let l = Lens { shape: LensShape::Rect, half_width: LensRadius::new(40), half_height: LensRadius::new(10), border: 0, ..Lens::default() };
        let (out, mx, my) = run(&pipe(None, Some(&l), None), None);
        assert_eq!((out.width(), out.height()), (2 * 42 + 1, 2 * 12 + 1));
        assert_eq!(px(&out, mx + 40, my + 10), [155, 155, 155, 255], "corner pixel is inside");
        assert_eq!(px(&out, mx + 41, my)[3], 0, "one more is outside");
        assert_eq!(px(&out, mx, my + 11)[3], 0);
    }

    #[test]
    fn sizes_stop_at_the_monitor() {
        let l = Lens { radius: LensRadius::new(2000), ..Lens::default() };
        let s = pipe(Some(&l), None, None).sizes(SCREEN);
        assert_eq!(s.out, (2 * 1280 + 1, 2 * 720 + 1));
        assert_eq!(s.cap, (2 * 668 + 1, 2 * 668 + 1), "2000 / 3x, rounded up, plus one");
        let corner = Lens { position: crate::config::LensPosition::TopRight, ..l };
        assert_eq!(pipe(Some(&corner), None, None).sizes(SCREEN), s, "too big for a corner: stays on the center");
        assert!(zoom_covers_center(&corner, SCREEN), "and hides the crosshair there");
    }

    #[test]
    fn a_moved_zoom_shows_the_center_in_its_corner() {
        let mut cfg = Config::default(); // zoom 3x radius 150
        cfg.zoom = Lens { border: 0, position: crate::config::LensPosition::TopRight, margin: LensMargin::new(20), ..cfg.zoom };
        cfg.invert.radius = LensRadius::new(30);
        let p = pipe(Some(&cfg.zoom), Some(&cfg.invert), None);
        let s = p.sizes(SCREEN);
        assert_eq!(s.zoom_at, (1280 - 20 - 152, -(720 - 20 - 152)), "20 px from the edges, 2 px padding included");
        assert!(!zoom_covers_center(&cfg.zoom, SCREEN), "the crosshair stays in view");
        assert!(zoom_covers_center(&Lens { position: crate::config::LensPosition::Center, ..cfg.zoom }, SCREEN));
        assert_eq!((s.out, s.center), ((32 + 1260 + 1, 700 + 32 + 1), (32, 700)), "from the inversion to the corner, on the monitor");
        let (out, _, _) = run(&p, None);
        let (zx, zy) = (s.center.0 + s.zoom_at.0, s.center.1 + s.zoom_at.1);
        assert_eq!(px(&out, zx, zy), [0, 0, 0, 255], "white center, inverted and magnified in the corner");
        assert_eq!(px(&out, zx + 60, zy), [155, 155, 155, 255], "screen px 20 is inside the inversion, shown at 60");
        assert_eq!(px(&out, zx + 120, zy), [100, 100, 100, 255], "screen px 40 is outside the inversion");
        let (cx, cy) = s.center;
        assert_eq!(px(&out, cx, cy), [0, 0, 0, 255], "the inversion stays on the center, 1:1");
        assert_eq!(px(&out, cx + 20, cy), [155, 155, 155, 255]);
        assert_eq!(px(&out, cx + 40, cy)[3], 0, "no zoom over the center");

        let (pm, middle) = lens_outlines(&[(&cfg.zoom, s.zoom_at, ZOOM_PREVIEW), (&cfg.invert, (0, 0), INVERT_PREVIEW)], SCREEN);
        let center = (pm.width() as i32 / 2 - middle.0, pm.height() as i32 / 2 - middle.1);
        assert_eq!(px(&pm, center.0 + s.zoom_at.0 + 151, center.1 + s.zoom_at.1)[..3], ZOOM_PREVIEW[..3], "zoom outline in its corner");
        assert_eq!(px(&pm, center.0 + 31, center.1)[..3], INVERT_PREVIEW[..3]);
    }

    #[test]
    fn borders_sit_just_outside_and_scale_inside_the_zoom() {
        let mut cfg = Config::default(); // zoom 3x radius 150, border 2
        cfg.invert = Lens { radius: LensRadius::new(20), border: 1, border_color: [255, 0, 0, 255], ..cfg.invert };
        let (out, m, _) = run(&pipe(Some(&cfg.zoom), Some(&cfg.invert), None), None);
        assert_eq!(px(&out, m + 151, m), [200, 200, 200, 200], "zoom border: white at 200 alpha, premultiplied");
        assert_eq!(px(&out, m + 150, m)[3], 255, "lens content up to the edge");
        // Inversion edge at 20.5 screen px is 61.5 output px inside the 3x zoom.
        assert_eq!(px(&out, m + 62, m), [255, 0, 0, 255], "inversion border, magnified position");
        assert_eq!(px(&out, m + 60, m), [155, 155, 155, 255], "inverted content");
    }

    #[test]
    fn filter_grades_only_its_area() {
        let filter = Lens { radius: LensRadius::new(20), border: 0, ..Lens::default() };
        let mut p = pipe(None, None, Some(&filter));
        p.grade = ColorGrade { gamma: 2.0, ..ColorGrade::NEUTRAL };
        let (out, m, _) = run(&p, None);
        let expect = ((100.0f32 / 255.0).powf(2.0) * 255.0).round() as u8;
        assert_eq!(px(&out, m + 5, m), [expect, expect, expect, 255]);
        assert_eq!(px(&out, m + 21, m)[3], 0);
        // Auto levels stretch the 1st to 99th percentile to full range.
        let mut samples: Vec<u8> = (0..=200).map(|i| 50 + i / 2).collect();
        let (lo, hi) = levels(&mut samples);
        assert_eq!(((lo * 255.0).round(), (hi * 255.0).round()), (51.0, 149.0));
        assert_eq!(levels(&mut vec![80; 50]), (0.0, 1.0), "flat area is left alone");
    }

    #[test]
    fn highlight_keeps_its_hue_and_grays_the_rest() {
        let g = ColorGrade { highlight: true, ..ColorGrade::NEUTRAL }; // red, 40 degrees
        let table = grade_table(&g, (0.0, 1.0));
        let spread = |c: [f32; 3]| c.iter().cloned().fold(0.0, f32::max) - c.iter().cloned().fold(1.0, f32::min);
        let red = grade_pixel([200, 40, 40], &table, &g, &IDENTITY);
        let green = grade_pixel([40, 200, 40], &table, &g, &IDENTITY);
        assert!(spread(red) > 0.7, "red stays vivid: {red:?}");
        assert!(spread(green) < 0.15, "green turns nearly gray: {green:?}");
        // The deutan aid pulls red and green apart in blue, which a deutan still sees.
        let m = vision_matrix(ColorVision::Deutan);
        let blue_of = |c: [u8; 3]| grade_pixel(c, &grade_table(&ColorGrade::NEUTRAL, (0.0, 1.0)), &ColorGrade::NEUTRAL, &m)[2];
        assert!(blue_of([200, 40, 40]) - blue_of([40, 200, 40]) > 0.2);
        assert_eq!(vision_matrix(ColorVision::Normal), IDENTITY);
    }

    #[test]
    fn outlines_mark_every_lens() {
        let cfg = Config::default(); // zoom radius 150, invert radius 100, filter rect 240 x 135, motion radius 200
        let all = [(&cfg.zoom, (0, 0), ZOOM_PREVIEW), (&cfg.invert, (0, 0), INVERT_PREVIEW), (&cfg.filter, (0, 0), FILTER_PREVIEW), (&cfg.motion, (0, 0), MOTION_PREVIEW)];
        let (pm, middle) = lens_outlines(&all, SCREEN);
        assert_eq!(middle, (0, 0), "centered on the screen center");
        let (mx, my) = (pm.width() as i32 / 2, pm.height() as i32 / 2);
        assert_eq!(px(&pm, mx + 151, my)[..3], ZOOM_PREVIEW[..3]);
        assert_eq!(px(&pm, mx + 101, my)[..3], INVERT_PREVIEW[..3]);
        assert_eq!(px(&pm, mx + 241, my)[..3], FILTER_PREVIEW[..3]);
        assert_eq!(px(&pm, mx, my + 136)[..3], FILTER_PREVIEW[..3]);
        assert_eq!(px(&pm, mx, my - 201)[..3], MOTION_PREVIEW[..3]);
        assert_eq!(px(&pm, mx, my)[3], 0, "inside stays clear");
    }

    #[test]
    fn the_motion_lens_alone_draws_only_its_border_on_the_cpu() {
        let motion = Lens { radius: LensRadius::new(20), border: 1, border_color: [255, 0, 0, 255], ..Lens::default() };
        let (out, m, _) = run(&Pipeline { motion: Some(&motion), ..pipe(None, None, None) }, None);
        assert_eq!(out.width(), 2 * 23 + 1, "sized for the lens and its border");
        assert_eq!(px(&out, m, m)[3], 0, "no marks without the GPU");
        assert_eq!(px(&out, m + 21, m), [255, 0, 0, 255]);
    }

    #[test]
    fn crosshair_is_zoomed_with_the_lens() {
        let mut cfg = Config::default(); // zoom 3x, radius 150
        cfg.zoom.border = 0;
        let mut c = Crosshair::default();
        c.lines.outline.enabled = false;
        c.lines.thickness = 1.into();
        c.dot = crate::config::Dot { enabled: true, size: 1.into(), color: [255, 0, 0, 255], ..Default::default() };
        c.dot.outline.enabled = false;
        let cross = crosshair(&c);
        let (out, m, _) = run(&pipe(Some(&cfg.zoom), None, None), Some(&cross));
        for d in -1..=1 {
            assert_eq!(px(&out, m + d, m), [255, 0, 0, 255], "1 px dot becomes a 3x3 block, centered");
        }
        assert_eq!(px(&out, m + 2, m), [100, 100, 100, 255], "background next to the block");
        // Right arm: screen pixels 5..=12 out, at 3x output pixels 14..=37.
        assert_eq!(px(&out, m + 20, m), [0, 255, 0, 255], "arm is magnified");
        assert_eq!(px(&out, m + 37, m), [0, 255, 0, 255], "arm reaches 3x its length");
        assert_eq!(px(&out, m + 38, m), [100, 100, 100, 255], "and ends there");
    }
}
