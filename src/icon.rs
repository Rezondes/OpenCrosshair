//! The app icon, drawn in code. Shared with build.rs, which embeds it in the exe,
//! so this file only depends on tiny-skia.

use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

const GREEN: (u8, u8, u8) = (0x4B, 0xE3, 0x8A); // theme ACCENT
const TILE: (u8, u8, u8) = (0x16, 0x1A, 0x1E); // theme SURFACE
const SHADE: (u8, u8, u8) = (0x08, 0x0A, 0x0C);

/// Straight (not premultiplied) RGBA of the app icon: the reticle on a dark tile.
pub fn rgba(size: u32) -> Vec<u8> {
    draw(size, true).take_demultiplied()
}

/// The reticle alone, for places that already sit on a dark surface (the title bar).
#[allow(dead_code)] // the app uses it, build.rs does not
pub fn mark_rgba(size: u32) -> Vec<u8> {
    draw(size, false).take_demultiplied()
}

fn paint((r, g, b): (u8, u8, u8)) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, 255);
    p.anti_alias = true;
    p
}

/// Designed on a 32 px grid: a ring, four ticks that cross it with a gap at the
/// centre, and a centre dot. A ring reads as a reticle; a bare "+" reads as "add".
fn draw(size: u32, tile: bool) -> Pixmap {
    let mut pm = Pixmap::new(size, size).expect("icon size > 0");
    let s = size as f32 / 32.0;
    let t = Transform::from_scale(s, s);
    if tile {
        let mut pb = PathBuilder::new();
        let (x, y, w, h, r) = (1.0, 1.0, 30.0, 30.0, 7.0);
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.quad_to(x + w, y, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.quad_to(x + w, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.quad_to(x, y + h, x, y + h - r);
        pb.line_to(x, y + r);
        pb.quad_to(x, y, x + r, y);
        pb.close();
        pm.fill_path(&pb.finish().unwrap(), &paint(TILE), FillRule::Winding, t, None);
    }
    // Without the tile the mark runs to the edge, so it reads at title bar size.
    let (ring, tick_in, tick_out, width) = if tile { (8.5, 4.5, 13.5, 2.2) } else { (10.0, 5.0, 15.5, 2.6) };
    let ticks = [
        [16.0 - width / 2.0, 16.0 - tick_out, 16.0 + width / 2.0, 16.0 - tick_in],
        [16.0 - width / 2.0, 16.0 + tick_in, 16.0 + width / 2.0, 16.0 + tick_out],
        [16.0 - tick_out, 16.0 - width / 2.0, 16.0 - tick_in, 16.0 + width / 2.0],
        [16.0 + tick_in, 16.0 - width / 2.0, 16.0 + tick_out, 16.0 + width / 2.0],
    ];
    let circle = PathBuilder::from_circle(16.0, 16.0, ring).unwrap();
    // Dark halo first on the tile, so the green stays crisp at 16 px.
    let layers: &[(f32, (u8, u8, u8))] = if tile { &[(1.4, SHADE), (0.0, GREEN)] } else { &[(0.0, GREEN)] };
    for &(grow, color) in layers {
        pm.stroke_path(&circle, &paint(color), &Stroke { width: width + 2.0 * grow, ..Stroke::default() }, t, None);
        for a in ticks {
            let r = Rect::from_ltrb(a[0] - grow, a[1] - grow, a[2] + grow, a[3] + grow).unwrap();
            pm.fill_rect(r, &paint(color), t, None);
        }
    }
    let dot = PathBuilder::from_circle(16.0, 16.0, if tile { 1.7 } else { 2.0 }).unwrap();
    pm.fill_path(&dot, &paint(GREEN), FillRule::Winding, t, None);
    pm
}

/// A .ico file with 16, 24, 32, 48, 64 and 256 px images (uncompressed BMP entries).
#[allow(dead_code)] // used by build.rs only
pub fn ico() -> Vec<u8> {
    let sizes = [16u32, 24, 32, 48, 64, 256];
    let images: Vec<Vec<u8>> = sizes.iter().map(|&n| bmp_entry(n)).collect();
    let mut out = vec![0, 0, 1, 0];
    out.extend((sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&n, img) in sizes.iter().zip(&images) {
        let b = if n >= 256 { 0 } else { n as u8 };
        out.extend([b, b, 0, 0]);
        out.extend(1u16.to_le_bytes()); // planes
        out.extend(32u16.to_le_bytes()); // bits per pixel
        out.extend((img.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += img.len() as u32;
    }
    images.iter().for_each(|i| out.extend(i));
    out
}

fn bmp_entry(n: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for v in [40u32, n, n * 2] {
        out.extend(v.to_le_bytes()); // header size, width, height (color + mask)
    }
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0u8; 24]); // no compression, sizes and palette unused
    let px = rgba(n);
    for row in (0..n as usize).rev() {
        for p in px[row * n as usize * 4..(row + 1) * n as usize * 4].chunks_exact(4) {
            out.extend([p[2], p[1], p[0], p[3]]);
        }
    }
    let mask_row = (n as usize).div_ceil(32) * 4;
    out.extend(vec![0u8; mask_row * n as usize]); // alpha channel decides transparency
    out
}
