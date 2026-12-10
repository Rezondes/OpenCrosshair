//! CPU rendering of the crosshair and the zoom / inversion lenses.
//! Output is tiny-skia's premultiplied RGBA.

use crate::config::{Crosshair, DotShape, Lens, Outline, Rgba};
use tiny_skia::{FilterQuality, FillRule, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform};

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

fn grow(r: [f32; 4], by: f32) -> Option<Rect> {
    Rect::from_ltrb(r[0] - by, r[1] - by, r[2] + by, r[3] + by)
}

fn outline_width(o: &Outline) -> Option<f32> {
    (o.enabled && o.thickness > 0).then_some(o.thickness as f32)
}

/// Draws `c` with its center on pixel (`cx`, `cy`), ignoring `c.offset_*` and `c.opacity`.
fn draw(pm: &mut Pixmap, c: &Crosshair, cx: i32, cy: i32) {
    let at = |w: u32| {
        let o = parity_offset(w);
        Transform::from_rotate(c.rotation).post_translate(cx as f32 + o, cy as f32 + o)
    };

    // Arms as [left, top, right, bottom] relative to the center.
    let l = &c.lines;
    let (t, s, e) = (l.thickness as f32 / 2.0, l.gap as f32 + parity_offset(l.thickness), (l.gap + l.length) as f32 + parity_offset(l.thickness));
    let mut arms = vec![[s, -t, e, t], [-e, -t, -s, t], [-t, s, t, e]];
    if !l.t_style {
        arms.push([-t, -e, t, -s]);
    }
    let lines_on = l.enabled && l.length > 0;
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
        pm.stroke_path(p, &paint(ring.outline.color), &ring_stroke(ring.thickness as f32 + 2.0 * ow), at(1), None);
    }
    if lines_on && let Some(ow) = outline_width(&l.outline) {
        for r in arms.iter().filter_map(|a| grow(*a, ow)) {
            pm.fill_rect(r, &paint(l.outline.color), at(l.thickness), None);
        }
    }
    if dot.enabled
        && let Some(ow) = outline_width(&dot.outline)
        && let Some(p) = dot_path(ow)
    {
        pm.fill_path(&p, &paint(dot.outline.color), FillRule::Winding, at(dot.size), None);
    }

    if ring.enabled && let Some(p) = &ring_path {
        pm.stroke_path(p, &paint(ring.color), &ring_stroke(ring.thickness as f32), at(1), None);
    }
    if lines_on {
        for r in arms.iter().filter_map(|a| grow(*a, 0.0)) {
            pm.fill_rect(r, &paint(l.color), at(l.thickness), None);
        }
    }
    if dot.enabled && let Some(p) = dot_path(0.0) {
        pm.fill_path(&p, &paint(dot.color), FillRule::Winding, at(dot.size), None);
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
    // Odd drawn sizes center on a pixel center, like the vector parts.
    let half_px = |v: f32| if (v * s).round() as i32 % 2 == 1 { 0.5 } else { 0.0 };
    let (ox, oy) = (half_px(w), half_px(h));
    let t = Transform::from_translate(-w / 2.0, -h / 2.0).post_scale(s, s).post_rotate(c.rotation).post_translate(cx as f32 + ox, cy as f32 + oy);
    pm.draw_pixmap(0, 0, img.as_ref(), &PixmapPaint { quality, ..PixmapPaint::default() }, t, None);
}

/// Square pixmap of side `2 * c.extent() + 1`; the screen center maps to its middle pixel.
pub fn crosshair(c: &Crosshair) -> Pixmap {
    let ext = c.extent();
    let side = (2 * ext + 1) as u32;
    let mut pm = Pixmap::new(side, side).expect("extent is clamped");
    let (cx, cy) = (ext + c.offset_x, ext + c.offset_y);
    draw_image(&mut pm, c, cx, cy);
    draw(&mut pm, c, cx, cy);
    // Opacity on the finished layer, so outline and fill do not show through each other.
    if c.opacity < 1.0 {
        for b in pm.data_mut() {
            *b = (*b as f32 * c.opacity).round() as u8;
        }
    }
    pm
}

