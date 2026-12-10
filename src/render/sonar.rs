//! The sonar arcs.

use super::*;
use crate::config::Sonar;
use tiny_skia::{PathBuilder, Pixmap, Stroke, Transform};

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
