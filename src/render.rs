//! CPU rendering of the crosshair and the zoom, inversion, filter and motion lenses.
//! Output is tiny-skia's premultiplied RGBA.

use crate::config::{ColorGrade, ColorVision, Crosshair, DotShape, Layer, Lens, LensShape, Outline, Rgba, Shape, Sonar};
use std::time::Duration;
use tiny_skia::{ColorU8, FilterQuality, FillRule, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform};

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], c[3]);
    p.anti_alias = true;
    p
}

/// Odd widths are centered on a pixel center, even widths on a pixel corner,
/// so axis-aligned edges land on whole pixels and stay sharp.
fn parity_offset(width: u32) -> f32 {
    if width % 2 == 1 { 0.5 } else { 0.0 }
}

/// One center for every part of the crosshair, so nothing sits half a pixel off.
/// The lines pick it (they are the part where a soft edge shows most), then the dot,
/// then the image. A dot of the other parity gets soft edges instead of an off-center
/// position. Otherwise the pixel corner: the true screen center on even resolutions.
fn origin_offset(c: &Crosshair) -> f32 {
    if c.lines.visible() {
        parity_offset(c.lines.thickness)
    } else if c.dot.enabled {
        parity_offset(c.dot.size)
    } else if c.image.size.0 > 0 {
        parity_offset((c.image.size.0 as f32 * c.image.scale).round() as u32)
    } else {
        0.0
    }
}

fn grow(r: [f32; 4], by: f32) -> Option<Rect> {
    Rect::from_ltrb(r[0] - by, r[1] - by, r[2] + by, r[3] + by)
}

fn outline_width(o: &Outline) -> Option<f32> {
    (o.width() > 0).then_some(o.width() as f32)
}

/// Draws `c` with its center on pixel (`cx`, `cy`), ignoring `c.offset_*` and `c.opacity`.
fn draw(pm: &mut Pixmap, c: &Crosshair, cx: i32, cy: i32) {
    let o = origin_offset(c);
    let at = Transform::from_rotate(c.rotation).post_translate(cx as f32 + o, cy as f32 + o);

    // Arms as [left, top, right, bottom] relative to the center. With a pixel-center
    // origin the gap starts after the center pixel's half, hence the `o`.
    let l = &c.lines;
    let (t, s, e) = (l.thickness as f32 / 2.0, l.gap as f32 + o, (l.gap + l.length) as f32 + o);
    let mut arms = vec![[s, -t, e, t], [-e, -t, -s, t], [-t, s, t, e]];
    if !l.t_style {
        arms.push([-t, -e, t, -s]);
    }
    let lines_on = l.visible();
    let ring = &c.ring;
    let ring_path = PathBuilder::from_circle(0.0, 0.0, ring.radius as f32);
    let dot = &c.dot;
    let dot_rect = [-(dot.size as f32) / 2.0, -(dot.size as f32) / 2.0, dot.size as f32 / 2.0, dot.size as f32 / 2.0];
    let dot_path = |by: f32| -> Option<Path> {
        match dot.shape {
            DotShape::Square => grow(dot_rect, by).map(PathBuilder::from_rect),
            DotShape::Circle => PathBuilder::from_circle(0.0, 0.0, dot.size as f32 / 2.0 + by),
        }
    };
    let ring_stroke = |w: f32| Stroke { width: w, ..Stroke::default() };

    // All outlines first, so no outline covers a neighbouring fill.
    if ring.enabled
        && let (Some(ow), Some(p)) = (outline_width(&ring.outline), &ring_path)
    {
        pm.stroke_path(p, &paint(ring.outline.color), &ring_stroke(ring.thickness as f32 + 2.0 * ow), at, None);
    }
    if lines_on && let Some(ow) = outline_width(&l.outline) {
        for r in arms.iter().filter_map(|a| grow(*a, ow)) {
            pm.fill_rect(r, &paint(l.outline.color), at, None);
        }
    }
    if dot.enabled
        && let Some(ow) = outline_width(&dot.outline)
        && let Some(p) = dot_path(ow)
    {
        pm.fill_path(&p, &paint(dot.outline.color), FillRule::Winding, at, None);
    }

    if ring.enabled && let Some(p) = &ring_path {
        pm.stroke_path(p, &paint(ring.color), &ring_stroke(ring.thickness as f32), at, None);
    }
    if lines_on {
        for r in arms.iter().filter_map(|a| grow(*a, 0.0)) {
            pm.fill_rect(r, &paint(l.color), at, None);
        }
    }
    if dot.enabled && let Some(p) = dot_path(0.0) {
        pm.fill_path(&p, &paint(dot.color), FillRule::Winding, at, None);
    }
}

