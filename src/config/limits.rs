//! Values that can only hold what the editor allows, for the numbers that size buffers.
//! A hostile share code or config file has them clamped while it is read, and code that
//! makes one clamps too, so `sanitize` need not repeat it. They read and write as plain
//! JSON numbers and lists, so share codes and config files stay as they were.

use super::*;
use serde::{Deserializer, Serializer};
use std::ops::{Deref, DerefMut};

/// A whole number in `MIN..=MAX`; anything outside is clamped into it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(from = "u32", into = "u32")]
pub struct Ranged<const MIN: u32, const MAX: u32>(u32);

impl<const MIN: u32, const MAX: u32> Ranged<MIN, MAX> {
    pub const fn new(v: u32) -> Self {
        Self(if v < MIN { MIN } else if v > MAX { MAX } else { v })
    }

    pub const fn get(self) -> u32 {
        self.0
    }

    /// Hands the value to `f` to change in place, as an egui slider wants it, and clamps
    /// what comes back.
    pub fn edit<R>(&mut self, f: impl FnOnce(&mut u32) -> R) -> R {
        let mut v = self.0;
        let r = f(&mut v);
        *self = Self::new(v);
        r
    }
}

impl<const MIN: u32, const MAX: u32> From<u32> for Ranged<MIN, MAX> {
    fn from(v: u32) -> Self {
        Self::new(v)
    }
}

impl<const MIN: u32, const MAX: u32> From<Ranged<MIN, MAX>> for u32 {
    fn from(v: Ranged<MIN, MAX>) -> Self {
        v.0
    }
}

/// Circle radius, and half the width or height of a rectangle lens ([`LENS_RADIUS`]).
pub type LensRadius = Ranged<{ *LENS_RADIUS.start() }, { *LENS_RADIUS.end() }>;
/// [`LENS_MARGIN`].
pub type LensMargin = Ranged<{ *LENS_MARGIN.start() }, { *LENS_MARGIN.end() }>;
/// Pixel art cells per side ([`GRID_SIDE`]).
pub type GridSide = Ranged<{ *GRID_SIDE.start() }, { *GRID_SIDE.end() }>;
/// [`LINE_LENGTH`].
pub type LineLength = Ranged<{ *LINE_LENGTH.start() }, { *LINE_LENGTH.end() }>;
/// [`LINE_GAP`].
pub type LineGap = Ranged<{ *LINE_GAP.start() }, { *LINE_GAP.end() }>;
/// Of the lines and a cross layer ([`LINE_THICKNESS`]).
pub type LineThickness = Ranged<{ *LINE_THICKNESS.start() }, { *LINE_THICKNESS.end() }>;
/// Of the dot and a dot layer ([`DOT_SIZE`]).
pub type DotSize = Ranged<{ *DOT_SIZE.start() }, { *DOT_SIZE.end() }>;
/// [`RING_RADIUS`].
pub type RingRadius = Ranged<{ *RING_RADIUS.start() }, { *RING_RADIUS.end() }>;
/// Of the ring and a circle layer ([`RING_THICKNESS`]).
pub type RingThickness = Ranged<{ *RING_THICKNESS.start() }, { *RING_THICKNESS.end() }>;
/// [`OUTLINE`].
pub type OutlineWidth = Ranged<{ *OUTLINE.start() }, { *OUTLINE.end() }>;
/// Cross layer length and gap, circle layer radius ([`LAYER_SIZE`]).
pub type LayerSize = Ranged<{ *LAYER_SIZE.start() }, { *LAYER_SIZE.end() }>;
/// [`RECT_SIDE`].
pub type RectSide = Ranged<{ *RECT_SIDE.start() }, { *RECT_SIDE.end() }>;
/// Screen pixels per pixel art cell ([`PIXEL_SIZE`]).
pub type PixelSize = Ranged<{ *PIXEL_SIZE.start() }, { *PIXEL_SIZE.end() }>;