/// Draws the active lenses around the middle pixel of `out`.
/// `cap` is a BGRA screen grab of side `cap_side` with the screen center in its middle pixel.
/// Pipeline: the screen is inverted first, then zoomed, so an active inversion is
/// magnified along with the rest. `cross` (from [`crosshair`]) is magnified into the
/// zoom lens like the screen behind it.
pub fn lenses(out: &mut Pixmap, cap: &[u8], cap_side: i32, zoom: Option<&Lens>, invert: Option<&Lens>, cross: Option<&Pixmap>) {
    let side = out.width() as i32;
    let oc = side / 2;
    let cc = cap_side / 2;
    let src = |x: i32, y: i32| -> [u8; 3] {
        let (x, y) = ((cc + x).clamp(0, cap_side - 1), (cc + y).clamp(0, cap_side - 1));
        let i = ((y * cap_side + x) * 4) as usize;
        [cap[i + 2], cap[i + 1], cap[i]]
    };
    let rz2 = zoom.map_or(-1, |z| (z.radius * z.radius) as i32);
    let ri2 = invert.map_or(-1, |i| (i.radius * i.radius) as i32);
    let factor = zoom.map_or(1.0, |z| z.factor);
    let data = out.data_mut();
    for y in 0..side {
        let dy = y - oc;
        for x in 0..side {
            let dx = x - oc;
            let d2 = dx * dx + dy * dy;
            // Screen pixel shown here: magnified inside the zoom lens, 1:1 elsewhere.
            let (sx, sy) = if d2 <= rz2 {
                ((dx as f32 / factor).round() as i32, (dy as f32 / factor).round() as i32)
            } else if d2 <= ri2 {
                (dx, dy)
            } else {
                continue;
            };
            let mut rgb = src(sx, sy);
            // The inversion radius is measured on the screen, before zooming.
            if sx * sx + sy * sy <= ri2 {
                rgb = rgb.map(|v| 255 - v);
            }
            let i = ((y * side + x) * 4) as usize;
            data[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    if let (Some(z), Some(cross)) = (zoom, cross) {
        zoomed_crosshair(out, cross, z);
    }
    if let Some(z) = zoom.filter(|z| z.border > 0) {
        ring(out, z.radius as f32, z.border, z.border_color);
    }
    if let Some(i) = invert.filter(|i| i.border > 0) {
        let r = i.radius as f32;
        // Where the inverted area's edge is visible: magnified inside the zoom lens,
        // 1:1 outside it, or nowhere when it falls just beyond the zoom lens.
        let edge = match zoom {
            None => Some(r),
            Some(z) if r * z.factor <= z.radius as f32 => Some(r * z.factor),
            Some(z) if r > z.radius as f32 => Some(r),
            Some(_) => None,
        };
        if let Some(edge) = edge {
            ring(out, edge, i.border, i.border_color);
        }
    }
}

/// Ring just outside `radius` around the middle pixel.
fn ring(out: &mut Pixmap, radius: f32, width: u32, color: Rgba) {
    let c = out.width() as f32 / 2.0;
    if let Some(p) = PathBuilder::from_circle(c, c, radius + width as f32 / 2.0) {
        out.stroke_path(&p, &paint(color), &Stroke { width: width as f32, ..Stroke::default() }, Transform::identity(), None);
    }
}

/// Colors of the on-screen radius preview, shared with the settings window.
pub const ZOOM_PREVIEW: Rgba = [0, 200, 255, 255];
pub const INVERT_PREVIEW: Rgba = [255, 80, 200, 255];

/// Both lens radii as colored rings, for sizing them in the settings window.
pub fn lens_outlines(zoom: &Lens, invert: &Lens) -> Pixmap {
    let r = zoom.radius.max(invert.radius) as i32 + 4;
    let side = (2 * r + 1) as u32;
    let mut pm = Pixmap::new(side, side).expect("radius is clamped");
    for (lens, color) in [(zoom, ZOOM_PREVIEW), (invert, INVERT_PREVIEW)] {
        // Dark halo under the color keeps the ring visible on any background.
        ring(&mut pm, lens.radius as f32 - 1.0, 4, [0, 0, 0, 150]);
        ring(&mut pm, lens.radius as f32, 2, color);
    }
    pm
}

/// Scales `cross` by the zoom factor around the lens center, clipped to the lens.
/// Its middle pixel lands where the zoomed screen center does, so both line up.
fn zoomed_crosshair(out: &mut Pixmap, cross: &Pixmap, zoom: &Lens) {
    let c = out.width() as f32 / 2.0; // middle pixel's center, side is odd
    let mut clip = Mask::new(out.width(), out.height()).expect("lens side > 0");
    if let Some(circle) = PathBuilder::from_circle(c, c, zoom.radius as f32 + 0.5) {
        clip.fill_path(&circle, FillRule::Winding, true, Transform::identity());
    }
    let half = cross.width() as f32 / 2.0;
    let t = Transform::from_translate(-half, -half).post_scale(zoom.factor, zoom.factor).post_translate(c, c);
    // Nearest keeps magnified pixels blocky, matching the zoomed screen.
    let paint = PixmapPaint { quality: FilterQuality::Nearest, ..PixmapPaint::default() };
    out.draw_pixmap(0, 0, cross.as_ref(), &paint, t, Some(&clip));
}

/// Screen pixels the lenses need around the center: (capture side, output side).
pub fn lens_sizes(zoom: Option<&Lens>, invert: Option<&Lens>) -> (i32, i32) {
    let need_src = zoom.map_or(0, |z| (z.radius as f32 / z.factor).ceil() as i32 + 1).max(invert.map_or(0, |i| i.radius as i32));
    let need_out = [zoom, invert].into_iter().flatten().map(|l| (l.radius + l.border) as i32 + 2).max().unwrap_or(0);
    (2 * need_src + 1, 2 * need_out + 1)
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
        c.dot.enabled = true;
        c.dot.size = 1;
        c.dot.color = [255, 0, 0, 255];
        let pm = crosshair(&c);
        let m = pm.width() as i32 / 2;
        assert_eq!(px(&pm, m, m), [255, 0, 0, 255], "dot sits on the middle pixel");
        // Default lines: gap 4, length 8, thickness 2 (even, so on pixel corner).
        assert_eq!(px(&pm, m + 4 + 3, m), [0, 255, 0, 255], "right arm is solid");
        assert_eq!(px(&pm, m + 2, m)[3], 0, "gap is empty");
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
    fn invert_then_zoom() {
        let mut cfg = Config::default(); // zoom 3x, radius 150
        cfg.invert.radius = 30;
        let (cs, os) = lens_sizes(Some(&cfg.zoom), Some(&cfg.invert));
        // Capture: everything gray, the center pixel white.
        let mut cap = vec![100u8; (cs * cs * 4) as usize];
        let ci = ((cs / 2 * cs + cs / 2) * 4) as usize;
        cap[ci..ci + 3].copy_from_slice(&[255, 255, 255]);
        let mut out = Pixmap::new(os as u32, os as u32).unwrap();
        lenses(&mut out, &cap, cs, Some(&cfg.zoom), Some(&cfg.invert), None);
        let m = os / 2;
        assert_eq!(px(&out, m, m), [0, 0, 0, 255], "white center, inverted");
        assert_eq!(px(&out, m + 1, m), [0, 0, 0, 255], "zoom 3x spreads the center pixel");
        assert_eq!(px(&out, m + 60, m), [155, 155, 155, 255], "screen px 20 is inside the inversion, shown at 60");
        assert_eq!(px(&out, m + 120, m), [100, 100, 100, 255], "screen px 40 is outside the inversion");
        assert_eq!(px(&out, 0, 0)[3], 0, "outside both lenses stays transparent");

        // An inversion wider than the zoom lens continues 1:1 around it.
        cfg.invert.radius = 200;
        let (cs, os) = lens_sizes(Some(&cfg.zoom), Some(&cfg.invert));
        let cap = vec![100u8; (cs * cs * 4) as usize];
        let mut out = Pixmap::new(os as u32, os as u32).unwrap();
        lenses(&mut out, &cap, cs, Some(&cfg.zoom), Some(&cfg.invert), None);
        let m = os / 2;
        assert_eq!(px(&out, m + 180, m), [155, 155, 155, 255]);
    }

    #[test]
    fn outlines_mark_both_radii() {
        let cfg = Config::default(); // zoom radius 150, invert radius 100
        let pm = lens_outlines(&cfg.zoom, &cfg.invert);
        let m = pm.width() as i32 / 2;
        assert_eq!(px(&pm, m + 151, m)[..3], ZOOM_PREVIEW[..3]);
        assert_eq!(px(&pm, m + 101, m)[..3], INVERT_PREVIEW[..3]);
        assert_eq!(px(&pm, m, m)[3], 0, "inside stays clear");
    }

    #[test]
    fn crosshair_is_zoomed_with_the_lens() {
        let cfg = Config::default(); // zoom 3x, radius 150
        let mut c = Crosshair::default();
        c.lines.outline.enabled = false;
        c.dot = crate::config::Dot { enabled: true, size: 1, color: [255, 0, 0, 255], ..Default::default() };
        c.dot.outline.enabled = false;
        let cross = crosshair(&c);
        let (cs, os) = lens_sizes(Some(&cfg.zoom), None);
        let cap = vec![100u8; (cs * cs * 4) as usize];
        let mut out = Pixmap::new(os as u32, os as u32).unwrap();
        lenses(&mut out, &cap, cs, Some(&cfg.zoom), None, Some(&cross));
        let m = os / 2;
        for d in -1..=1 {
            assert_eq!(px(&out, m + d, m), [255, 0, 0, 255], "1 px dot becomes a 3x3 block, centered");
        }
        assert_eq!(px(&out, m + 2, m), [100, 100, 100, 255], "background next to the block");
        // Right arm: gap 4 + length 8 at 3x covers about 11..35 px out, thickness 2 at 3x covers 6 rows.
        assert_eq!(px(&out, m + 20, m), [0, 255, 0, 255], "arm is magnified");
        assert_eq!(px(&out, m + 37, m), [100, 100, 100, 255], "arm ends at 3x its length");
    }
}