/// The custom PNG, centered on pixel (`cx`, `cy`), under the vector parts.
fn draw_image(pm: &mut Pixmap, c: &Crosshair, cx: i32, cy: i32) {
    // `sanitize` has checked the header size, so decoding cannot allocate much.
    let Some(img) = (c.image.size.0 > 0).then(|| c.image.bytes()).flatten().and_then(|b| Pixmap::decode_png(&b).ok()) else {
        return;
    };
    let s = c.image.scale;
    // Whole-number scales stay pixel-sharp.
    let quality = if s.fract() == 0.0 && c.rotation == 0.0 { FilterQuality::Nearest } else { FilterQuality::Bicubic };
    let (w, h) = (img.width() as f32, img.height() as f32);
    let o = origin_offset(c);
    let t = Transform::from_translate(-w / 2.0, -h / 2.0).post_scale(s, s).post_rotate(c.rotation).post_translate(cx as f32 + o, cy as f32 + o);
    pm.draw_pixmap(0, 0, img.as_ref(), &PixmapPaint { quality, ..PixmapPaint::default() }, t, None);
}

/// The layers over the rest, first to last, each drawn alone (see [`layer`]) and laid
/// on at its offset, which turns with the crosshair, with its own opacity.
fn draw_layers(pm: &mut Pixmap, c: &Crosshair, cx: i32, cy: i32) {
    let (sin, cos) = c.rotation.to_radians().sin_cos();
    for l in c.layers.iter().filter(|l| l.visible && l.opacity > 0.0) {
        let alone = layer(l, c.rotation);
        let (x, y) = (l.offset_x as f32, l.offset_y as f32);
        let (x, y) = ((x * cos - y * sin).round() as i32, (x * sin + y * cos).round() as i32);
        let half = alone.width() as i32 / 2;
        // Whole-pixel position and nearest: a plain copy, no resampling.
        let paint = PixmapPaint { opacity: l.opacity, quality: FilterQuality::Nearest, ..PixmapPaint::default() };
        pm.draw_pixmap(cx + x - half, cy + y - half, alone.as_ref(), &paint, Transform::identity(), None);
    }
}

/// Layer `l` alone, turned `turn` degrees more, around the middle pixel of an odd-sided
/// pixmap that just holds it.
fn layer(l: &Layer, turn: f32) -> Pixmap {
    let rotation = (l.rotation + turn).rem_euclid(360.0);
    if let Some(part) = l.part() {
        return crosshair(&Crosshair { rotation, ..part });
    }
    let ext = (l.shape_reach() as f32 * 1.42).ceil() as i32 + 2;
    let mut pm = Pixmap::new(2 * ext as u32 + 1, 2 * ext as u32 + 1).expect("layer sizes are clamped");
    // Each side parity-centered, so the edges stay sharp unturned.
    let at = |w: u32, h: u32| Transform::from_rotate(rotation).post_translate(ext as f32 + parity_offset(w), ext as f32 + parity_offset(h));
    match &l.shape {
        Shape::Rect { width, height } => {
            let (w, h) = (*width as f32 / 2.0, *height as f32 / 2.0);
            let r = [-w, -h, w, h];
            if let Some(ow) = outline_width(&l.outline)
                && let Some(o) = grow(r, ow)
            {
                pm.fill_rect(o, &paint(l.outline.color), at(*width, *height), None);
            }
            if let Some(f) = grow(r, 0.0) {
                pm.fill_rect(f, &paint(l.color), at(*width, *height), None);
            }
        }
        Shape::Pixels(art) => {
            // One pixel per cell, scaled up with nearest: every cell stays a sharp square.
            let mut cells = Pixmap::new(art.width, art.height).expect("grid is clamped");
            for (px, c) in cells.pixels_mut().iter_mut().zip(art.rgba().as_chunks::<4>().0) {
                *px = ColorU8::from_rgba(c[0], c[1], c[2], c[3]).premultiply();
            }
            let p = art.pixel as f32;
            let t = Transform::from_translate(-(art.width as f32) / 2.0, -(art.height as f32) / 2.0).post_scale(p, p).post_concat(at(art.width * art.pixel, art.height * art.pixel));
            pm.draw_pixmap(0, 0, cells.as_ref(), &PixmapPaint { quality: FilterQuality::Nearest, ..PixmapPaint::default() }, t, None);
        }
        _ => {}
    }
    pm
}

/// Whether a crosshair should switch to (or stay with) its inverted colors over a
/// background of luma `bg`, its own main color having luma `main` (both 0..=1).
/// Switching needs a clear margin, so a background near the middle does not flicker.
pub fn prefer_inverted(now_inverted: bool, main: f32, bg: f32) -> bool {
    let (normal, inverted) = ((main - bg).abs(), (1.0 - main - bg).abs());
    if now_inverted { normal <= inverted + 0.1 } else { inverted > normal + 0.1 }
}