/// An `f32` in `$range`, clamped into it; not a number (or infinite, as `1e40` reads)
/// gives `$broken`, as `sanitize` did.
macro_rules! ranged_f32 {
    ($(#[$doc:meta])* $name:ident, $range:ident, $broken:expr) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
        #[serde(from = "f32", into = "f32")]
        pub struct $name(f32);

        impl $name {
            pub fn new(v: f32) -> Self {
                Self(if v.is_finite() { clamp_to(v, &$range) } else { $broken })
            }

            pub fn get(self) -> f32 {
                self.0
            }

            /// Like [`Ranged::edit`].
            pub fn edit<R>(&mut self, f: impl FnOnce(&mut f32) -> R) -> R {
                let mut v = self.0;
                let r = f(&mut v);
                *self = Self::new(v);
                r
            }
        }

        impl From<f32> for $name {
            fn from(v: f32) -> Self {
                Self::new(v)
            }
        }

        impl From<$name> for f32 {
            fn from(v: $name) -> Self {
                v.0
            }
        }
    };
}

ranged_f32!(
    /// Size of the whole crosshair ([`SCALE`]), see [`Crosshair::scaled`].
    Scale, SCALE, 1.0
);
ranged_f32!(
    /// Magnification of the zoom lens ([`ZOOM_FACTOR`]).
    ZoomFactor, ZOOM_FACTOR, 2.0
);
ranged_f32!(
    /// Of the image, before the crosshair's scale ([`IMAGE_SCALE`]).
    ImageScale, IMAGE_SCALE, 1.0
);

/// A list of at most `N`; a longer one keeps its first `N`.
#[derive(Clone, PartialEq, Debug)]
pub struct BoundedVec<T, const N: usize>(Vec<T>);

impl<T, const N: usize> BoundedVec<T, N> {
    /// Inserts `v` at `i`; with one too many the last is dropped, so a full list keeps
    /// what it has when pushed to.
    pub fn insert(&mut self, i: usize, v: T) {
        self.0.insert(i, v);
        self.0.truncate(N);
    }

    pub fn push(&mut self, v: T) {
        self.insert(self.0.len(), v);
    }

    pub fn remove(&mut self, i: usize) -> T {
        self.0.remove(i)
    }
}

impl<T, const N: usize> Default for BoundedVec<T, N> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T, const N: usize> From<Vec<T>> for BoundedVec<T, N> {
    fn from(mut v: Vec<T>) -> Self {
        v.truncate(N);
        Self(v)
    }
}

/// Slices cannot grow, so handing them out keeps the bound.
impl<T, const N: usize> Deref for BoundedVec<T, N> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.0
    }
}

impl<T, const N: usize> DerefMut for BoundedVec<T, N> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.0
    }
}

