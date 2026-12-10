//! The app icon, drawn in code. Shared with build.rs, which embeds it in the exe,
//! so this file only depends on tiny-skia.

use tiny_skia::{Paint, PathBuilder, Pixmap, Rect, Transform};

/// Straight (not premultiplied) RGBA pixels of a `size` x `size` icon.
pub fn rgba(size: u32) -> Vec<u8> {
    let mut pm = Pixmap::new(size, size).expect("icon size > 0");
    let s = size as f32 / 32.0; // designed on a 32 px grid
    let paint = |r, g, b| {
        let mut p = Paint::default();
        p.set_color_rgba8(r, g, b, 255);
        p.anti_alias = true;
        p
    };
    let rounded = |x: f32, y: f32, w: f32, h: f32, r: f32| {
        let mut pb = PathBuilder::new();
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
        pb.finish().unwrap()
    };
    let t = Transform::from_scale(s, s);
    pm.fill_path(&rounded(1.0, 1.0, 30.0, 30.0, 7.0), &paint(22, 26, 32), tiny_skia::FillRule::Winding, t, None);
    // Arms: dark outline first, then the green body.
    let arms = [[18.5, 14.5, 26.0, 17.5], [6.0, 14.5, 13.5, 17.5], [14.5, 18.5, 17.5, 26.0], [14.5, 6.0, 17.5, 13.5]];
    for (grow, color) in [(1.2, (8, 10, 12)), (0.0, (60, 230, 110))] {
        for a in arms {
            let r = Rect::from_ltrb(a[0] - grow, a[1] - grow, a[2] + grow, a[3] + grow).unwrap();
            pm.fill_rect(r, &paint(color.0, color.1, color.2), t, None);
        }
    }
    let dot = PathBuilder::from_circle(16.0, 16.0, 1.6).unwrap();
    pm.fill_path(&dot, &paint(60, 230, 110), tiny_skia::FillRule::Winding, t, None);
    pm.take_demultiplied()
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
