//! CPU rendering of the crosshair and the zoom, inversion, filter and motion lenses.
//! Output is tiny-skia's premultiplied RGBA.

mod crosshair;
mod lens;
mod sonar;

pub use crosshair::*;
pub use lens::*;
pub use sonar::*;

use crate::config::Rgba;
use tiny_skia::Paint;

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], c[3]);
    p.anti_alias = true;
    p
}

#[cfg(test)]
fn px(pm: &tiny_skia::Pixmap, x: i32, y: i32) -> [u8; 4] {
    let i = ((y * pm.width() as i32 + x) * 4) as usize;
    pm.data()[i..i + 4].try_into().unwrap()
}