impl<T: Serialize, const N: usize> Serialize for BoundedVec<T, N> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de, T: Deserialize<'de>, const N: usize> Deserialize<'de> for BoundedVec<T, N> {
    // ponytail: reads the whole list, then cuts it; the input size cap (MAX_IMPORT_BYTES,
    // MAX_CONFIG_BYTES) bounds that. A counting visitor if lists get cheap to make huge.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Vec::deserialize(d).map(Self::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written by the code before these types, from `sample` and `sample_config` (then with
    /// plain numbers and lists), so files and codes from before must read and write the same.
    const BEFORE_CODE: &str = "OCH1:eyJuYW1lIjoiQmVmb3JlIiwib3BhY2l0eSI6MS4wLCJyb3RhdGlvbiI6MTIuNSwic2NhbGUiOjMuMCwib2Zmc2V0X3giOjAsIm9mZnNldF95IjowLCJsaW5lcyI6eyJlbmFibGVkIjp0cnVlLCJsZW5ndGgiOjEzLCJ0aGlja25lc3MiOjMsImdhcCI6NywidF9zdHlsZSI6dHJ1ZSwiY29sb3IiOlswLDI1NSwwLDI1NV0sImFkYXB0aXZlIjpmYWxzZSwib3V0bGluZSI6eyJlbmFibGVkIjp0cnVlLCJ0aGlja25lc3MiOjIsImNvbG9yIjpbMCwwLDAsMjU1XSwiYWRhcHRpdmUiOmZhbHNlfX0sImRvdCI6eyJlbmFibGVkIjp0cnVlLCJzaXplIjo1LCJzaGFwZSI6IkNpcmNsZSIsImNvbG9yIjpbMCwyNTUsMCwyNTVdLCJhZGFwdGl2ZSI6ZmFsc2UsIm91dGxpbmUiOnsiZW5hYmxlZCI6ZmFsc2UsInRoaWNrbmVzcyI6NCwiY29sb3IiOlswLDAsMCwyNTVdLCJhZGFwdGl2ZSI6ZmFsc2V9fSwicmluZyI6eyJlbmFibGVkIjp0cnVlLCJyYWRpdXMiOjMxLCJ0aGlja25lc3MiOjYsImNvbG9yIjpbMCwyNTUsMCwyNTVdLCJhZGFwdGl2ZSI6ZmFsc2UsIm91dGxpbmUiOnsiZW5hYmxlZCI6ZmFsc2UsInRoaWNrbmVzcyI6MywiY29sb3IiOlswLDAsMCwyNTVdLCJhZGFwdGl2ZSI6ZmFsc2V9fSwiaW1hZ2UiOnsicG5nIjoiaVZCT1J3MEtHZ29BQUFBTlNVaEVVZ0FBQUFJQUFBQUNDQVlBQUFCeXRnMGtBQUFBRTBsRVFWUjRuR1A1ejhBQVJBd01UQXhRQUFBZlRRSUZWcU5FN3dBQUFBQkpSVTVFcmtKZ2dnPT0iLCJzY2FsZSI6Mi41fSwiZ2FtZXMiOltdLCJza2lwX2N5Y2xlIjpmYWxzZSwiaG90a2V5Ijp7ImtleSI6MCwiY3RybCI6ZmFsc2UsInNoaWZ0IjpmYWxzZSwiYWx0IjpmYWxzZX0sImhpZGVfd2hpbGVfYWltaW5nIjpmYWxzZSwic3ByZWFkIjp7ImVuYWJsZWQiOmZhbHNlLCJhbW91bnQiOjYsIm9uX21vdmUiOnRydWUsIm9uX2ZpcmUiOnRydWV9LCJsZW5zZXMiOm51bGwsIm1vbml0b3IiOiIiLCJsYXllcnMiOlt7Im5hbWUiOiJSaW5nIiwidmlzaWJsZSI6dHJ1ZSwic2hhcGUiOnsia2luZCI6IlJpbmciLCJyYWRpdXMiOjIwLCJ0aGlja25lc3MiOjN9LCJjb2xvciI6WzI1NSwyNTUsMjU1LDI1NV0sImFkYXB0aXZlIjpmYWxzZSwib3V0bGluZSI6eyJlbmFibGVkIjp0cnVlLCJ0aGlja25lc3MiOjEsImNvbG9yIjpbMCwwLDAsMjU1XSwiYWRhcHRpdmUiOmZhbHNlfSwib2Zmc2V0X3giOjQwLCJvZmZzZXRfeSI6MCwicm90YXRpb24iOjAuMCwib3BhY2l0eSI6MS4wLCJhbmltYXRpb24iOnsibGVuZ3RoX21zIjoxMDAwMCwiZWFzZSI6ZmFsc2UsImtleWZyYW1lcyI6W3siYXRfbXMiOjAsIm9mZnNldF94IjotNDAsIm9mZnNldF95Ijo0MCwicm90YXRpb24iOi03MjAuMCwic2NhbGUiOjAuMSwib3BhY2l0eSI6MC43NX0seyJhdF9tcyI6MjUwMCwib2Zmc2V0X3giOjMzLCJvZmZzZXRfeSI6LTMzLCJyb3RhdGlvbiI6MTIuNSwic2NhbGUiOjEuMjUsIm9wYWNpdHkiOjAuNzV9LHsiYXRfbXMiOjEwMDAwLCJvZmZzZXRfeCI6NDAsIm9mZnNldF95IjotNDAsInJvdGF0aW9uIjo3MjAuMCwic2NhbGUiOjIuMCwib3BhY2l0eSI6MC43NX1dfX0seyJuYW1lIjoiIiwidmlzaWJsZSI6dHJ1ZSwic2hhcGUiOnsia2luZCI6IlBpeGVscyIsIndpZHRoIjo1LCJoZWlnaHQiOjMsInBpeGVsIjozLCJjZWxscyI6IkFCRWlNMFJWWm5lSW1hcTd6TjN1L3hBaE1rTlVaWGFIbUttNnk5enQvZzhnTVVKVFpIV0dsNmk1eXR2cy9RNGZNRUZTWTNTRmxxZTR5ZHJyIn0sImNvbG9yIjpbMjU1LDI1NSwyNTUsMjU1XSwiYWRhcHRpdmUiOmZhbHNlLCJvdXRsaW5lIjp7ImVuYWJsZWQiOnRydWUsInRoaWNrbmVzcyI6MSwiY29sb3IiOlswLDAsMCwyNTVdLCJhZGFwdGl2ZSI6ZmFsc2V9LCJvZmZzZXRfeCI6MCwib2Zmc2V0X3kiOjAsInJvdGF0aW9uIjowLjAsIm9wYWNpdHkiOjAuNSwiYW5pbWF0aW9uIjpudWxsfSx7Im5hbWUiOiIiLCJ2aXNpYmxlIjp0cnVlLCJzaGFwZSI6eyJraW5kIjoiUGl4ZWxzIiwid2lkdGgiOjMyLCJoZWlnaHQiOjEsInBpeGVsIjo4LCJjZWxscyI6InlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNakl5TWpJeU1qSXlNZz0ifSwiY29sb3IiOlsyNTUsMjU1LDI1NSwyNTVdLCJhZGFwdGl2ZSI6ZmFsc2UsIm91dGxpbmUiOnsiZW5hYmxlZCI6dHJ1ZSwidGhpY2tuZXNzIjoxLCJjb2xvciI6WzAsMCwwLDI1NV0sImFkYXB0aXZlIjpmYWxzZX0sIm9mZnNldF94IjowLCJvZmZzZXRfeSI6MCwicm90YXRpb24iOjAuMCwib3BhY2l0eSI6MS4wLCJhbmltYXRpb24iOm51bGx9LHsibmFtZSI6IiIsInZpc2libGUiOmZhbHNlLCJzaGFwZSI6eyJraW5kIjoiUmVjdCIsIndpZHRoIjoyMDAsImhlaWdodCI6MX0sImNvbG9yIjpbMjU1LDI1NSwyNTUsMjU1XSwiYWRhcHRpdmUiOmZhbHNlLCJvdXRsaW5lIjp7ImVuYWJsZWQiOnRydWUsInRoaWNrbmVzcyI6MSwiY29sb3IiOlswLDAsMCwyNTVdLCJhZGFwdGl2ZSI6ZmFsc2V9LCJvZmZzZXRfeCI6MCwib2Zmc2V0X3kiOjAsInJvdGF0aW9uIjowLjAsIm9wYWNpdHkiOjEuMCwiYW5pbWF0aW9uIjpudWxsfSx7Im5hbWUiOiIiLCJ2aXNpYmxlIjp0cnVlLCJzaGFwZSI6eyJraW5kIjoiQ3Jvc3MiLCJsZW5ndGgiOjExLCJ0aGlja25lc3MiOjMsImdhcCI6MH0sImNvbG9yIjpbMjU1LDI1NSwyNTUsMjU1XSwiYWRhcHRpdmUiOmZhbHNlLCJvdXRsaW5lIjp7ImVuYWJsZWQiOnRydWUsInRoaWNrbmVzcyI6NSwiY29sb3IiOlswLDAsMCwyNTVdLCJhZGFwdGl2ZSI6ZmFsc2V9LCJvZmZzZXRfeCI6MCwib2Zmc2V0X3kiOjAsInJvdGF0aW9uIjowLjAsIm9wYWNpdHkiOjEuMCwiYW5pbWF0aW9uIjpudWxsfSx7Im5hbWUiOiIiLCJ2aXNpYmxlIjp0cnVlLCJzaGFwZSI6eyJraW5kIjoiRG90Iiwic2l6ZSI6N30sImNvbG9yIjpbMjU1LDI1NSwyNTUsMjU1XSwiYWRhcHRpdmUiOmZhbHNlLCJvdXRsaW5lIjp7ImVuYWJsZWQiOnRydWUsInRoaWNrbmVzcyI6MSwiY29sb3IiOlswLDAsMCwyNTVdLCJhZGFwdGl2ZSI6ZmFsc2V9LCJvZmZzZXRfeCI6MCwib2Zmc2V0X3kiOjAsInJvdGF0aW9uIjowLjAsIm9wYWNpdHkiOjEuMCwiYW5pbWF0aW9uIjpudWxsfSx7Im5hbWUiOiIiLCJ2aXNpYmxlIjp0cnVlLCJzaGFwZSI6eyJraW5kIjoiUmluZyIsInJhZGl1cyI6MCwidGhpY2tuZXNzIjoyfSwiY29sb3IiOlsyNTUsMjU1LDI1NSwyNTVdLCJhZGFwdGl2ZSI6ZmFsc2UsIm91dGxpbmUiOnsiZW5hYmxlZCI6dHJ1ZSwidGhpY2tuZXNzIjoxLCJjb2xvciI6WzAsMCwwLDI1NV0sImFkYXB0aXZlIjpmYWxzZX0sIm9mZnNldF94IjowLCJvZmZzZXRfeSI6MCwicm90YXRpb24iOjAuMCwib3BhY2l0eSI6MS4wLCJhbmltYXRpb24iOm51bGx9XX0";
    const BEFORE_CONFIG: &str = r#"{"profiles":[{"name":"P","opacity":1.0,"rotation":0.0,"scale":1.0,"offset_x":0,"offset_y":0,"lines":{"enabled":true,"length":13,"thickness":3,"gap":7,"t_style":true,"color":[0,255,0,255],"adaptive":false,"outline":{"enabled":true,"thickness":2,"color":[0,0,0,255],"adaptive":false}},"dot":{"enabled":true,"size":5,"shape":"Circle","color":[0,255,0,255],"adaptive":false,"outline":{"enabled":false,"thickness":4,"color":[0,0,0,255],"adaptive":false}},"ring":{"enabled":true,"radius":31,"thickness":6,"color":[0,255,0,255],"adaptive":false,"outline":{"enabled":false,"thickness":3,"color":[0,0,0,255],"adaptive":false}},"image":{"png":"iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAE0lEQVR4nGP5z8AARAwMTAxQAAAfTQIFVqNE7wAAAABJRU5ErkJggg==","scale":2.5},"games":[],"skip_cycle":false,"hotkey":{"key":0,"ctrl":false,"shift":false,"alt":false},"hide_while_aiming":false,"spread":{"enabled":false,"amount":6,"on_move":true,"on_fire":true},"lenses":{"zoom":{"shape":"Circle","radius":2000,"half_width":10,"half_height":777,"factor":10.0,"steps":[1.25,9.75],"smoothing":"Off","position":"TopLeft","margin":500,"border":2,"border_color":[255,255,255,200],"mode":"Hold","key":{"key":6,"ctrl":false,"shift":false,"alt":false},"tint":[255,0,255,255],"sensitivity":90},"invert":{"shape":"Circle","radius":100,"half_width":240,"half_height":135,"factor":1.0,"steps":[2.0,4.0,8.0],"smoothing":"Off","position":"Center","margin":0,"border":0,"border_color":[255,255,255,200],"mode":"Toggle","key":{"key":0,"ctrl":false,"shift":false,"alt":false},"tint":[255,0,255,255],"sensitivity":90},"filter":{"shape":"Rect","radius":10,"half_width":2000,"half_height":135,"factor":7.25,"steps":[2.0,4.0,8.0],"smoothing":"Off","position":"Center","margin":123,"border":0,"border_color":[255,255,255,200],"mode":"Toggle","key":{"key":0,"ctrl":false,"shift":false,"alt":false},"tint":[255,0,255,255],"sensitivity":90},"grade":{"auto_levels":true,"contrast":1.0,"brightness":0.0,"gamma":1.35,"saturation":1.3,"sharpness":0.0,"edges":0.0,"color_vision":"Normal","highlight":false,"highlight_hue":0.0,"highlight_width":40.0},"motion":{"shape":"Circle","radius":200,"half_width":240,"half_height":135,"factor":1.0,"steps":[2.0,4.0,8.0],"smoothing":"Off","position":"Center","margin":20,"border":0,"border_color":[255,255,255,200],"mode":"Toggle","key":{"key":0,"ctrl":false,"shift":false,"alt":false},"tint":[255,0,255,255],"sensitivity":90}},"monitor":"","layers":[]}],"active":0,"zoom":{"shape":"Circle","radius":2000,"half_width":10,"half_height":777,"factor":10.0,"steps":[1.25,9.75],"smoothing":"Off","position":"TopLeft","margin":500,"border":2,"border_color":[255,255,255,200],"mode":"Hold","key":{"key":6,"ctrl":false,"shift":false,"alt":false},"tint":[255,0,255,255],"sensitivity":90},"invert":{"shape":"Circle","radius":100,"half_width":240,"half_height":135,"factor":1.0,"steps":[2.0,4.0,8.0],"smoothing":"Off","position":"Center","margin":0,"border":0,"border_color":[255,255,255,200],"mode":"Toggle","key":{"key":0,"ctrl":false,"shift":false,"alt":false},"tint":[255,0,255,255],"sensitivity":90},"filter":{"shape":"Rect","radius":150,"half_width":240,"half_height":135,"factor":1.0,"steps":[2.0,4.0,8.0],"smoothing":"Off","position":"Center","margin":20,"border":0,"border_color":[255,255,255,200],"mode":"Toggle","key":{"key":0,"ctrl":false,"shift":false,"alt":false},"tint":[255,0,255,255],"sensitivity":90},"grade":{"auto_levels":true,"contrast":1.0,"brightness":0.0,"gamma":1.35,"saturation":1.3,"sharpness":0.0,"edges":0.0,"color_vision":"Normal","highlight":false,"highlight_hue":0.0,"highlight_width":40.0},"motion":{"shape":"Circle","radius":200,"half_width":240,"half_height":135,"factor":1.0,"steps":[2.0,4.0,8.0],"smoothing":"Off","position":"Center","margin":20,"border":0,"border_color":[255,255,255,200],"mode":"Toggle","key":{"key":0,"ctrl":false,"shift":false,"alt":false},"tint":[255,0,255,255],"sensitivity":90},"motion_pause":{"move_keys":false,"keys":[{"key":0,"ctrl":false,"shift":false,"alt":false},{"key":0,"ctrl":false,"shift":false,"alt":false},{"key":0,"ctrl":false,"shift":false,"alt":false}],"mouse":false,"auto":true,"share":30,"hold_ms":250},"lens_fade_ms":80,"smooth_zoom":true,"zoom_wheel":true,"check_updates":false,"hotkeys":{"toggle_crosshair":{"key":119,"ctrl":false,"shift":false,"alt":false},"next_profile":{"key":118,"ctrl":false,"shift":false,"alt":false},"prev_profile":{"key":117,"ctrl":false,"shift":false,"alt":false},"open_settings":{"key":120,"ctrl":false,"shift":false,"alt":false},"zoom_step":{"key":0,"ctrl":false,"shift":false,"alt":false},"zoom_wheel_hold":{"key":0,"ctrl":false,"shift":false,"alt":false},"aim":{"key":2,"ctrl":false,"shift":false,"alt":false},"aim_mode":"Hold","movement":[{"key":87,"ctrl":false,"shift":false,"alt":false},{"key":65,"ctrl":false,"shift":false,"alt":false},{"key":83,"ctrl":false,"shift":false,"alt":false},{"key":68,"ctrl":false,"shift":false,"alt":false}],"fire":{"key":1,"ctrl":false,"shift":false,"alt":false},"toggle_sonar":{"key":0,"ctrl":false,"shift":false,"alt":false},"toggle_hide_from_capture":{"key":0,"ctrl":false,"shift":false,"alt":false}},"hide_from_capture":false,"only_in_games":false,"profile_toast":true,"profile_toast_ms":1000,"after_game":null,"sonar":{"enabled":false,"device":"","sensitivity":50,"radius":60,"size":6,"color":[255,170,0,255]},"monitor":"","follow_game_monitor":false,"hinted_exes":[],"language":"System"}"#;
    /// What the code before these types wrote back for the hostile inputs below.
    const BEFORE_PIXELS: &str = r#"{"name":"H","opacity":1.0,"rotation":0.0,"scale":3.0,"offset_x":0,"offset_y":0,"lines":{"enabled":true,"length":8,"thickness":2,"gap":4,"t_style":false,"color":[0,255,0,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false}},"dot":{"enabled":false,"size":2,"shape":"Square","color":[0,255,0,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false}},"ring":{"enabled":false,"radius":12,"thickness":1,"color":[0,255,0,255],"adaptive":false,"outline":{"enabled":false,"thickness":1,"color":[0,0,0,255],"adaptive":false}},"image":{"png":"","scale":1.0},"games":[],"skip_cycle":false,"hotkey":{"key":0,"ctrl":false,"shift":false,"alt":false},"hide_while_aiming":false,"spread":{"enabled":false,"amount":6,"on_move":true,"on_fire":true},"lenses":null,"monitor":"","layers":[{"name":"","visible":true,"shape":{"kind":"Pixels","width":32,"height":1,"pixel":8,"cells":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="},"color":[255,255,255,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false},"offset_x":0,"offset_y":0,"rotation":0.0,"opacity":1.0,"animation":null}]}"#;
    const BEFORE_LENSES: &str = r#"[{"shape":"Circle","radius":2000,"half_width":10,"half_height":2000,"factor":2.0,"steps":[2.0,4.0,8.0],"smoothing":"Off","position":"Center","margin":500,"border":2,"border_color":[255,255,255,200],"mode":"Hold","key":{"key":0,"ctrl":false,"shift":false,"alt":false},"tint":[255,0,255,255],"sensitivity":90},{"shape":"Circle","radius":10,"half_width":240,"half_height":135,"factor":1.0,"steps":[2.0,4.0,8.0],"smoothing":"Off","position":"Center","margin":20,"border":2,"border_color":[255,255,255,200],"mode":"Hold","key":{"key":0,"ctrl":false,"shift":false,"alt":false},"tint":[255,0,255,255],"sensitivity":90},{"shape":"Circle","radius":10,"half_width":2000,"half_height":135,"factor":10.0,"steps":[2.0,4.0,8.0],"smoothing":"Off","position":"Center","margin":500,"border":2,"border_color":[255,255,255,200],"mode":"Hold","key":{"key":0,"ctrl":false,"shift":false,"alt":false},"tint":[255,0,255,255],"sensitivity":90}]"#;
    /// Every part size at 0 and at 4000000000; `PNG` stands for [`PNG`].
    const BEFORE_LOW: &str = r#"{"name":"L","opacity":1.0,"rotation":0.0,"scale":1.0,"offset_x":0,"offset_y":0,"lines":{"enabled":true,"length":0,"thickness":1,"gap":0,"t_style":false,"color":[0,255,0,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false}},"dot":{"enabled":false,"size":1,"shape":"Square","color":[0,255,0,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false}},"ring":{"enabled":false,"radius":1,"thickness":1,"color":[0,255,0,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false}},"image":{"png":"PNG","scale":0.1},"games":[],"skip_cycle":false,"hotkey":{"key":0,"ctrl":false,"shift":false,"alt":false},"hide_while_aiming":false,"spread":{"enabled":false,"amount":6,"on_move":true,"on_fire":true},"lenses":null,"monitor":"","layers":[{"name":"","visible":true,"shape":{"kind":"Cross","length":0,"thickness":1,"gap":0},"color":[255,255,255,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false},"offset_x":0,"offset_y":0,"rotation":0.0,"opacity":1.0,"animation":null},{"name":"","visible":true,"shape":{"kind":"Dot","size":1},"color":[255,255,255,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false},"offset_x":0,"offset_y":0,"rotation":0.0,"opacity":1.0,"animation":null},{"name":"","visible":true,"shape":{"kind":"Ring","radius":0,"thickness":1},"color":[255,255,255,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false},"offset_x":0,"offset_y":0,"rotation":0.0,"opacity":1.0,"animation":null},{"name":"","visible":true,"shape":{"kind":"Rect","width":1,"height":1},"color":[255,255,255,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false},"offset_x":0,"offset_y":0,"rotation":0.0,"opacity":1.0,"animation":null},{"name":"","visible":true,"shape":{"kind":"Pixels","width":1,"height":1,"pixel":1,"cells":"AAAAAA=="},"color":[255,255,255,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false},"offset_x":0,"offset_y":0,"rotation":0.0,"opacity":1.0,"animation":null}]}"#;
    const BEFORE_HIGH: &str = r#"{"name":"H","opacity":1.0,"rotation":0.0,"scale":1.0,"offset_x":0,"offset_y":0,"lines":{"enabled":true,"length":200,"thickness":50,"gap":200,"t_style":false,"color":[0,255,0,255],"adaptive":false,"outline":{"enabled":true,"thickness":50,"color":[0,0,0,255],"adaptive":false}},"dot":{"enabled":false,"size":50,"shape":"Square","color":[0,255,0,255],"adaptive":false,"outline":{"enabled":true,"thickness":50,"color":[0,0,0,255],"adaptive":false}},"ring":{"enabled":false,"radius":200,"thickness":50,"color":[0,255,0,255],"adaptive":false,"outline":{"enabled":true,"thickness":50,"color":[0,0,0,255],"adaptive":false}},"image":{"png":"PNG","scale":4.0},"games":[],"skip_cycle":false,"hotkey":{"key":0,"ctrl":false,"shift":false,"alt":false},"hide_while_aiming":false,"spread":{"enabled":false,"amount":6,"on_move":true,"on_fire":true},"lenses":null,"monitor":"","layers":[{"name":"","visible":true,"shape":{"kind":"Cross","length":100,"thickness":50,"gap":100},"color":[255,255,255,255],"adaptive":false,"outline":{"enabled":true,"thickness":50,"color":[0,0,0,255],"adaptive":false},"offset_x":0,"offset_y":0,"rotation":0.0,"opacity":1.0,"animation":null},{"name":"","visible":true,"shape":{"kind":"Dot","size":50},"color":[255,255,255,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false},"offset_x":0,"offset_y":0,"rotation":0.0,"opacity":1.0,"animation":null},{"name":"","visible":true,"shape":{"kind":"Ring","radius":100,"thickness":50},"color":[255,255,255,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false},"offset_x":0,"offset_y":0,"rotation":0.0,"opacity":1.0,"animation":null},{"name":"","visible":true,"shape":{"kind":"Rect","width":200,"height":200},"color":[255,255,255,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false},"offset_x":0,"offset_y":0,"rotation":0.0,"opacity":1.0,"animation":null},{"name":"","visible":true,"shape":{"kind":"Pixels","width":1,"height":1,"pixel":8,"cells":"AAAAAA=="},"color":[255,255,255,255],"adaptive":false,"outline":{"enabled":true,"thickness":1,"color":[0,0,0,255],"adaptive":false},"offset_x":0,"offset_y":0,"rotation":0.0,"opacity":1.0,"animation":null}]}"#;