/// What adaptive colors show over the background, see [`adaptive_tone`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tone {
    /// Drawn dark, over a bright background.
    pub dark: bool,
    /// Hue in degrees, opposite the background's; `None` over a gray background, whose
    /// hue is noise: the colors are then gray too.
    pub hue: Option<f32>,
}

impl Tone {
    /// An adaptive fill: the hue at full saturation, lightness 0.2 when dark, else 0.8.
    pub fn fill(&self) -> [u8; 3] {
        hsl(self.hue, if self.dark { 0.2 } else { 0.8 })
    }

    /// An adaptive outline: the fill's opposite lightness, so it still frames the fill.
    pub fn outline(&self) -> [u8; 3] {
        hsl(self.hue, if self.dark { 0.8 } else { 0.2 })
    }
}

/// Full saturation, or gray without a hue; `l` 0..=1.
fn hsl(hue: Option<f32>, l: f32) -> [u8; 3] {
    let Some(h) = hue else { return [(l * 255.0).round() as u8; 3] };
    let a = l.min(1.0 - l);
    let f = |n: f32| {
        let k = (n + h / 30.0).rem_euclid(12.0);
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    };
    [f(0.0), f(8.0), f(4.0)]
}

/// The tone adaptive colors take over a background of average color `bg` (each channel
/// 0..=1), the tone shown being `now`: the complementary hue with the opposite lightness,
/// so it stands out. Every choice has a margin, so a background near a boundary does not
/// flicker and a steady one never redraws: light or dark as [`prefer_inverted`] decides
/// for a white crosshair; a hue once the background is colorful (chroma above 0.15, gray
/// again below 0.1), and a new hue only once it moved more than 30 degrees.
pub fn adaptive_tone(now: Option<Tone>, bg: [f32; 3]) -> Tone {
    let [r, g, b] = bg;
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let dark = prefer_inverted(now.is_some_and(|t| t.dark), 1.0, 0.299 * r + 0.587 * g + 0.114 * b);
    let was = now.and_then(|t| t.hue);
    // Chroma, not saturation: near black or white a faint tint would read as saturated.
    let hue = (d > if was.is_some() { 0.1 } else { 0.15 }).then(|| {
        let h = if hi == r { (g - b) / d } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
        let opposite = (h * 60.0 + 180.0).rem_euclid(360.0);
        match was {
            Some(w) if 180.0 - ((opposite - w).abs() - 180.0).abs() <= 30.0 => w,
            _ => opposite,
        }
    });
    Tone { dark, hue }
}

/// Animated layers redraw at most this often, about 30 times a second.
pub const ANIMATION_FRAME: Duration = Duration::from_millis(33);

/// The wait before the next animation frame after one that took `cost` to draw.
/// `MAX_FRAME_PIXELS` keeps a frame to a few milliseconds; a slow one anyway (a busy
/// machine) waits four times its cost, so animation takes at most about a fifth of the
/// thread drawing it: the overlay thread also polls the hotkeys, the settings window
/// must stay responsive.
pub fn animation_gap(cost: Duration) -> Duration {
    ANIMATION_FRAME.max(cost * 4)
}

/// Square pixmap of odd side `2 * extent + 1` of `c` at its scale; the screen center
/// maps to its middle pixel. Animated layers show their pose at the loop start.
pub fn crosshair(c: &Crosshair) -> Pixmap {
    crosshair_at(c, 0)
}

/// [`crosshair`] `t_ms` into its layer animations. The side covers every pose, so it
/// stays the same while the layers move.
pub fn crosshair_at(c: &Crosshair, t_ms: u64) -> Pixmap {
    let c = &c.scaled();
    let ext = c.extent();
    let c = &c.at(t_ms);
    let side = (2 * ext + 1) as u32;
    let mut pm = Pixmap::new(side, side).expect("extent is clamped");
    let (cx, cy) = (ext + c.offset_x, ext + c.offset_y);
    draw_image(&mut pm, c, cx, cy);
    draw(&mut pm, c, cx, cy);
    draw_layers(&mut pm, c, cx, cy);
    // Opacity on the finished layer, so outline and fill do not show through each other.
    if c.opacity < 1.0 {
        // A table: the texture can hold millions of bytes, and this runs for every frame.
        let faded: [u8; 256] = std::array::from_fn(|v| (v as f32 * c.opacity).round() as u8);
        for b in pm.data_mut() {
            *b = faded[*b as usize];
        }
    }
    pm
}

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
    let room = |half: i32, w: i32| (half - z.margin as i32 - w).max(0);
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
        self.zoom.map_or(1.0, |z| z.factor)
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

