//! The crosshair as drawn: lines, dot, ring, image and layers; adaptive colors; the
//! pace of animated layers.

use super::*;
use crate::config::{Crosshair, DotShape, Drawn, DrawnLayer, DrawnOutline, DrawnShape};
use std::time::Duration;
use tiny_skia::{ColorU8, FilterQuality, FillRule, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform};

/// Odd widths are centered on a pixel center, even widths on a pixel corner,
/// so axis-aligned edges land on whole pixels and stay sharp.
fn parity_offset(width: u32) -> f32 {
    if width % 2 == 1 { 0.5 } else { 0.0 }
}

/// One center for every part of the crosshair, so nothing sits half a pixel off.
/// The lines pick it (they are the part where a soft edge shows most), then the dot,
/// then the image. A dot of the other parity gets soft edges instead of an off-center
/// position. Otherwise the pixel corner: the true screen center on even resolutions.
fn origin_offset(c: &Drawn) -> f32 {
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

fn outline_width(o: &DrawnOutline) -> Option<f32> {
    (o.width() > 0).then_some(o.width() as f32)
}

/// Draws `c` with its center on pixel (`cx`, `cy`), ignoring `c.offset_*` and `c.opacity`.
fn draw(pm: &mut Pixmap, c: &Drawn, cx: i32, cy: i32) {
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
fn draw_image(pm: &mut Pixmap, c: &Drawn, cx: i32, cy: i32) {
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
fn draw_layers(pm: &mut Pixmap, c: &Drawn, cx: i32, cy: i32) {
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
fn layer(l: &DrawnLayer, turn: f32) -> Pixmap {
    let rotation = (l.rotation + turn).rem_euclid(360.0);
    if let Some(part) = l.part() {
        return drawn_at(&Drawn { rotation, ..part }, 0);
    }
    let ext = (l.shape_reach() as f32 * 1.42).ceil() as i32 + 2;
    let mut pm = Pixmap::new(2 * ext as u32 + 1, 2 * ext as u32 + 1).expect("layer sizes are clamped");
    // Each side parity-centered, so the edges stay sharp unturned.
    let at = |w: u32, h: u32| Transform::from_rotate(rotation).post_translate(ext as f32 + parity_offset(w), ext as f32 + parity_offset(h));
    match &l.shape {
        DrawnShape::Rect { width, height } => {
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
        DrawnShape::Pixels { art, pixel } => {
            // One pixel per cell, scaled up with nearest: every cell stays a sharp square.
            let (w, h) = (art.width.get(), art.height.get());
            let mut cells = Pixmap::new(w, h).expect("grid is clamped");
            for (px, c) in cells.pixels_mut().iter_mut().zip(art.rgba().as_chunks::<4>().0) {
                *px = ColorU8::from_rgba(c[0], c[1], c[2], c[3]).premultiply();
            }
            let p = *pixel as f32;
            let t = Transform::from_translate(-(w as f32) / 2.0, -(h as f32) / 2.0).post_scale(p, p).post_concat(at(w * pixel, h * pixel));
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

/// [`crosshair_at`] with animated layers in their pose at the loop start.
#[cfg(test)]
pub fn crosshair(c: &Crosshair) -> Pixmap {
    crosshair_at(c, 0)
}

/// Square pixmap of odd side `2 * extent + 1` of `c` at its scale, `t_ms` into its layer
/// animations; the screen center maps to its middle pixel. The side covers every pose,
/// so it stays the same while the layers move.
pub fn crosshair_at(c: &Crosshair, t_ms: u64) -> Pixmap {
    drawn_at(&c.scaled(), t_ms)
}

/// [`crosshair_at`] of a crosshair already drawn (see [`Crosshair::scaled`]).
pub fn drawn_at(c: &Drawn, t_ms: u64) -> Pixmap {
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


#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{GridSide, ImageScale, Outline, Scale, Shape};

    #[test]
    fn crosshair_center_and_arms() {
        let mut c = Crosshair::default();
        c.lines.outline.enabled = false;
        c.lines.thickness = 1.into(); // odd: centered on the middle pixel, like the 1 px dot
        c.dot.enabled = true;
        c.dot.size = 1.into();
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
        c.lines = crate::config::Lines { thickness: 2.into(), gap: 20.into(), length: 8.into(), outline: Outline { enabled: false, ..Outline::default() }, ..Default::default() };
        c.dot = crate::config::Dot { enabled: true, size: 8.into(), shape: DotShape::Circle, color: [255, 0, 226, 255], ..Default::default() };
        c.dot.outline.enabled = false;
        c.ring = crate::config::Ring { enabled: true, radius: 5.into(), thickness: 1.into(), color: [0, 0, 255, 255], ..Default::default() };
        let pm = crosshair(&c);
        let corner = (pm.width() / 2) as f32; // left/top edge of the middle pixel
        // Anti-aliasing leaves a few hundredths; the bug was half a pixel.
        let near = |(x, y): (f32, f32), at: f32| (x - at).abs() < 0.05 && (y - at).abs() < 0.05;
        assert!(near(centroid(&pm, |p| p[1] == 255 && p[0] == 0), corner), "lines");
        assert!(near(centroid(&pm, |p| p[0] > 0 && p[1] == 0), corner), "dot");
        let r = centroid(&pm, |p| p[2] > 0 && p[0] == 0 && p[1] == 0);
        assert!(near(r, corner), "ring {r:?} vs {corner}");

        // Odd lines with an even square dot: the dot follows the lines' pixel center.
        c.lines.thickness = 1.into();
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
        c.image.scale = ImageScale::new(2.0);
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
        let big = Crosshair { scale: Scale::new(2.0), ..c.clone() };
        assert_eq!(reach(&big), 2 * reach(&c));
        assert_eq!(crosshair(&big).width() % 2, 1, "odd side keeps the middle pixel");
    }

    /// A crosshair with only `layers`.
    fn only(layers: Vec<crate::config::Layer>) -> Crosshair {
        Crosshair { lines: crate::config::Lines { enabled: false, ..Default::default() }, layers: layers.into(), ..Crosshair::default() }
    }

    #[test]
    fn a_layer_sits_at_its_offset_with_its_own_opacity() {
        use crate::config::Layer;
        let off = Outline { enabled: false, ..Outline::default() };
        let red = Layer { shape: Shape::Rect { width: 3.into(), height: 1.into() }, color: [255, 0, 0, 255], outline: off, offset_x: 5, offset_y: -4, ..Layer::default() };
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
        let dot = Layer { shape: Shape::Rect { width: 1.into(), height: 1.into() }, color: [255, 0, 0, 255], outline: off, offset_x: 10, ..Layer::default() };
        let pm = crosshair(&Crosshair { rotation: 90.0, scale: Scale::new(2.0), ..only(vec![dot]) });
        let m = pm.width() as i32 / 2;
        // Even size: centered on the pixel corner, so it covers m - 1 and m.
        for (x, y) in [(m - 1, m + 19), (m, m + 19), (m - 1, m + 20), (m, m + 20)] {
            assert!(px(&pm, x, y)[3] > 250, "drawn at {x},{y}: {:?}", px(&pm, x, y));
        }
        assert_eq!(px(&pm, m + 20, m)[3], 0, "not where it was unturned");
        assert_eq!(px(&pm, m + 1, m + 20)[3], 0);

        // A layer at the offset and size limits is not cut off at 2x.
        let cross = Layer { shape: Shape::Cross { length: 100.into(), thickness: 2.into(), gap: 100.into() }, outline: Outline { thickness: 1.into(), ..off }, offset_x: 150, ..Layer::default() };
        let mut c = Crosshair { scale: Scale::new(2.0), ..only(vec![Layer { outline: Outline { enabled: true, ..cross.outline }, ..cross }]) };
        c.sanitize();
        assert_eq!(c.scale.get(), 2.0);
        let pm = crosshair(&c);
        let m = pm.width() as i32 / 2;
        let last = (m..pm.width() as i32).rev().find(|&x| px(&pm, x, m)[3] > 0).unwrap();
        // Offset 300, arm end 400, outline 2: the last pixel is 701 past the middle one.
        assert_eq!(last - m, 701);
        assert!(last < pm.width() as i32 - 1, "room to spare");
    }

    #[test]
    fn pixel_art_draws_each_cell_as_a_sharp_square() {
        use crate::config::{Layer, PixelArt, PixelSize};
        let (red, green, blue, clear) = ([255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [0, 0, 0, 0]);
        let art = |width, height, pixel, cells: &[[u8; 4]]| {
            let mut a = PixelArt { width: GridSide::new(width), height: GridSide::new(height), pixel: PixelSize::new(pixel), ..PixelArt::default() };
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
        let spin = Animation { length_ms: 1000, ease: true, keyframes: vec![key(0, 0.0), key(500, 45.0)].into() };
        let mut noise = Pixmap::new(256, 256).unwrap();
        for (i, b) in noise.data_mut().iter_mut().enumerate() {
            *b = (i * 7919 % 251) as u8 | 3;
        }
        let image = ImageLayer::from_png(&noise.encode_png().unwrap()).unwrap();
        let cells = PixelArt { width: GridSide::new(32), height: GridSide::new(32), pixel: 8.into(), ..PixelArt::default() };
        let shapes = [
            Shape::Cross { length: 100.into(), thickness: 50.into(), gap: 100.into() },
            Shape::Ring { radius: 100.into(), thickness: 50.into() },
            Shape::Rect { width: 200.into(), height: 200.into() },
            Shape::Pixels(cells),
            Shape::Dot { size: 6.into() },
        ];
        let mut worst = Duration::ZERO;
        for shape in shapes {
            for count in [1, 16] {
                let l = Layer { shape: shape.clone(), offset_x: 150, offset_y: 150, rotation: 10.0, opacity: 0.8, animation: Some(spin.clone()), ..Layer::default() };
                let mut c = Crosshair { rotation: 7.0, opacity: 0.6, image: ImageLayer { scale: ImageScale::new(4.0), ..image.clone() }, layers: vec![l; count].into(), ..Crosshair::default() };
                (c.lines.length, c.lines.gap, c.lines.thickness) = (200.into(), 200.into(), 50.into());
                // Shrunk, then thinned out, until it plays: about the largest of its kind that does.
                while !c.animated() && !c.layers.is_empty() {
                    for s in (10..=60).rev() {
                        c.scale = Scale::new(s as f32 / 20.0);
                        c.image.scale = ImageScale::new((s as f32 / 15.0).min(4.0));
                        c.sanitize();
                        if c.animated() {
                            break;
                        }
                    }
                    if !c.animated() {
                        c.layers.remove(c.layers.len() - 1);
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
        let typical = Crosshair { image, layers: vec![Layer { shape: Shape::Dot { size: 6.into() }, offset_x: 20, animation: Some(Animation::default()), ..Layer::default() }].into(), ..Crosshair::default() };
        let started = std::time::Instant::now();
        (0..20).for_each(|i| drop(crosshair_at(&typical, i * 50)));
        println!("typical, 256 px image: {:?} per frame, {} px; worst that plays: {worst:?}, budget {MAX_FRAME_PIXELS} px", started.elapsed() / 20, typical.frame_pixels());
    }

    /// FNV-1a of the pixels, so any change in what is drawn shows.
    fn fnv(pm: &Pixmap) -> u64 {
        pm.data().iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
    }

    #[test]
    fn drawn_pixels_stay_as_they_were() {
        use crate::config::{Animation, ImageLayer, Keyframe, Layer, PixelArt};
        let mut noise = Pixmap::new(31, 17).unwrap();
        for (i, b) in noise.data_mut().iter_mut().enumerate() {
            *b = (i * 7919 % 251) as u8 | 3;
        }
        let image = ImageLayer::from_png(&noise.encode_png().unwrap()).unwrap();
        let key = |at_ms, offset_x, rotation, scale| Keyframe { at_ms, offset_x, offset_y: -offset_x, rotation, scale, opacity: 0.7 };
        let spin = Animation { length_ms: 1000, ease: true, keyframes: vec![key(0, 0, 0.0, 0.1), key(500, 30, 45.0, 2.0)].into() };
        let mut art = PixelArt { width: GridSide::new(3), height: GridSide::new(2), pixel: 8.into(), ..PixelArt::default() };
        art.set_rgba(&(0..3 * 2 * 4).map(|i| (i * 41) as u8 | 1).collect::<Vec<u8>>());
        let layer = |shape, offset_x| Layer { shape, offset_x, rotation: 10.0, opacity: 0.8, animation: Some(spin.clone()), ..Layer::default() };
        let layers = |big: bool| {
            let (n, t): (u32, u32) = if big { (100, 50) } else { (7, 3) };
            vec![
                layer(Shape::Cross { length: n.into(), thickness: t.into(), gap: n.into() }, 150),
                layer(Shape::Ring { radius: 0.into(), thickness: t.into() }, -40),
                layer(Shape::Dot { size: t.into() }, 20),
                layer(Shape::Rect { width: (2 * n).into(), height: t.into() }, -150),
                layer(Shape::Pixels(art.clone()), 0),
            ]
        };
        let small = |c: &mut Crosshair| {
            (c.lines.length, c.lines.thickness, c.lines.gap) = (7.into(), 3.into(), 5.into());
            (c.dot.enabled, c.dot.size, c.ring.enabled, c.ring.radius, c.ring.thickness) = (true, 3.into(), true, 9.into(), 2.into());
            c.ring.outline.enabled = true;
            c.image = ImageLayer { scale: ImageScale::new(1.5), ..image.clone() };
            c.layers = layers(false).into();
        };
        let mut scaled = Crosshair { rotation: 12.5, offset_x: 7, offset_y: -3, scale: Scale::new(2.35), opacity: 0.9, ..Crosshair::default() };
        small(&mut scaled);
        scaled.sanitize();
        let scaled_copy = scaled.clone();
        let mut max = Crosshair { rotation: 30.0, scale: Scale::new(3.0), ..Crosshair::default() };
        (max.lines.length, max.lines.thickness, max.lines.gap, max.lines.outline.thickness) = (200.into(), 50.into(), 200.into(), 50.into());
        (max.dot.enabled, max.dot.size, max.dot.shape, max.dot.outline.thickness) = (true, 50.into(), DotShape::Circle, 50.into());
        (max.ring.enabled, max.ring.radius, max.ring.thickness, max.ring.outline.thickness) = (true, 200.into(), 50.into(), 50.into());
        max.image = ImageLayer { scale: ImageScale::new(4.0), ..image.clone() };
        max.layers = layers(true).into();
        max.layers.iter_mut().for_each(|l| l.outline.thickness = 50.into());
        // Half size, a pose at a tenth: the sizes that stay at least 1 and those that may be 0.
        let mut tiny = Crosshair { scale: Scale::new(0.5), ..Crosshair::default() };
        small(&mut tiny);
        let mut drawn = vec![];
        for mut c in [Crosshair::default(), scaled, max, tiny] {
            c.sanitize();
            for t_ms in [0, 250] {
                let pm = crosshair_at(&c, t_ms);
                drawn.push((c.scale.get(), c.frame_pixels(), pm.width(), fnv(&pm)));
            }
        }
        // As the overlay draws it: scaled, then spread in screen pixels.
        let mut spread = scaled_copy.scaled();
        spread.lines.gap += 50;
        let pm = drawn_at(&spread, 250);
        drawn.push((0.0, 0, pm.width(), fnv(&pm)));
        // Recorded before the stored settings and the drawn sizes got types of their own.
        let before = [
            (1.0, 2401, 49, 7241682053991478005),
            (1.0, 2401, 49, 7241682053991478005),
            (2.35, 2226678, 1457, 11878202606088357054),
            (2.35, 2226678, 1457, 16218456596360025279),
            (1.2820513, 15140518, 2841, 13316886014262159556),
            (1.2820513, 15140518, 2841, 10347850593078322203),
            (0.5, 117830, 325, 3954429100995726946),
            (0.5, 117830, 325, 1255713149069915582),
            (0.0, 0, 1457, 9300588570801502057),
        ];
        assert_eq!(drawn, before);
    }

    #[test]
    fn an_animated_layer_moves_inside_a_fixed_size() {
        use crate::config::{Animation, Keyframe, Layer};
        let off = Outline { enabled: false, ..Outline::default() };
        let key = |at_ms, offset_x| Keyframe { at_ms, offset_x, ..Keyframe::default() };
        let animation = Animation { length_ms: 1000, ease: false, keyframes: vec![key(0, 0), key(500, 40)].into() };
        let dot = Layer { shape: Shape::Rect { width: 1.into(), height: 1.into() }, color: [255, 0, 0, 255], outline: off, animation: Some(animation), ..Layer::default() };
        let c = Crosshair { scale: Scale::new(2.0), ..only(vec![dot]) };
        let (start, half) = (crosshair_at(&c, 0), crosshair_at(&c, 250));
        assert_eq!(start.width(), half.width(), "same size in every pose");
        let m = start.width() as i32 / 2;
        assert!(px(&start, m, m)[3] > 0 && px(&start, m + 40, m)[3] == 0, "at the center at the start");
        // Half way to 40 px, at 2x: 40 px right.
        assert!(px(&half, m + 40, m)[3] > 0 && px(&half, m, m)[3] == 0);
        assert!(crosshair_at(&c, 500).width() as i32 / 2 >= 80 + 2, "the farthest pose fits");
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
}