    fn sample() -> Crosshair {
        let key = |at_ms, offset_x, rotation, scale| Keyframe { at_ms, offset_x, offset_y: -offset_x, rotation, scale, opacity: 0.75 };
        let animation = Animation { length_ms: 10_000, ease: false, keyframes: vec![key(0, -40, -720.0, 0.1), key(2500, 33, 12.5, 1.25), key(10_000, 40, 720.0, 2.0)].into() };
        let mut art = PixelArt { width: GridSide::new(5), height: GridSide::new(3), pixel: 3.into(), ..PixelArt::default() };
        art.set_rgba(&(0..5 * 3 * 4).map(|i| (i * 17) as u8).collect::<Vec<u8>>());
        let mut edge = PixelArt { width: GridSide::new(32), height: GridSide::new(1), pixel: 8.into(), ..PixelArt::default() };
        edge.set_rgba(&[200; 32 * 4]);
        let layers = vec![
            Layer { name: "Ring".into(), shape: Shape::Ring { radius: 20.into(), thickness: 3.into() }, offset_x: 40, animation: Some(animation), ..Layer::default() },
            Layer { shape: Shape::Pixels(art), opacity: 0.5, ..Layer::default() },
            Layer { shape: Shape::Pixels(edge), ..Layer::default() },
            Layer { shape: Shape::Rect { width: 200.into(), height: 1.into() }, visible: false, ..Layer::default() },
            Layer { shape: Shape::Cross { length: 11.into(), thickness: 3.into(), gap: 0.into() }, outline: Outline { thickness: 5.into(), ..Outline::default() }, ..Layer::default() },
            Layer { shape: Shape::Dot { size: 7.into() }, ..Layer::default() },
            Layer { shape: Shape::Ring { radius: 0.into(), thickness: 2.into() }, ..Layer::default() },
        ];
        parts(Crosshair { name: "Before".into(), scale: Scale::new(3.0), rotation: 12.5, layers: layers.into(), ..Crosshair::default() })
    }