/// The sonar arcs around the middle pixel of an odd-sided pixmap: arc `i` points
/// `i * 45` degrees clockwise from up, with opacity `alphas[i]` (see `sonar::Arcs`).
pub fn sonar(alphas: &[f32; 8], s: &Sonar) -> Pixmap {
    let (r, w) = (s.radius as f32, s.size as f32);
    let half = (r + w).ceil() as u32 + 2;
    let mut pm = Pixmap::new(2 * half + 1, 2 * half + 1).expect("sonar size is clamped");
    let mid = half as f32 + 0.5;
    let [cr, cg, cb, ca] = s.color;
    for (i, &a) in alphas.iter().enumerate().filter(|(_, a)| **a > 0.0) {
        // 40 of the 45 degrees, so neighbouring arcs stay apart.
        let mut pb = PathBuilder::new();
        for k in 0..=16 {
            let deg = (i as f32 * 45.0 - 20.0 + 2.5 * k as f32).to_radians();
            let (x, y) = (mid + r * deg.sin(), mid - r * deg.cos());
            if k == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        let Some(path) = pb.finish() else { continue };
        let fade = |v: u8| (v as f32 * a).round() as u8;
        // A dark halo keeps the arc visible on any background, as with the lens outlines.
        pm.stroke_path(&path, &paint([0, 0, 0, fade(150)]), &Stroke { width: w + 2.0, ..Stroke::default() }, Transform::identity(), None);
        pm.stroke_path(&path, &paint([cr, cg, cb, fade(ca)]), &Stroke { width: w, ..Stroke::default() }, Transform::identity(), None);
    }
    pm
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn px(pm: &Pixmap, x: i32, y: i32) -> [u8; 4] {
        let i = ((y * pm.width() as i32 + x) * 4) as usize;
        pm.data()[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn crosshair_center_and_arms() {
        let mut c = Crosshair::default();
        c.lines.outline.enabled = false;
        c.lines.thickness = 1; // odd: centered on the middle pixel, like the 1 px dot
        c.dot.enabled = true;
        c.dot.size = 1;
        c.dot.color = [255, 0, 0, 255];
        let pm = crosshair(&c);
        let m = pm.width() as i32 / 2;
        assert_eq!(px(&pm, m, m), [255, 0, 0, 255], "dot sits on the middle pixel");
        // Lines: gap 4 after the middle pixel, length 8.
        assert_eq!(px(&pm, m + 4 + 3, m), [0, 255, 0, 255], "right arm is solid");
        assert_eq!(px(&pm, m + 2, m)[3], 0, "gap is empty");
    }

    /// Alpha-weighted center of the pixels matching `pick`, in pixmap coordinates.
    fn centroid(pm: &Pixmap, pick: impl Fn([u8; 4]) -> bool) -> (f32, f32) {
        let (mut sx, mut sy, mut sw) = (0.0, 0.0, 0.0);
        for y in 0..pm.height() as i32 {
            for x in 0..pm.width() as i32 {
                let p = px(pm, x, y);
                if p[3] > 0 && pick(p) {
                    let w = p[3] as f32;
                    (sx, sy, sw) = (sx + (x as f32 + 0.5) * w, sy + (y as f32 + 0.5) * w, sw + w);
                }
            }
        }
        (sx / sw, sy / sw)
    }

    #[test]
    fn all_parts_share_one_center() {
        // Lines of even thickness, an even circle dot and a ring: the reported case.
        let mut c = Crosshair::default();
        c.lines = crate::config::Lines { thickness: 2, gap: 20, length: 8, outline: Outline { enabled: false, ..Outline::default() }, ..Default::default() };
        c.dot = crate::config::Dot { enabled: true, size: 8, shape: DotShape::Circle, color: [255, 0, 226, 255], ..Default::default() };
        c.dot.outline.enabled = false;
        c.ring = crate::config::Ring { enabled: true, radius: 5, thickness: 1, color: [0, 0, 255, 255], ..Default::default() };
        let pm = crosshair(&c);
        let corner = (pm.width() / 2) as f32; // left/top edge of the middle pixel
        // Anti-aliasing leaves a few hundredths; the bug was half a pixel.
        let near = |(x, y): (f32, f32), at: f32| (x - at).abs() < 0.05 && (y - at).abs() < 0.05;
        assert!(near(centroid(&pm, |p| p[1] == 255 && p[0] == 0), corner), "lines");
        assert!(near(centroid(&pm, |p| p[0] > 0 && p[1] == 0), corner), "dot");
        let r = centroid(&pm, |p| p[2] > 0 && p[0] == 0 && p[1] == 0);
        assert!(near(r, corner), "ring {r:?} vs {corner}");

        // Odd lines with an even square dot: the dot follows the lines' pixel center.
        c.lines.thickness = 1;
        c.dot.shape = DotShape::Square;
        c.ring.enabled = false;
        let pm = crosshair(&c);
        let middle = (pm.width() / 2) as f32 + 0.5; // center of the middle pixel
        let d = centroid(&pm, |p| p[0] > 0 && p[1] == 0);
        assert!(near(d, middle), "dot follows the lines: {d:?} vs {middle}");
        assert!(near(centroid(&pm, |p| p[1] == 255 && p[0] == 0), middle), "lines");
    }

    #[test]
    fn image_layer_is_centered_and_scaled() {
        let mut red = Pixmap::new(3, 3).unwrap();
        red.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        let mut c = Crosshair::default();
        c.lines.enabled = false;
        c.image = crate::config::ImageLayer::from_png(&red.encode_png().unwrap()).unwrap();
        c.image.scale = 2.0;
        c.sanitize();
        let pm = crosshair(&c);
        let m = pm.width() as i32 / 2;
        assert_eq!(px(&pm, m, m), [255, 0, 0, 255]);
        assert_eq!(px(&pm, m + 2, m), [255, 0, 0, 255], "3 px at 2x reaches 3 px out");
        assert_eq!(px(&pm, m + 4, m)[3], 0);
    }

    #[test]
    fn scale_two_doubles_the_drawn_extent() {
        // Drawn pixels from the center (a pixel corner: even lines) to the right edge, middle row.
        let reach = |c: &Crosshair| {
            let pm = crosshair(c);
            let m = pm.width() as i32 / 2;
            (m..pm.width() as i32).rev().find(|&x| px(&pm, x, m)[3] > 0).unwrap() + 1 - m
        };
        let c = Crosshair::default();
        let big = Crosshair { scale: 2.0, ..c.clone() };
        assert_eq!(reach(&big), 2 * reach(&c));
        assert_eq!(crosshair(&big).width() % 2, 1, "odd side keeps the middle pixel");
    }

    /// A crosshair with only `layers`.
    fn only(layers: Vec<crate::config::Layer>) -> Crosshair {
        Crosshair { lines: crate::config::Lines { enabled: false, ..Default::default() }, layers, ..Crosshair::default() }
    }

    #[test]
    fn a_layer_sits_at_its_offset_with_its_own_opacity() {
        use crate::config::Layer;
        let off = Outline { enabled: false, ..Outline::default() };
        let red = Layer { shape: Shape::Rect { width: 3, height: 1 }, color: [255, 0, 0, 255], outline: off, offset_x: 5, offset_y: -4, ..Layer::default() };
        let pm = crosshair(&only(vec![red.clone()]));
        let m = pm.width() as i32 / 2;
        for x in m + 4..=m + 6 {
            assert_eq!(px(&pm, x, m - 4), [255, 0, 0, 255], "odd width: centered on the pixel 5 right, 4 up");
        }
        for (x, y) in [(m + 3, m - 4), (m + 7, m - 4), (m + 5, m - 3), (m + 5, m - 5), (m, m)] {
            assert_eq!(px(&pm, x, y)[3], 0, "nothing at {x},{y}");
        }
        let faint = crosshair(&only(vec![Layer { opacity: 0.5, ..red }]));
        assert_eq!(px(&faint, m + 5, m - 4), [128, 0, 0, 128]);
    }

    #[test]
    fn layers_turn_and_scale_with_the_crosshair() {
        use crate::config::Layer;
        let off = Outline { enabled: false, ..Outline::default() };
        // 1 px square 10 right; turned 90 degrees clockwise at 2x it is 2 px wide, 20 below.
        let dot = Layer { shape: Shape::Rect { width: 1, height: 1 }, color: [255, 0, 0, 255], outline: off, offset_x: 10, ..Layer::default() };
        let pm = crosshair(&Crosshair { rotation: 90.0, scale: 2.0, ..only(vec![dot]) });
        let m = pm.width() as i32 / 2;
        // Even size: centered on the pixel corner, so it covers m - 1 and m.
        for (x, y) in [(m - 1, m + 19), (m, m + 19), (m - 1, m + 20), (m, m + 20)] {
            assert!(px(&pm, x, y)[3] > 250, "drawn at {x},{y}: {:?}", px(&pm, x, y));
        }
        assert_eq!(px(&pm, m + 20, m)[3], 0, "not where it was unturned");
        assert_eq!(px(&pm, m + 1, m + 20)[3], 0);

        // A layer at the offset and size limits is not cut off at 2x.
        let cross = Layer { shape: Shape::Cross { length: 100, thickness: 2, gap: 100 }, outline: Outline { thickness: 1, ..off }, offset_x: 150, ..Layer::default() };
        let mut c = Crosshair { scale: 2.0, ..only(vec![Layer { outline: Outline { enabled: true, ..cross.outline }, ..cross }]) };
        c.sanitize();
        assert_eq!(c.scale, 2.0);
        let pm = crosshair(&c);
        let m = pm.width() as i32 / 2;
        let last = (m..pm.width() as i32).rev().find(|&x| px(&pm, x, m)[3] > 0).unwrap();
        // Offset 300, arm end 400, outline 2: the last pixel is 701 past the middle one.
        assert_eq!(last - m, 701);
        assert!(last < pm.width() as i32 - 1, "room to spare");
    }

    #[test]
    fn pixel_art_draws_each_cell_as_a_sharp_square() {
        use crate::config::{Layer, PixelArt};
        let (red, green, blue, clear) = ([255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [0, 0, 0, 0]);
        let art = |width, height, pixel, cells: &[[u8; 4]]| {
            let mut a = PixelArt { width, height, pixel, ..PixelArt::default() };
            a.set_rgba(&cells.concat());
            Layer { shape: Shape::Pixels(a), ..Layer::default() }
        };
        // Even: 2 x 2 cells of 2 px, centered on the pixel corner.
        let pm = crosshair(&only(vec![art(2, 2, 2, &[red, green, blue, clear])]));
        let m = pm.width() as i32 / 2;
        for (dx, dy, want) in [(-2, -2, red), (-1, -1, red), (0, -2, green), (1, -1, green), (-2, 0, blue), (-1, 1, blue), (0, 0, clear), (1, 1, clear)] {
            assert_eq!(px(&pm, m + dx, m + dy), want, "at {dx},{dy}");
        }
        for (dx, dy) in [(2, 0), (-3, -2), (0, -3), (-1, 2)] {
            assert_eq!(px(&pm, m + dx, m + dy)[3], 0, "outside at {dx},{dy}");
        }
        // Odd: 3 x 1 cells of 1 px, centered on the middle pixel; half alpha premultiplied.
        let pm = crosshair(&only(vec![art(3, 1, 1, &[red, [255, 255, 255, 128], blue])]));
        let m = pm.width() as i32 / 2;
        assert_eq!([px(&pm, m - 1, m), px(&pm, m, m), px(&pm, m + 1, m)], [red, [128, 128, 128, 128], blue]);
        assert_eq!((px(&pm, m - 2, m)[3], px(&pm, m + 2, m)[3], px(&pm, m, m - 1)[3]), (0, 0, 0));
    }

    #[test]
    fn slow_animation_frames_wait_longer() {
        assert_eq!(animation_gap(Duration::from_millis(1)), ANIMATION_FRAME, "at most about 30 a second");
        assert_eq!(animation_gap(Duration::from_millis(100)), Duration::from_millis(400));
    }

    /// Frame times of the largest crosshairs that still play, and a typical one; run once
    /// in release: `cargo test --release animation_frame_times -- --ignored --nocapture`
    #[test]
    #[ignore = "timing, run in release"]
    fn animation_frame_times() {
        use crate::config::{Animation, ImageLayer, Keyframe, Layer, MAX_FRAME_PIXELS, PixelArt};
        let key = |at_ms, rotation| Keyframe { at_ms, offset_x: 150, offset_y: -150, rotation, scale: 2.0, opacity: 0.7 };
        let spin = Animation { length_ms: 1000, ease: true, keyframes: vec![key(0, 0.0), key(500, 45.0)] };
        let mut noise = Pixmap::new(256, 256).unwrap();
        for (i, b) in noise.data_mut().iter_mut().enumerate() {
            *b = (i * 7919 % 251) as u8 | 3;
        }
        let image = ImageLayer::from_png(&noise.encode_png().unwrap()).unwrap();
        let cells = PixelArt { width: 32, height: 32, pixel: 8, ..PixelArt::default() };
        let shapes = [
            Shape::Cross { length: 100, thickness: 50, gap: 100 },
            Shape::Ring { radius: 100, thickness: 50 },
            Shape::Rect { width: 200, height: 200 },
            Shape::Pixels(cells),
            Shape::Dot { size: 6 },
        ];
        let mut worst = Duration::ZERO;
        for shape in shapes {
            for count in [1, 16] {
                let l = Layer { shape: shape.clone(), offset_x: 150, offset_y: 150, rotation: 10.0, opacity: 0.8, animation: Some(spin.clone()), ..Layer::default() };
                let mut c = Crosshair { rotation: 7.0, opacity: 0.6, image: ImageLayer { scale: 4.0, ..image.clone() }, layers: vec![l; count], ..Crosshair::default() };
                (c.lines.length, c.lines.gap, c.lines.thickness) = (200, 200, 50);
                // Shrunk, then thinned out, until it plays: about the largest of its kind that does.
                while !c.animated() && !c.layers.is_empty() {
                    for s in (10..=60).rev() {
                        c.scale = s as f32 / 20.0;
                        c.image.scale = (s as f32 / 15.0).min(4.0);
                        c.sanitize();
                        if c.animated() {
                            break;
                        }
                    }
                    if !c.animated() {
                        c.layers.pop();
                    }
                }
                let started = std::time::Instant::now();
                let side = (0..5).map(|i| crosshair_at(&c, i * 100).width()).max().unwrap();
                let frame = started.elapsed() / 5;
                println!("{count} x {} ({} shown): {frame:?} per frame, side {side}, {} px, plays {}", shape.kind_name(), c.layers.len(), c.frame_pixels(), c.animated());
                if c.animated() {
                    worst = worst.max(frame);
                }
            }
        }
        let typical = Crosshair { image, layers: vec![Layer { shape: Shape::Dot { size: 6 }, offset_x: 20, animation: Some(Animation::default()), ..Layer::default() }], ..Crosshair::default() };
        let started = std::time::Instant::now();
        (0..20).for_each(|i| drop(crosshair_at(&typical, i * 50)));
        println!("typical, 256 px image: {:?} per frame, {} px; worst that plays: {worst:?}, budget {MAX_FRAME_PIXELS} px", started.elapsed() / 20, typical.frame_pixels());
    }

    #[test]
    fn an_animated_layer_moves_inside_a_fixed_size() {
        use crate::config::{Animation, Keyframe, Layer};
        let off = Outline { enabled: false, ..Outline::default() };
        let key = |at_ms, offset_x| Keyframe { at_ms, offset_x, ..Keyframe::default() };
        let animation = Animation { length_ms: 1000, ease: false, keyframes: vec![key(0, 0), key(500, 40)] };
        let dot = Layer { shape: Shape::Rect { width: 1, height: 1 }, color: [255, 0, 0, 255], outline: off, animation: Some(animation), ..Layer::default() };
        let c = Crosshair { scale: 2.0, ..only(vec![dot]) };
        let (start, half) = (crosshair_at(&c, 0), crosshair_at(&c, 250));
        assert_eq!(start.width(), half.width(), "same size in every pose");
        let m = start.width() as i32 / 2;
        assert!(px(&start, m, m)[3] > 0 && px(&start, m + 40, m)[3] == 0, "at the center at the start");
        // Half way to 40 px, at 2x: 40 px right.
        assert!(px(&half, m + 40, m)[3] > 0 && px(&half, m, m)[3] == 0);
        assert!(crosshair_at(&c, 500).width() as i32 / 2 >= 80 + 2, "the farthest pose fits");
    }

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
        cfg.invert.radius = 30;
        let (out, m, _) = run(&pipe(Some(&cfg.zoom), Some(&cfg.invert), None), None);
        assert_eq!(px(&out, m, m), [0, 0, 0, 255], "white center, inverted");
        assert_eq!(px(&out, m + 1, m), [0, 0, 0, 255], "zoom 3x spreads the center pixel");
        assert_eq!(px(&out, m + 60, m), [155, 155, 155, 255], "screen px 20 is inside the inversion, shown at 60");
        assert_eq!(px(&out, m + 120, m), [100, 100, 100, 255], "screen px 40 is outside the inversion");
        assert_eq!(px(&out, 0, 0)[3], 0, "outside both lenses stays transparent");

        // An inversion wider than the zoom lens continues 1:1 around it.
        cfg.invert.radius = 200;
        let (out, m, _) = run(&pipe(Some(&cfg.zoom), Some(&cfg.invert), None), None);
        assert_eq!(px(&out, m + 180, m), [155, 155, 155, 255]);
    }

    #[test]
    fn rectangles_cover_their_half_sizes() {
        let l = Lens { shape: LensShape::Rect, half_width: 40, half_height: 10, border: 0, ..Lens::default() };
        let (out, mx, my) = run(&pipe(None, Some(&l), None), None);
        assert_eq!((out.width(), out.height()), (2 * 42 + 1, 2 * 12 + 1));
        assert_eq!(px(&out, mx + 40, my + 10), [155, 155, 155, 255], "corner pixel is inside");
        assert_eq!(px(&out, mx + 41, my)[3], 0, "one more is outside");
        assert_eq!(px(&out, mx, my + 11)[3], 0);
    }

    #[test]
    fn sizes_stop_at_the_monitor() {
        let l = Lens { radius: 2000, ..Lens::default() };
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
        cfg.zoom = Lens { border: 0, position: crate::config::LensPosition::TopRight, margin: 20, ..cfg.zoom };
        cfg.invert.radius = 30;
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
        cfg.invert = Lens { radius: 20, border: 1, border_color: [255, 0, 0, 255], ..cfg.invert };
        let (out, m, _) = run(&pipe(Some(&cfg.zoom), Some(&cfg.invert), None), None);
        assert_eq!(px(&out, m + 151, m), [200, 200, 200, 200], "zoom border: white at 200 alpha, premultiplied");
        assert_eq!(px(&out, m + 150, m)[3], 255, "lens content up to the edge");
        // Inversion edge at 20.5 screen px is 61.5 output px inside the 3x zoom.
        assert_eq!(px(&out, m + 62, m), [255, 0, 0, 255], "inversion border, magnified position");
        assert_eq!(px(&out, m + 60, m), [155, 155, 155, 255], "inverted content");
    }

    #[test]
    fn filter_grades_only_its_area() {
        let filter = Lens { radius: 20, border: 0, ..Lens::default() };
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
    fn adaptive_color_flips_with_a_margin() {
        let white = 1.0; // a white crosshair
        assert!(!prefer_inverted(false, white, 0.2), "dark background: stay white");
        assert!(prefer_inverted(false, white, 0.9), "bright background: go black");
        assert!(prefer_inverted(true, white, 0.5), "middle gray: keep the current choice");
        assert!(!prefer_inverted(false, white, 0.5));
        assert!(!prefer_inverted(true, white, 0.2), "dark again: back to white");
    }

    #[test]
    fn adaptive_colors_take_the_opposite_hue_and_lightness_and_hold_still() {
        let sky = adaptive_tone(None, [0.5, 0.7, 1.0]);
        assert!(sky.dark, "bright sky: dark colors");
        assert!(sky.hue.is_some_and(|h| (h - 36.0).abs() < 1.0), "blue sky: orange, {:?}", sky.hue);
        let [r, g, b] = sky.fill();
        assert!(r > g && g > b && luma(sky.fill()) < 80, "dark orange fill: {:?}", sky.fill());
        assert!(luma(sky.outline()) > 150, "the outline frames it light");
        assert_eq!(adaptive_tone(Some(sky), [0.52, 0.7, 0.95]), sky, "a slightly different sky changes nothing");
        let night = adaptive_tone(Some(sky), [0.1, 0.1, 0.12]);
        assert_eq!(night, Tone { dark: false, hue: None }, "dark gray: light gray, no hue");
        assert_eq!(night.fill(), [204; 3]);
        assert_eq!(adaptive_tone(Some(night), [0.03, 0.04, 0.07]).hue, None, "a faint tint near black is gray");
        assert_eq!(adaptive_tone(Some(night), [0.05, 0.04, 0.03]).hue, None);
        assert!(!adaptive_tone(Some(night), [0.55, 0.5, 0.5]).dark, "middle gray keeps the current choice");
        let grass = adaptive_tone(Some(night), [0.1, 0.5, 0.1]);
        assert!(grass.hue.is_some_and(|h| (h - 300.0).abs() < 1.0), "green grass: magenta");
        let c = Crosshair { lines: crate::config::Lines { adaptive: true, color: [0, 255, 0, 99], ..Default::default() }, ..Crosshair::default() };
        let shown = c.with_adaptive([1, 2, 3], [4, 5, 6]);
        assert_eq!(shown.lines.color, [1, 2, 3, 99], "alpha stays");
        assert_eq!(shown.lines.outline.color, c.lines.outline.color, "a fixed outline keeps its color");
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
        let motion = Lens { radius: 20, border: 1, border_color: [255, 0, 0, 255], ..Lens::default() };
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
        c.lines.thickness = 1;
        c.dot = crate::config::Dot { enabled: true, size: 1, color: [255, 0, 0, 255], ..Default::default() };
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

    #[test]
    fn sonar_lights_only_the_arcs_given() {
        let s = Sonar { radius: 40, size: 6, color: [255, 0, 0, 255], ..Sonar::default() };
        let mut alphas = [0.0; 8];
        alphas[2] = 1.0; // right
        alphas[4] = 0.5; // behind, below
        let pm = sonar(&alphas, &s);
        let m = pm.width() as i32 / 2;
        assert_eq!(px(&pm, m + 40, m), [255, 0, 0, 255], "right arc at the radius, full color");
        let below = px(&pm, m, m + 40);
        assert!(below[0] > 100 && below[1] == 0 && below[3] < 255, "the arc below, fainter: {below:?}");
        assert_eq!(px(&pm, m - 40, m)[3], 0, "left stays clear");
        assert_eq!(px(&pm, m, m - 40)[3], 0, "ahead stays clear");
        assert_eq!(px(&pm, m, m)[3], 0, "the crosshair stays clear");
    }
}