    /// A 2 x 2 PNG.
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAE0lEQVR4nGP5z8AARAwMTAxQAAAfTQIFVqNE7wAAAABJRU5ErkJggg==";

    /// `c` with every part size off its default, and a scaled image.
    fn parts(mut c: Crosshair) -> Crosshair {
        (c.lines.length, c.lines.thickness, c.lines.gap, c.lines.t_style) = (13.into(), 3.into(), 7.into(), true);
        c.lines.outline.thickness = 2.into();
        (c.dot.enabled, c.dot.size, c.dot.shape) = (true, 5.into(), DotShape::Circle);
        c.dot.outline = Outline { enabled: false, thickness: 4.into(), ..Outline::default() };
        (c.ring.enabled, c.ring.radius, c.ring.thickness) = (true, 31.into(), 6.into());
        c.ring.outline.thickness = 3.into();
        c.image = ImageLayer { png: PNG.into(), scale: ImageScale::new(2.5), size: (2, 2) };
        c
    }

    fn sample_config() -> Config {
        let mut cfg = Config::default();
        let r = LensRadius::new;
        cfg.zoom = Lens { radius: r(2000), half_width: r(10), half_height: r(777), factor: ZoomFactor::new(10.0), margin: LensMargin::new(500), steps: ZoomSteps::from(vec![1.25, 9.75]), position: LensPosition::TopLeft, ..cfg.zoom };
        cfg.invert.margin = LensMargin::new(0);
        let mut own = cfg.lenses();
        own.filter = Lens { radius: r(10), half_width: r(2000), factor: ZoomFactor::new(7.25), margin: LensMargin::new(123), ..own.filter };
        cfg.profiles = vec![parts(Crosshair { name: "P".into(), lenses: Some(own), ..Crosshair::default() })];
        cfg
    }

    #[test]
    fn share_codes_and_config_files_from_before_read_and_write_the_same() {
        let c = Crosshair::from_share_code(BEFORE_CODE).unwrap();
        assert_eq!(c, sample());
        assert_eq!(c.to_share_code(), BEFORE_CODE);
        let mut cfg = Config::parse(BEFORE_CONFIG.as_bytes()).unwrap();
        cfg.sanitize();
        assert_eq!(cfg, sample_config());
        assert_eq!(serde_json::to_string(&cfg).unwrap(), BEFORE_CONFIG);
    }

    #[test]
    fn out_of_range_values_load_clamped_as_before() {
        let pixels = Crosshair::from_share_code(r#"{"name":"H","scale":99,"layers":[{"shape":{"kind":"Pixels","width":999,"height":0,"pixel":99}}]}"#).unwrap();
        assert_eq!(serde_json::to_string(&pixels).unwrap(), BEFORE_PIXELS);
        assert_eq!(Crosshair::from_share_code(r#"{"scale":1e40}"#).unwrap().scale.get(), 1.0, "too big for f32: the default");

        let key = r#"{"at_ms":4000000000,"offset_x":-9999,"scale":1e40,"rotation":1e40,"opacity":-3}"#;
        let keys = vec![key; 20].join(",");
        let ring = format!(r#"{{"shape":{{"kind":"Ring","radius":9999,"thickness":0}},"offset_x":99999,"animation":{{"length_ms":0,"keyframes":[{keys}]}}}}"#);
        let many = Crosshair::from_share_code(&format!(r#"{{"name":"H","scale":99,"layers":[{}]}}"#, vec![ring; 20].join(","))).unwrap();
        let keyframes = many.layers.iter().map(|l| l.animation.as_ref().unwrap().keyframes.len());
        assert_eq!((many.layers.len(), keyframes.max(), many.scale.get()), (MAX_LAYERS, Some(MAX_KEYFRAMES), 3.0));

        let low = r#"{"name":"L","lines":{"length":0,"thickness":0,"gap":0,"outline":{"thickness":0}},"dot":{"size":0,"outline":{"thickness":0}},"ring":{"radius":0,"thickness":0,"outline":{"thickness":0}},"image":{"png":"PNG","scale":0},"layers":[{"shape":{"kind":"Cross","length":0,"thickness":0,"gap":0},"outline":{"thickness":0}},{"shape":{"kind":"Dot","size":0}},{"shape":{"kind":"Ring","radius":0,"thickness":0}},{"shape":{"kind":"Rect","width":0,"height":0}},{"shape":{"kind":"Pixels","width":1,"height":1,"pixel":0,"cells":""}}]}"#;
        let high = low.replace(":0", ":4000000000").replace(r#""scale":4000000000"#, r#""scale":99"#).replace(r#""L""#, r#""H""#);
        for (input, before) in [(low.to_string(), BEFORE_LOW), (high, BEFORE_HIGH)] {
            let (input, before) = (input.replace("PNG", PNG), before.replace("PNG", PNG));
            let c = Crosshair::from_share_code(&input).unwrap();
            assert_eq!(serde_json::to_string(&c).unwrap(), before);
            let mut cfg = Config::parse(format!(r#"{{"profiles":[{input}]}}"#).as_bytes()).unwrap();
            cfg.sanitize();
            assert_eq!(serde_json::to_string(&cfg.profiles[0]).unwrap(), before, "a config file the same");
        }
        let image = format!(r#"{{"image":{{"png":"{PNG}","scale":1e40}}}}"#);
        assert_eq!(Crosshair::from_share_code(&image).unwrap().image.scale.get(), 1.0, "too big for f32: the default");

        let hostile = br#"{"zoom":{"radius":99999,"half_width":0,"half_height":4000000000,"margin":4000000000,"factor":1e40},"invert":{"factor":0.2,"radius":9},"profiles":[{"name":"P","lenses":{"zoom":{"radius":3,"factor":99,"margin":501,"half_width":2001}}}]}"#;
        let mut cfg = Config::parse(hostile).unwrap();
        cfg.sanitize();
        let lenses = (cfg.zoom, cfg.invert, cfg.profiles[0].lenses.unwrap().zoom);
        assert_eq!(serde_json::to_string(&lenses).unwrap(), BEFORE_LENSES);
        assert!(serde_json::from_str::<Lens>(r#"{"radius":-1}"#).is_err(), "a negative size is no number of pixels, as before");
    }

    #[test]
    fn a_full_list_keeps_what_it_has() {
        let mut v: BoundedVec<u8, 2> = vec![1, 2, 3].into();
        assert_eq!(v[..], [1, 2]);
        v.push(9);
        v.insert(0, 0);
        assert_eq!(v[..], [0, 1], "the last one drops, as sanitize cut it before");
    }
}
