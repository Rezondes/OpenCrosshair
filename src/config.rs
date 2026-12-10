//! Data model, persistence and share codes.
//!
//! Everything loaded from disk or imported from a share code is untrusted:
//! `sanitize` clamps every number so a hostile value cannot make the
//! renderer allocate huge buffers.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use crate::i18n::t;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// RGBA, not premultiplied.
pub type Rgba = [u8; 4];

pub const SHARE_PREFIX: &str = "OCH1:";
const MAX_LEN: u32 = 200;
const MAX_THICK: u32 = 50;
const MAX_RADIUS: u32 = 2000;
/// Largest reach of a scaled crosshair, a little above the biggest unscaled one.
const MAX_SCALED_REACH: f32 = 1000.0;

// Ranges shared by `sanitize` and the editor's sliders. They must match: an egui
// slider clamps the value it draws, so a wider sanitize range would let merely
// viewing a profile rewrite it.
pub const ROTATION: RangeInclusive<f32> = 0.0..=360.0;
pub const OFFSET: RangeInclusive<i32> = -500..=500;
pub const LINE_LENGTH: RangeInclusive<u32> = 0..=MAX_LEN;
pub const LINE_THICKNESS: RangeInclusive<u32> = 1..=MAX_THICK;
pub const LINE_GAP: RangeInclusive<u32> = 0..=MAX_LEN;
pub const DOT_SIZE: RangeInclusive<u32> = 1..=MAX_THICK;
pub const RING_RADIUS: RangeInclusive<u32> = 1..=MAX_LEN;
pub const RING_THICKNESS: RangeInclusive<u32> = 1..=MAX_THICK;
pub const OUTLINE: RangeInclusive<u32> = 1..=MAX_THICK;
pub const IMAGE_SCALE: RangeInclusive<f32> = 0.1..=4.0;
/// Of the whole crosshair, see [`Crosshair::scaled`].
pub const SCALE: RangeInclusive<f32> = 0.5..=3.0;
pub const SPREAD: RangeInclusive<u32> = 1..=MAX_THICK;
/// Circle radius, and half the width or height of a rectangle.
pub const LENS_RADIUS: RangeInclusive<u32> = 10..=MAX_RADIUS;
pub const LENS_BORDER: RangeInclusive<u32> = 0..=MAX_THICK;
/// Gap between a zoom lens moved off the center and the monitor edges.
pub const LENS_MARGIN: RangeInclusive<u32> = 0..=500;
pub const ZOOM_FACTOR: RangeInclusive<f32> = 1.0..=10.0;
pub const CONTRAST: RangeInclusive<f32> = 0.5..=3.0;
pub const BRIGHTNESS: RangeInclusive<f32> = -0.5..=0.5;
pub const GAMMA: RangeInclusive<f32> = 0.3..=3.0;
pub const SATURATION: RangeInclusive<f32> = 0.0..=3.0;
pub const SHARPNESS: RangeInclusive<f32> = 0.0..=3.0;
pub const EDGES: RangeInclusive<f32> = 0.0..=1.0;
pub const HIGHLIGHT_WIDTH: RangeInclusive<f32> = 10.0..=120.0;
pub const LENS_FADE_MS: RangeInclusive<u32> = 0..=300;
/// How long the profile name shows after a switch, fade included.
pub const PROFILE_TOAST_MS: RangeInclusive<u32> = 500..=5000;
/// Sonar, in percent and pixels. Kept small, since the arcs redraw while they fade.
pub const SONAR_SENSITIVITY: RangeInclusive<u32> = 1..=100;
pub const SONAR_RADIUS: RangeInclusive<u32> = 20..=300;
pub const SONAR_SIZE: RangeInclusive<u32> = 2..=30;
/// Motion lens, in percent: higher marks smaller changes.
pub const MOTION_SENSITIVITY: RangeInclusive<u32> = 1..=100;
/// Share of the motion lens, in percent, that may change at once before the view counts as moving.
pub const MOTION_SHARE: RangeInclusive<u32> = 5..=90;
/// How long the motion marks stay hidden after the view stopped moving.
pub const MOTION_HOLD_MS: RangeInclusive<u32> = 0..=1000;
/// Layers per crosshair, kept small: each one is drawn on its own.
pub const MAX_LAYERS: usize = 16;
/// Layer sizes are smaller than the lines', so a layer at every limit, animated too,
/// stays inside `MAX_SCALED_REACH` without the scale cap: a cross reaches
/// 100 + 100 + 50 + 50, times keyframe scale 2, plus 150 + 150 offset.
/// Cross length and gap, circle radius.
pub const LAYER_SIZE: RangeInclusive<u32> = 0..=100;
/// Rectangle width and height.
pub const RECT_SIDE: RangeInclusive<u32> = 1..=200;
pub const LAYER_OFFSET: RangeInclusive<i32> = -150..=150;
/// Pixel art cells per side, and screen pixels per cell.
pub const GRID_SIDE: RangeInclusive<u32> = 1..=32;
pub const PIXEL_SIZE: RangeInclusive<u32> = 1..=8;
pub const MAX_KEYFRAMES: usize = 16;
/// Pixels an animated crosshair may draw per frame (see [`Crosshair::frame_pixels`]), so
/// a frame of any crosshair that plays takes a few milliseconds: the overlay thread also
/// polls the hotkeys. Typical animated crosshairs draw well under a tenth of it.
pub const MAX_FRAME_PIXELS: u64 = 1_000_000;
pub const LOOP_MS: RangeInclusive<u32> = 100..=10_000;
/// Added to the layer's offset and rotation, times its sizes.
pub const KEY_OFFSET: RangeInclusive<i32> = -150..=150;
pub const KEY_ROTATION: RangeInclusive<f32> = -720.0..=720.0;
pub const KEY_SCALE: RangeInclusive<f32> = 0.1..=2.0;

fn finite_or(v: f32, d: f32) -> f32 {
    if v.is_finite() { v } else { d }
}

fn clamp_to<T: PartialOrd + Copy>(v: T, r: &RangeInclusive<T>) -> T {
    if v < *r.start() {
        *r.start()
    } else if v > *r.end() {
        *r.end()
    } else {
        v
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Outline {
    pub enabled: bool,
    pub thickness: u32,
    pub color: Rgba,
    /// The color follows the background (see [`Crosshair::with_adaptive`]); its alpha stays.
    pub adaptive: bool,
}

impl Outline {
    /// Drawn width in pixels; 0 when off. `extent` and the renderer both use it,
    /// so the window always holds the full outline.
    pub fn width(&self) -> u32 {
        if self.enabled { self.thickness } else { 0 }
    }
}

impl Default for Outline {
    fn default() -> Self {
        Self { enabled: true, thickness: 1, color: [0, 0, 0, 255], adaptive: false }
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Lines {
    pub enabled: bool,
    pub length: u32,
    pub thickness: u32,
    pub gap: u32,
    /// Hide the top arm (T-style).
    pub t_style: bool,
    pub color: Rgba,
    /// The color follows the background (see [`Crosshair::with_adaptive`]); its alpha stays.
    pub adaptive: bool,
    pub outline: Outline,
}

impl Lines {
    /// Whether any line is drawn. The renderer, the shared centre and the editor's
    /// parity hint all go by this.
    pub fn visible(&self) -> bool {
        self.enabled && self.length > 0
    }
}

impl Default for Lines {
    fn default() -> Self {
        Self {
            enabled: true,
            length: 8,
            thickness: 2,
            gap: 4,
            t_style: false,
            color: [0, 255, 0, 255],
            adaptive: false,
            outline: Outline::default(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum DotShape {
    #[default]
    Square,
    Circle,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Dot {
    pub enabled: bool,
    pub size: u32,
    pub shape: DotShape,
    pub color: Rgba,
    /// The color follows the background (see [`Crosshair::with_adaptive`]); its alpha stays.
    pub adaptive: bool,
    pub outline: Outline,
}

impl Default for Dot {
    fn default() -> Self {
        Self {
            enabled: false,
            size: 2,
            shape: DotShape::Square,
            color: [0, 255, 0, 255],
            adaptive: false,
            outline: Outline::default(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Ring {
    pub enabled: bool,
    pub radius: u32,
    pub thickness: u32,
    pub color: Rgba,
    /// The color follows the background (see [`Crosshair::with_adaptive`]); its alpha stays.
    pub adaptive: bool,
    pub outline: Outline,
}

impl Default for Ring {
    fn default() -> Self {
        Self {
            enabled: false,
            radius: 12,
            thickness: 1,
            color: [0, 255, 0, 255],
            adaptive: false,
            outline: Outline { enabled: false, ..Outline::default() },
        }
    }
}

/// Movement feedback: the line gap grows by `amount` while a trigger is held.
/// Display only; the triggers are the movement keys and the fire key (`Hotkeys`).
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Spread {
    pub enabled: bool,
    pub amount: u32,
    pub on_move: bool,
    pub on_fire: bool,
}

impl Spread {
    /// Extra gap wanted now, in pixels.
    pub fn target(&self, moving: bool, firing: bool) -> f32 {
        let held = (self.on_move && moving) || (self.on_fire && firing);
        if self.enabled && held { self.amount as f32 } else { 0.0 }
    }
}

impl Default for Spread {
    fn default() -> Self {
        Self { enabled: false, amount: 6, on_move: true, on_fire: true }
    }
}

/// Arcs around the crosshair that light up toward loud sounds (see `sonar.rs`).
/// Global: it is about the audio, not the crosshair look.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Sonar {
    pub enabled: bool,
    /// Name of the output device to listen to; empty follows the Windows default.
    pub device: String,
    /// Higher lights up on sounds closer to the background level.
    pub sensitivity: u32,
    /// From the crosshair center to the middle of the arcs.
    pub radius: u32,
    /// Arc thickness.
    pub size: u32,
    pub color: Rgba,
}

impl Default for Sonar {
    fn default() -> Self {
        Self { enabled: false, device: String::new(), sensitivity: 50, radius: 60, size: 6, color: [255, 170, 0, 255] }
    }
}

/// When the motion lens hides its marks: while the camera moves the whole view changes,
/// so everything would be marked. Global, like the keys.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct MotionPause {
    /// While a movement key (`Hotkeys::movement`) is held.
    pub move_keys: bool,
    /// While one of these is held; key 0 is unused.
    pub keys: [Hotkey; 3],
    /// While the mouse moves (a low-level mouse hook counts its moves).
    pub mouse: bool,
    /// While more than `share` percent of the lens changed at once.
    pub auto: bool,
    pub share: u32,
    /// The marks stay hidden this long after the last trigger ended, while the
    /// previous frame catches up.
    pub hold_ms: u32,
}

impl Default for MotionPause {
    fn default() -> Self {
        Self { move_keys: false, keys: [Hotkey::default(); 3], mouse: false, auto: true, share: 30, hold_ms: 250 }
    }
}

impl MotionPause {
    /// Whether the marks are hidden at `now`. The arguments say which triggers are on:
    /// a movement key held, one of `keys` held, the mouse moved, most of the lens changed.
    /// `last` is when a chosen trigger was last on; it is updated here.
    pub fn hides(&self, move_keys: bool, keys: bool, mouse: bool, auto: bool, last: &mut Option<Instant>, now: Instant) -> bool {
        let on = (self.move_keys && move_keys) || keys || (self.mouse && mouse) || (self.auto && auto);
        if on {
            *last = Some(now);
        }
        last.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(self.hold_ms as u64)) || on
    }
}

/// Optional PNG drawn under the vector parts.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct ImageLayer {
    /// PNG file, base64. Empty = no image.
    pub png: String,
    pub scale: f32,
    /// Filled in by `sanitize` from the PNG header, never trusted from input.
    #[serde(skip)]
    pub size: (u32, u32),
}

impl Default for ImageLayer {
    fn default() -> Self {
        Self { png: String::new(), scale: 1.0, size: (0, 0) }
    }
}

impl ImageLayer {
    pub fn bytes(&self) -> Option<Vec<u8>> {
        if self.png.is_empty() { None } else { STANDARD.decode(&self.png).ok() }
    }

    /// Width and height from the PNG header, if the file is small enough to accept.
    fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
        if bytes.len() > MAX_IMAGE_BYTES || bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
            return None;
        }
        let be = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap());
        let (w, h) = (be(16), be(20));
        (w > 0 && h > 0 && w <= MAX_IMAGE_SIDE && h <= MAX_IMAGE_SIDE).then_some((w, h))
    }

    pub fn from_png(bytes: &[u8]) -> Result<Self, String> {
        let size = Self::png_size(bytes).ok_or(format!(
            "{} {MAX_IMAGE_SIDE}x{MAX_IMAGE_SIDE} px, {} KB.",
            t("PNG only, at most", "Nur PNG, höchstens"),
            MAX_IMAGE_BYTES / 1024
        ))?;
        tiny_skia::Pixmap::decode_png(bytes).map_err(|e| format!("{} {e}", t("Broken PNG:", "Defektes PNG:")))?;
        Ok(Self { png: STANDARD.encode(bytes), scale: 1.0, size })
    }
}

/// What a layer draws, with its sizes in pixels at scale 1.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(tag = "kind")]
pub enum Shape {
    /// Four arms around a gap, like the lines.
    Cross { length: u32, thickness: u32, gap: u32 },
    /// A filled circle `size` pixels across.
    Dot { size: u32 },
    Ring { radius: u32, thickness: u32 },
    /// Filled, `width` by `height` pixels.
    Rect { width: u32, height: u32 },
    /// Its own colors; the layer's color and outline do not apply.
    Pixels(PixelArt),
}

/// A small picture of `width` by `height` cells, each drawn as a `pixel` by `pixel`
/// square, centered on the layer.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct PixelArt {
    pub width: u32,
    pub height: u32,
    /// Screen pixels per cell side, at scale 1.
    pub pixel: u32,
    /// `width * height` RGBA cells (not premultiplied), row by row, base64: at most
    /// 4 KB, so share codes stay short. `sanitize` clears cells that do not fit the grid.
    pub cells: String,
}

impl Default for PixelArt {
    fn default() -> Self {
        Self { width: 8, height: 8, pixel: 2, cells: STANDARD.encode([0u8; 8 * 8 * 4]) }
    }
}

impl PixelArt {
    /// The cells as RGBA bytes, row by row; all clear if they do not fit the grid.
    /// Call on a sanitized grid only.
    pub fn rgba(&self) -> Vec<u8> {
        let n = self.width as usize * self.height as usize * 4;
        STANDARD.decode(&self.cells).ok().filter(|b| b.len() == n).unwrap_or_else(|| vec![0; n])
    }

    pub fn set_rgba(&mut self, rgba: &[u8]) {
        self.cells = STANDARD.encode(rgba);
    }

    /// Changes the grid size, keeping the cells that still fit, from the top left.
    pub fn resize(&mut self, width: u32, height: u32) {
        let (old, w) = (self.rgba(), self.width as usize);
        let mut cells = vec![0; width as usize * height as usize * 4];
        for y in 0..height.min(self.height) as usize {
            let n = width.min(self.width) as usize * 4;
            let (from, to) = (y * w * 4, y * width as usize * 4);
            cells[to..to + n].copy_from_slice(&old[from..from + n]);
        }
        (self.width, self.height) = (width, height);
        self.set_rgba(&cells);
    }
}

impl Shape {
    /// One of each kind, at its starting size.
    pub fn kinds() -> [Shape; 5] {
        [
            Shape::Cross { length: 6, thickness: 2, gap: 3 },
            Shape::Dot { size: 4 },
            Shape::Ring { radius: 10, thickness: 1 },
            Shape::Rect { width: 10, height: 4 },
            Shape::Pixels(PixelArt::default()),
        ]
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            Shape::Cross { .. } => t("Cross", "Kreuz"),
            Shape::Dot { .. } => t("Dot", "Punkt"),
            Shape::Ring { .. } => t("Circle", "Kreis"),
            Shape::Rect { .. } => t("Rectangle", "Rechteck"),
            Shape::Pixels(_) => t("Pixel art", "Pixelbild"),
        }
    }
}

/// A layer's pose at one moment of its animation, on top of the layer's own values.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Keyframe {
    /// From the loop start. Past the loop length it counts as the loop end (see
    /// [`Animation::time_of`]) but keeps its value, so a loop shortened for a moment
    /// and lengthened again keeps every keyframe where it was.
    pub at_ms: u32,
    /// Added to the layer's offset, in pixels at scale 1.
    pub offset_x: i32,
    pub offset_y: i32,
    /// Added to the layer's rotation, in degrees; 360 is a whole turn, not none.
    pub rotation: f32,
    /// Times the layer's sizes.
    pub scale: f32,
    /// Times the layer's opacity.
    pub opacity: f32,
}

impl Default for Keyframe {
    /// The layer as it is.
    fn default() -> Self {
        Self { at_ms: 0, offset_x: 0, offset_y: 0, rotation: 0.0, scale: 1.0, opacity: 1.0 }
    }
}

/// Keyframes of one layer, played in a loop wherever the layer shows. Only the shown
/// layer moves; the stored layer keeps its own values.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Animation {
    /// The time starts over after this.
    pub length_ms: u32,
    /// Eases in and out of every keyframe instead of moving at a constant speed.
    pub ease: bool,
    /// In any order, so editing a time never moves the selection.
    pub keyframes: Vec<Keyframe>,
}

impl Default for Animation {
    /// A gentle pulse, so turning it on shows at once that it plays.
    fn default() -> Self {
        Self { length_ms: 1000, ease: true, keyframes: vec![Keyframe::default(), Keyframe { at_ms: 500, scale: 1.5, ..Keyframe::default() }] }
    }
}

impl Animation {
    /// When keyframe `k` takes effect: its time, at most the loop length.
    pub fn time_of(&self, k: &Keyframe) -> u64 {
        k.at_ms.min(self.length_ms) as u64
    }

    /// The pose `t_ms` into the animation, looped: between the keyframes around that
    /// time, from the last one back to the first across the loop end, so a loop has no
    /// jump. One keyframe holds still; none is the layer as it is. `at_ms` is the time
    /// within the loop.
    pub fn pose(&self, t_ms: u64) -> Keyframe {
        let len = self.length_ms.max(1) as u64;
        let t = t_ms % len;
        let k = &self.keyframes;
        let at = |f: &&Keyframe| self.time_of(f);
        let (Some(first), Some(last)) = (k.iter().min_by_key(at), k.iter().max_by_key(at)) else {
            return Keyframe { at_ms: t as u32, ..Keyframe::default() };
        };
        let before = k.iter().filter(|f| self.time_of(f) <= t).max_by_key(at);
        let after = k.iter().filter(|f| self.time_of(f) > t).min_by_key(at);
        let (len, t) = (len as f32, t as f32);
        let (a, a_at) = before.map_or((last, self.time_of(last) as f32 - len), |f| (f, self.time_of(f) as f32));
        let (b, b_at) = after.map_or((first, self.time_of(first) as f32 + len), |f| (f, self.time_of(f) as f32));
        let f = if b_at > a_at { (t - a_at) / (b_at - a_at) } else { 0.0 };
        let f = if self.ease { f * f * (3.0 - 2.0 * f) } else { f };
        let mix = |x: f32, y: f32| x + (y - x) * f;
        Keyframe {
            at_ms: t as u32,
            offset_x: mix(a.offset_x as f32, b.offset_x as f32).round() as i32,
            offset_y: mix(a.offset_y as f32, b.offset_y as f32).round() as i32,
            rotation: mix(a.rotation, b.rotation),
            scale: mix(a.scale, b.scale),
            opacity: mix(a.opacity, b.opacity),
        }
    }

    fn sanitize(&mut self) {
        self.length_ms = clamp_to(self.length_ms, &LOOP_MS);
        self.keyframes.truncate(MAX_KEYFRAMES);
        for k in &mut self.keyframes {
            k.at_ms = k.at_ms.min(*LOOP_MS.end());
            k.offset_x = clamp_to(k.offset_x, &KEY_OFFSET);
            k.offset_y = clamp_to(k.offset_y, &KEY_OFFSET);
            // Clamped, not wrapped: a 0 to 360 keyframe pair is a whole turn.
            k.rotation = clamp_to(finite_or(k.rotation, 0.0), &KEY_ROTATION);
            k.scale = clamp_to(finite_or(k.scale, 1.0), &KEY_SCALE);
            k.opacity = finite_or(k.opacity, 1.0).clamp(0.0, 1.0);
        }
    }
}

/// An extra shape drawn over the lines, dot, ring and image; later layers lie on top.
/// Every layer is drawn on its own, then laid on with its opacity.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub shape: Shape,
    /// Fill and outline of the shape.
    pub color: Rgba,
    /// The color follows the background (see [`Crosshair::with_adaptive`]); its alpha stays.
    pub adaptive: bool,
    pub outline: Outline,
    /// From the crosshair center to the layer's center, in pixels at scale 1.
    /// Scales and turns with the whole crosshair.
    pub offset_x: i32,
    pub offset_y: i32,
    /// Degrees clockwise around the layer's own center, on top of the crosshair's.
    pub rotation: f32,
    pub opacity: f32,
    pub animation: Option<Animation>,
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            name: String::new(),
            visible: true,
            shape: Shape::kinds()[0].clone(),
            color: [255, 255, 255, 255],
            adaptive: false,
            outline: Outline::default(),
            offset_x: 0,
            offset_y: 0,
            rotation: 0.0,
            opacity: 1.0,
            animation: None,
        }
    }
}

impl Layer {
    /// Cross, dot and circle as a crosshair with only that part on, centered and
    /// unturned, so they draw and measure exactly like the lines, dot and ring.
    pub fn part(&self) -> Option<Crosshair> {
        let off = Crosshair { lines: Lines { enabled: false, ..Lines::default() }, ..Crosshair::default() };
        let (color, adaptive, outline) = (self.color, self.adaptive, self.outline);
        match self.shape {
            Shape::Cross { length, thickness, gap } => Some(Crosshair { lines: Lines { enabled: true, length, thickness, gap, t_style: false, color, adaptive, outline }, ..off }),
            Shape::Dot { size } => Some(Crosshair { dot: Dot { enabled: true, size, shape: DotShape::Circle, color, adaptive, outline }, ..off }),
            Shape::Ring { radius, thickness } => Some(Crosshair { ring: Ring { enabled: true, radius, thickness, color, adaptive, outline }, ..off }),
            Shape::Rect { .. } | Shape::Pixels(_) => None,
        }
    }

    /// Distance from the layer's center to its farthest pixel at scale 1, unturned.
    pub fn shape_reach(&self) -> u32 {
        match &self.shape {
            Shape::Rect { width, height } => (*width).max(*height).div_ceil(2) + self.outline.width(),
            Shape::Pixels(a) => (a.width.max(a.height) * a.pixel).div_ceil(2),
            _ => self.part().map_or(0, |c| c.reach()),
        }
    }

    /// Distance from the crosshair center to the layer's farthest pixel at scale 1,
    /// unturned, in any pose: every pose lies between two keyframes, so the largest
    /// keyframe covers it, and the pixmap keeps its size while the layer moves.
    fn reach(&self) -> u32 {
        let keys = self.animation.iter().flat_map(|a| &a.keyframes);
        std::iter::once(&Keyframe::default())
            .chain(keys)
            .map(|k| {
                let (x, y) = (self.offset_x + k.offset_x, self.offset_y + k.offset_y);
                x.unsigned_abs().max(y.unsigned_abs()) + self.shape_reach_at(k.scale)
            })
            .max()
            .unwrap_or(0)
    }

    /// `shape_reach` with the sizes times `s`, rounded as `scale_sizes` rounds them.
    fn shape_reach_at(&self, s: f32) -> u32 {
        if s == 1.0 {
            return self.shape_reach();
        }
        // Without the pixel art cells: only the sizes count, and this runs per keyframe.
        let shape = match &self.shape {
            Shape::Pixels(a) => Shape::Pixels(PixelArt { cells: String::new(), ..*a }),
            other => other.clone(),
        };
        let mut l = Layer { shape, outline: self.outline, ..Layer::default() };
        l.scale_sizes(s);
        l.shape_reach()
    }

    /// Every size times `s` in whole pixels; sizes that must not be 0 stay at least 1.
    fn scale_sizes(&mut self, s: f32) {
        let px = |v: &mut u32, min: u32| *v = ((*v as f32 * s).round() as u32).max(min);
        match &mut self.shape {
            Shape::Cross { length, thickness, gap } => {
                px(length, 0);
                px(gap, 0);
                px(thickness, 1);
            }
            Shape::Dot { size } => px(size, 1),
            Shape::Ring { radius, thickness } => {
                px(radius, 0);
                px(thickness, 1);
            }
            Shape::Rect { width, height } => {
                px(width, 1);
                px(height, 1);
            }
            Shape::Pixels(a) => px(&mut a.pixel, 1),
        }
        px(&mut self.outline.thickness, 1);
    }

    fn sanitize(&mut self) {
        truncate_chars(&mut self.name, 32);
        self.opacity = finite_or(self.opacity, 1.0).clamp(0.0, 1.0);
        self.rotation = finite_or(self.rotation, 0.0).rem_euclid(360.0);
        self.offset_x = clamp_to(self.offset_x, &LAYER_OFFSET);
        self.offset_y = clamp_to(self.offset_y, &LAYER_OFFSET);
        clamp_outline(&mut self.outline);
        match &mut self.shape {
            Shape::Cross { length, thickness, gap } => {
                *length = clamp_to(*length, &LAYER_SIZE);
                *gap = clamp_to(*gap, &LAYER_SIZE);
                *thickness = clamp_to(*thickness, &LINE_THICKNESS);
            }
            Shape::Dot { size } => *size = clamp_to(*size, &DOT_SIZE),
            Shape::Ring { radius, thickness } => {
                *radius = clamp_to(*radius, &LAYER_SIZE);
                *thickness = clamp_to(*thickness, &RING_THICKNESS);
            }
            Shape::Rect { width, height } => {
                *width = clamp_to(*width, &RECT_SIDE);
                *height = clamp_to(*height, &RECT_SIDE);
            }
            Shape::Pixels(a) => {
                a.width = clamp_to(a.width, &GRID_SIDE);
                a.height = clamp_to(a.height, &GRID_SIDE);
                a.pixel = clamp_to(a.pixel, &PIXEL_SIZE);
                // Cells that do not fit the grid are cleared.
                let cells = a.rgba();
                a.set_rgba(&cells);
            }
        }
        if let Some(a) = &mut self.animation {
            a.sanitize();
        }
    }
}

pub const MAX_IMAGE_SIDE: u32 = 256;
const MAX_IMAGE_BYTES: usize = 256 * 1024;
/// Largest share code or crosshair file accepted; an embedded image is the bulk of it.
pub const MAX_IMPORT_BYTES: usize = 1024 * 1024;

/// One crosshair design. This is what gets shared.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Crosshair {
    pub name: String,
    pub opacity: f32,
    /// Degrees, clockwise.
    pub rotation: f32,
    /// Size of the whole crosshair; offsets are not scaled.
    pub scale: f32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub lines: Lines,
    pub dot: Dot,
    pub ring: Ring,
    pub image: ImageLayer,
    /// Game executables (e.g. `cs2.exe`) that activate this profile, at most `MAX_GAMES`;
    /// empty ones (still being typed) match nothing. Not shared. Older configs and codes
    /// hold one as `game`.
    #[serde(alias = "game", deserialize_with = "one_or_many_games")]
    pub games: Vec<String>,
    /// The next / previous profile keys pass this profile by. Not shared.
    pub skip_cycle: bool,
    /// Switches straight to this profile (`Bind::Profile`); unbound by default. Not shared.
    pub hotkey: Hotkey,
    /// Older configs and codes: every color followed the background. `sanitize` turns
    /// this into each color's own `adaptive` flag and clears it; never written.
    #[serde(skip_serializing)]
    pub adaptive_color: bool,
    /// Hide the crosshair while aiming: the aim key (`Hotkeys::aim`) held, or toggled on.
    pub hide_while_aiming: bool,
    pub spread: Spread,
    /// This profile's own lens look; `None` uses the global one. Not shared.
    pub lenses: Option<LensLook>,
    /// Monitor device name for this profile (`\\.\DISPLAY2`); empty = `Config::monitor`.
    /// Not shared.
    pub monitor: String,
    /// Drawn over everything above, first to last. Older configs and codes have none.
    pub layers: Vec<Layer>,
}

impl Default for Crosshair {
    fn default() -> Self {
        Self {
            name: "Default".into(),
            opacity: 1.0,
            rotation: 0.0,
            scale: 1.0,
            offset_x: 0,
            offset_y: 0,
            lines: Lines::default(),
            dot: Dot::default(),
            ring: Ring::default(),
            image: ImageLayer::default(),
            games: Vec::new(),
            skip_cycle: false,
            hotkey: Hotkey::default(),
            adaptive_color: false,
            hide_while_aiming: false,
            spread: Spread::default(),
            lenses: None,
            monitor: String::new(),
            layers: Vec::new(),
        }
    }
}

/// Most games one profile can be bound to.
pub const MAX_GAMES: usize = 16;

/// `Crosshair::games`: a list, or a single name from before (empty for none).
fn one_or_many_games<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Games {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Games::deserialize(d)? {
        Games::One(g) => (!g.is_empty()).then_some(g).into_iter().collect(),
        Games::Many(v) => v,
    })
}

impl Crosshair {
    /// Whether `exe` (a file name like `cs2.exe`) is one of this profile's games, ignoring case.
    pub fn has_game(&self, exe: &str) -> bool {
        self.games.iter().any(|g| !g.is_empty() && g.eq_ignore_ascii_case(exe))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum KeyMode {
    #[default]
    Hold,
    Toggle,
}

/// Highest Windows virtual-key code; 0xFF is reserved.
pub const MAX_VK: u32 = 0xFE;

/// A key plus required modifiers. `key` is a Windows virtual-key code, 0 = unbound.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(from = "HotkeyRepr")]
pub struct Hotkey {
    pub key: u32,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Hotkey {
    pub const fn new(key: u32) -> Self {
        Self { key, ctrl: false, shift: false, alt: false }
    }
}

/// Older configs stored a bare key code.
#[derive(Deserialize)]
#[serde(untagged)]
enum HotkeyRepr {
    Plain(u32),
    Full {
        key: u32,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        alt: bool,
    },
}

impl From<HotkeyRepr> for Hotkey {
    fn from(r: HotkeyRepr) -> Self {
        match r {
            HotkeyRepr::Plain(key) => Hotkey::new(key),
            HotkeyRepr::Full { key, ctrl, shift, alt } => Hotkey { key, ctrl, shift, alt },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum LensShape {
    #[default]
    Circle,
    Rect,
}

/// How the zoom lens fills the pixels between screen pixels. Only the GPU path
/// smooths; the CPU fallback always shows sharp pixel blocks.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Smoothing {
    /// Sharp pixel blocks (nearest neighbour).
    #[default]
    Off,
    /// Pixel blocks with soft edges between them.
    SharpBilinear,
    Bilinear,
    /// Catmull-Rom, softer than none but crisper than bilinear.
    Bicubic,
    /// Pixel blocks, with FXAA smoothing their stair steps.
    Fxaa,
}

/// Where the zoom lens shows the magnified screen center.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum LensPosition {
    /// Over the screen center itself.
    #[default]
    Center,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl LensPosition {
    /// Direction from the screen center, -1, 0 or 1 on each axis.
    pub fn direction(self) -> (i32, i32) {
        match self {
            Self::Center => (0, 0),
            Self::TopLeft => (-1, -1),
            Self::TopRight => (1, -1),
            Self::BottomLeft => (-1, 1),
            Self::BottomRight => (1, 1),
        }
    }
}

/// Zoom, color inversion, filter or motion lens around the screen center.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Lens {
    pub shape: LensShape,
    /// Size of a circle.
    pub radius: u32,
    /// Size of a rectangle, from the center to its edges.
    pub half_width: u32,
    pub half_height: u32,
    /// Magnification; only the zoom lens uses it.
    pub factor: f32,
    /// What the zoom step key goes through; only the zoom lens uses it.
    pub steps: ZoomSteps,
    /// Only the zoom lens uses it.
    pub smoothing: Smoothing,
    /// Where the magnified image shows; only the zoom lens uses it.
    pub position: LensPosition,
    /// Gap to the monitor edges away from the center; only the zoom lens uses it.
    pub margin: u32,
    pub border: u32,
    pub border_color: Rgba,
    pub mode: KeyMode,
    pub key: Hotkey,
    /// Color of the marks; only the motion lens uses it.
    pub tint: Rgba,
    /// Higher marks smaller changes; only the motion lens uses it.
    pub sensitivity: u32,
}

impl Default for Lens {
    fn default() -> Self {
        Self {
            shape: LensShape::Circle,
            radius: 150,
            half_width: 240,
            half_height: 135,
            factor: 3.0,
            steps: ZoomSteps::default(),
            smoothing: Smoothing::Off,
            position: LensPosition::Center,
            margin: 20,
            border: 2,
            border_color: [255, 255, 255, 200],
            mode: KeyMode::Hold,
            key: Hotkey::default(),
            tint: [255, 0, 255, 255],
            sensitivity: 90,
        }
    }
}

/// Color vision deficiency the filter corrects for (daltonization): colors the
/// viewer confuses are shifted toward ones they tell apart.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum ColorVision {
    #[default]
    Normal,
    /// Red-weak or red-blind.
    Protan,
    /// Green-weak or green-blind, the most common.
    Deutan,
    /// Blue-yellow.
    Tritan,
}

/// Color adjustments of the filter lens. Applied in field order; neutral values
/// change nothing. `auto_levels` stretches the 1st to 99th brightness percentile
/// of the lens area to full range.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct ColorGrade {
    pub auto_levels: bool,
    pub contrast: f32,
    pub brightness: f32,
    /// Exponent on each channel: above 1 darkens the mid tones.
    pub gamma: f32,
    pub saturation: f32,
    /// Unsharp mask strength; GPU path only.
    pub sharpness: f32,
    /// Strength of the white outlines drawn along edges (Sobel on luma), 0 off; GPU path only.
    pub edges: f32,
    pub color_vision: ColorVision,
    /// Keeps colors near `highlight_hue` vivid and grays out the rest.
    pub highlight: bool,
    /// Hue in degrees: 0 red, 120 green, 240 blue.
    pub highlight_hue: f32,
    /// Hue range in degrees that stays vivid; it fades out over the same range again.
    pub highlight_width: f32,
}

impl ColorGrade {
    pub const NEUTRAL: Self = Self {
        auto_levels: false,
        contrast: 1.0,
        brightness: 0.0,
        gamma: 1.0,
        saturation: 1.0,
        sharpness: 0.0,
        edges: 0.0,
        color_vision: ColorVision::Normal,
        highlight: false,
        highlight_hue: 0.0,
        highlight_width: 40.0,
    };

    /// The tested looks, as (English name, German name, grade).
    pub fn presets() -> [(&'static str, &'static str, Self); 11] {
        let vision = |color_vision| Self { color_vision, ..Self::NEUTRAL };
        let auto = Self { auto_levels: true, ..Self::NEUTRAL };
        let fog = Self { gamma: 0.85, saturation: 1.5, ..auto };
        let dehaze = Self { gamma: 1.35, saturation: 1.3, ..auto };
        [
            ("Contrast", "Kontrast", auto),
            ("Fog", "Nebel", fog),
            ("Clarity", "Klarheit", Self { sharpness: 1.2, ..fog }),
            ("Dehaze", "Dunst weg", dehaze),
            ("Dehaze + sharpen", "Dunst weg + Schärfe", Self { sharpness: 1.2, ..dehaze }),
            ("Brighten", "Aufhellen", Self { gamma: 0.6, brightness: 0.05, ..Self::NEUTRAL }),
            ("Red-green aid (protan)", "Rot-Grün-Hilfe (Protan)", vision(ColorVision::Protan)),
            ("Red-green aid (deutan)", "Rot-Grün-Hilfe (Deutan)", vision(ColorVision::Deutan)),
            ("Blue-yellow aid (tritan)", "Blau-Gelb-Hilfe (Tritan)", vision(ColorVision::Tritan)),
            ("Highlight red", "Rot hervorheben", Self { highlight: true, ..Self::NEUTRAL }),
            ("Outlines", "Konturen", Self { edges: 0.6, ..auto }),
        ]
    }

    fn sanitize(&mut self) {
        let fix = |v: f32, r: &RangeInclusive<f32>, d: f32| if v.is_finite() { clamp_to(v, r) } else { d };
        self.contrast = fix(self.contrast, &CONTRAST, 1.0);
        self.brightness = fix(self.brightness, &BRIGHTNESS, 0.0);
        self.gamma = fix(self.gamma, &GAMMA, 1.0);
        self.saturation = fix(self.saturation, &SATURATION, 1.0);
        self.sharpness = fix(self.sharpness, &SHARPNESS, 0.0);
        self.edges = fix(self.edges, &EDGES, 0.0);
        self.highlight_hue = if self.highlight_hue.is_finite() { self.highlight_hue.rem_euclid(360.0) } else { 0.0 };
        self.highlight_width = fix(self.highlight_width, &HIGHLIGHT_WIDTH, 40.0);
    }
}

impl Default for ColorGrade {
    fn default() -> Self {
        Self::presets()[3].2
    }
}

/// How the four lenses look. Their keys and key modes are always the global ones
/// (`Config::zoom` and so on), so switching profiles never moves a key.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct LensLook {
    pub zoom: Lens,
    pub invert: Lens,
    pub filter: Lens,
    pub grade: ColorGrade,
    pub motion: Lens,
}

impl Default for LensLook {
    fn default() -> Self {
        Config::default().lenses()
    }
}

/// Everything a key can be bound to. A new binding needs: a variant in `ALL`, its slot
/// in `Config::hotkey_mut` and `Config::hotkeys`, its action in `overlay::hotkeys`,
/// a name in `gui::pages::bind_name` and a row on the Hotkeys tab. Key capture, the
/// specificity rule for shared keys (`input::matches`) and `Bind::sharing` then cover it.
/// Each profile's own key is a `Bind::Profile` outside `ALL`, listed by `Config::binds`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bind {
    ToggleCrosshair,
    NextProfile,
    PrevProfile,
    OpenSettings,
    Zoom,
    Invert,
    Filter,
    Motion,
    /// Steps the zoom magnification through `Lens::steps`.
    ZoomStep,
    /// Hides the motion lens marks while held (`MotionPause::keys`); no action of its own.
    MotionPause(u8),
    /// Lets the wheel zoom while held (`Hotkeys::zoom_wheel_hold`); no action of its own.
    ZoomWheelHold,
    /// Aiming, for `Crosshair::hide_while_aiming` (`Hotkeys::aim`).
    Aim,
    /// Forward, left, back, right (`Hotkeys::movement`); no action of their own.
    Move(u8),
    /// Firing (`Hotkeys::fire`); no action of its own.
    Fire,
    /// Switches `Sonar::enabled`, saved like a click in the settings window.
    ToggleSonar,
    /// Switches `Config::hide_from_capture`, saved like a click in the settings window.
    ToggleHideFromCapture,
    /// Switches to profile `i` (`Crosshair::hotkey`). Not in `ALL`: there is one per profile.
    Profile(usize),
}

impl Bind {
    pub const ALL: [Bind; 21] = [
        Bind::ToggleCrosshair,
        Bind::NextProfile,
        Bind::PrevProfile,
        Bind::OpenSettings,
        Bind::Zoom,
        Bind::Invert,
        Bind::Filter,
        Bind::Motion,
        Bind::ZoomStep,
        Bind::MotionPause(0),
        Bind::MotionPause(1),
        Bind::MotionPause(2),
        Bind::ZoomWheelHold,
        Bind::Aim,
        Bind::Move(0),
        Bind::Move(1),
        Bind::Move(2),
        Bind::Move(3),
        Bind::Fire,
        Bind::ToggleSonar,
        Bind::ToggleHideFromCapture,
    ];

    /// Held keys read without modifiers (movement, fire): Shift+W still moves.
    pub fn ignores_modifiers(self) -> bool {
        matches!(self, Bind::Move(_) | Bind::Fire)
    }

    /// The other bindings one press of `self`'s key in `binds` (as `Config::binds` gives
    /// them) also acts on: the same combo, or the same key at all when either side reads
    /// the key without modifiers. Allowed, only pointed out. Unbound keys share nothing;
    /// F8 and Ctrl+F8 do not share (see `input::matches`). A binding not in `binds` (a
    /// profile deleted meanwhile) shares nothing.
    pub fn sharing(self, binds: &[(Bind, Hotkey)]) -> Vec<Bind> {
        // The motion pause keys are read held, whatever the modifiers (overlay::run).
        let loose = |b: Bind| b.ignores_modifiers() || matches!(b, Bind::MotionPause(_));
        let Some(&(_, k)) = binds.iter().find(|(b, _)| *b == self) else { return vec![] };
        binds
            .iter()
            .filter(|&&(b, o)| b != self && k.key != 0 && o.key == k.key && (o == k || loose(b) || loose(self)))
            .map(|&(b, _)| b)
            .collect()
    }
}

/// Most magnifications the zoom step key goes through.
pub const MAX_ZOOM_STEPS: usize = 6;

/// The magnifications the zoom step key goes through: 1 to `MAX_ZOOM_STEPS` of them,
/// each in `ZOOM_FACTOR` in quarter steps. Stored as a plain list; `Lens::sanitize`
/// sorts it and drops doubles, the editor may leave it in any order meanwhile.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(from = "Vec<f32>", into = "Vec<f32>")]
pub struct ZoomSteps {
    values: [f32; MAX_ZOOM_STEPS],
    len: usize,
}

impl Default for ZoomSteps {
    fn default() -> Self {
        Self::from(vec![2.0, 4.0, 8.0])
    }
}

/// Takes the first `MAX_ZOOM_STEPS`; an empty list gives the default steps.
impl From<Vec<f32>> for ZoomSteps {
    fn from(v: Vec<f32>) -> Self {
        if v.is_empty() {
            return Self::default();
        }
        let mut s = Self { values: [0.0; MAX_ZOOM_STEPS], len: v.len().min(MAX_ZOOM_STEPS) };
        s.values[..s.len].copy_from_slice(&v[..s.len]);
        s
    }
}

impl From<ZoomSteps> for Vec<f32> {
    fn from(s: ZoomSteps) -> Self {
        s.values().to_vec()
    }
}

impl ZoomSteps {
    pub fn values(&self) -> &[f32] {
        &self.values[..self.len]
    }

    pub fn values_mut(&mut self) -> &mut [f32] {
        &mut self.values[..self.len]
    }

    /// Valid steps in rising order without doubles: rounded to quarters and clamped to
    /// `ZOOM_FACTOR`; broken ones (not finite) dropped.
    pub fn sorted(&self) -> Vec<f32> {
        let mut v: Vec<f32> = self.values().iter().filter(|v| v.is_finite()).map(|v| clamp_to((v * 4.0).round() / 4.0, &ZOOM_FACTOR)).collect();
        v.sort_by(f32::total_cmp);
        v.dedup();
        v
    }

    /// Appends `v`, if there is room.
    pub fn push(&mut self, v: f32) {
        if self.len < MAX_ZOOM_STEPS {
            self.values[self.len] = v;
            self.len += 1;
        }
    }

    /// Removes step `i`, never the last one left.
    pub fn remove(&mut self, i: usize) {
        if self.len > 1 && i < self.len {
            self.values.copy_within(i + 1..self.len, i);
            self.len -= 1;
            // Unused slots stay 0, so equal lists compare equal.
            self.values[self.len] = 0.0;
        }
    }
}

/// The step after `factor` among `steps` (in any order): the next larger one, after
/// the largest the smallest again.
pub fn next_zoom_step(factor: f32, steps: &ZoomSteps) -> f32 {
    let s = steps.sorted();
    s.iter().copied().find(|&v| v > factor + 0.01).or(s.first().copied()).unwrap_or(factor)
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Hotkeys {
    pub toggle_crosshair: Hotkey,
    pub next_profile: Hotkey,
    pub prev_profile: Hotkey,
    pub open_settings: Hotkey,
    pub zoom_step: Hotkey,
    /// While bound, the wheel zooms only while this is held; otherwise the program in
    /// front gets the wheel. No action of its own.
    pub zoom_wheel_hold: Hotkey,
    /// Aiming down sights, for `Crosshair::hide_while_aiming`. Global like every key; whether
    /// it hides the crosshair is up to each profile.
    pub aim: Hotkey,
    /// Hold: aiming while the aim key is held. Toggle: each press starts or ends aiming.
    pub aim_mode: KeyMode,
    /// Forward, left, back, right: the movement spread and the motion lens pause read
    /// these. Modifiers are dropped when bound, so sprinting still counts as moving.
    pub movement: [Hotkey; 4],
    /// Firing, for the movement spread.
    pub fire: Hotkey,
    pub toggle_sonar: Hotkey,
    pub toggle_hide_from_capture: Hotkey,
}

/// W, A, S, D.
pub const DEFAULT_MOVEMENT: [Hotkey; 4] = [Hotkey::new(0x57), Hotkey::new(0x41), Hotkey::new(0x53), Hotkey::new(0x44)];
/// Mouse Left.
pub const DEFAULT_FIRE: Hotkey = Hotkey::new(0x01);

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            toggle_crosshair: Hotkey::new(0x77), // F8
            next_profile: Hotkey::new(0x76),     // F7
            prev_profile: Hotkey::new(0x75),     // F6
            open_settings: Hotkey::new(0x78),    // F9
            zoom_step: Hotkey::default(),
            zoom_wheel_hold: Hotkey::default(),
            aim: Hotkey::new(0x02), // Mouse Right
            aim_mode: KeyMode::Hold,
            movement: DEFAULT_MOVEMENT,
            fire: DEFAULT_FIRE,
            toggle_sonar: Hotkey::default(),
            toggle_hide_from_capture: Hotkey::default(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Language {
    #[default]
    System,
    English,
    German,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Config {
    pub profiles: Vec<Crosshair>,
    pub active: usize,
    pub zoom: Lens,
    pub invert: Lens,
    pub filter: Lens,
    pub grade: ColorGrade,
    /// Marks what changed since the previous frame; GPU path only.
    pub motion: Lens,
    pub motion_pause: MotionPause,
    /// How long the lenses take to fade in and out.
    pub lens_fade_ms: u32,
    /// A new magnification glides in instead of jumping. Only the shown value moves.
    pub smooth_zoom: bool,
    /// The mouse wheel changes the magnification while the zoom lens is on.
    pub zoom_wheel: bool,
    /// Ask GitHub for a newer release at startup. Off unless the user turns it on.
    pub check_updates: bool,
    pub hotkeys: Hotkeys,
    /// Hide the crosshair from OBS, screenshots and other capture.
    pub hide_from_capture: bool,
    /// Show the overlay only while a game assigned to a profile has focus.
    pub only_in_games: bool,
    /// Show the profile name for a moment when a hotkey, the tray or a game switches profiles.
    pub profile_toast: bool,
    /// How long that name shows, fade included ([`PROFILE_TOAST_MS`]).
    pub profile_toast_ms: u32,
    /// Where to go once no game from a profile is in front any more, after a game switched
    /// profiles: `None` back to the profile before the game, else this profile.
    pub after_game: Option<usize>,
    pub sonar: Sonar,
    /// Monitor device name (`\\.\DISPLAY2`); empty = primary.
    pub monitor: String,
    /// While a game bound to a profile is in front, the overlay goes to the game's monitor.
    pub follow_game_monitor: bool,
    /// Programs already told why the overlay may fail over them (exclusive fullscreen,
    /// run as administrator); each is told once. Lowercase exe names.
    pub hinted_exes: Vec<String>,
    pub language: Language,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            profiles: vec![Crosshair::default()],
            active: 0,
            zoom: Lens { key: Hotkey::new(0x06), ..Lens::default() }, // Mouse 5
            invert: Lens { radius: 100, factor: 1.0, border: 0, mode: KeyMode::Toggle, ..Lens::default() },
            filter: Lens { shape: LensShape::Rect, factor: 1.0, border: 0, mode: KeyMode::Toggle, ..Lens::default() },
            grade: ColorGrade::default(),
            motion: Lens { radius: 200, factor: 1.0, border: 0, mode: KeyMode::Toggle, ..Lens::default() },
            motion_pause: MotionPause::default(),
            lens_fade_ms: 80,
            smooth_zoom: true,
            zoom_wheel: true,
            check_updates: false,
            hotkeys: Hotkeys::default(),
            hide_from_capture: false,
            only_in_games: false,
            profile_toast: true,
            profile_toast_ms: 1000,
            after_game: None,
            sonar: Sonar::default(),
            monitor: String::new(),
            follow_game_monitor: false,
            hinted_exes: Vec::new(),
            language: Language::System,
        }
    }
}

fn clamp_outline(o: &mut Outline) {
    o.thickness = clamp_to(o.thickness, &OUTLINE);
}

fn clamp_key(h: &mut Hotkey) {
    if h.key > MAX_VK {
        *h = Hotkey::default();
    }
}

impl Crosshair {
    pub fn sanitize(&mut self) {
        truncate_chars(&mut self.name, 64);
        self.games.truncate(MAX_GAMES);
        self.games.iter_mut().for_each(|g| truncate_chars(g, 260));
        clamp_key(&mut self.hotkey);
        truncate_chars(&mut self.monitor, 64);
        self.opacity = finite_or(self.opacity, 1.0).clamp(0.0, 1.0);
        self.rotation = finite_or(self.rotation, 0.0).rem_euclid(360.0);
        self.scale = clamp_to(finite_or(self.scale, 1.0), &SCALE);
        self.offset_x = clamp_to(self.offset_x, &OFFSET);
        self.offset_y = clamp_to(self.offset_y, &OFFSET);
        if std::mem::take(&mut self.adaptive_color) {
            self.each_color(|_, adaptive, _| *adaptive = true);
        }
        let l = &mut self.lines;
        l.length = clamp_to(l.length, &LINE_LENGTH);
        l.thickness = clamp_to(l.thickness, &LINE_THICKNESS);
        l.gap = clamp_to(l.gap, &LINE_GAP);
        self.spread.amount = clamp_to(self.spread.amount, &SPREAD);
        clamp_outline(&mut l.outline);
        self.dot.size = clamp_to(self.dot.size, &DOT_SIZE);
        clamp_outline(&mut self.dot.outline);
        self.ring.radius = clamp_to(self.ring.radius, &RING_RADIUS);
        self.ring.thickness = clamp_to(self.ring.thickness, &RING_THICKNESS);
        clamp_outline(&mut self.ring.outline);
        if let Some(l) = &mut self.lenses {
            l.zoom.sanitize();
            l.invert.sanitize();
            l.filter.sanitize();
            l.grade.sanitize();
            l.motion.sanitize();
        }
        let img = &mut self.image;
        img.scale = clamp_to(finite_or(img.scale, 1.0), &IMAGE_SCALE);
        match img.bytes().as_deref().and_then(ImageLayer::png_size) {
            Some(size) => img.size = size,
            None => *img = ImageLayer::default(),
        }
        self.layers.truncate(MAX_LAYERS);
        self.layers.iter_mut().for_each(Layer::sanitize);
        // Scale may only enlarge a crosshair up to about the reach an unscaled one can have,
        // so a hostile share code cannot blow up the texture.
        let reach = self.reach() as f32;
        if reach * self.scale > MAX_SCALED_REACH {
            self.scale = (MAX_SCALED_REACH / reach).max(1.0).min(self.scale);
        }
    }

    /// Distance from the center to the farthest drawn pixel at scale 1, without rotation
    /// or the crosshair's offset (layer offsets count).
    fn reach(&self) -> u32 {
        let lines = self.lines.gap + self.lines.length + self.lines.thickness + self.lines.outline.width();
        let ring = self.ring.radius + self.ring.thickness + self.ring.outline.width();
        let dot = self.dot.size + self.dot.outline.width();
        let image = (self.image.size.0.max(self.image.size.1) as f32 * self.image.scale / 2.0).ceil() as u32;
        let layers = self.layers.iter().map(Layer::reach).max().unwrap_or(0);
        lines.max(ring).max(dot).max(image).max(layers)
    }

    /// Half the side of a square that holds the whole crosshair, offset included.
    pub fn extent(&self) -> i32 {
        // Rotation can push a corner out by up to sqrt(2).
        let r = (self.reach() as f32 * self.scale * 1.42).ceil() as i32 + 2;
        r + self.offset_x.abs().max(self.offset_y.abs())
    }

    /// The crosshair as drawn, every size times `scale` in whole pixels, with scale 1.
    /// Sizes that must not be 0 stay at least 1.
    pub fn scaled(&self) -> Crosshair {
        let mut c = self.clone();
        let s = std::mem::replace(&mut c.scale, 1.0);
        if s == 1.0 {
            return c;
        }
        let px = |v: &mut u32, min: u32| *v = ((*v as f32 * s).round() as u32).max(min);
        let l = &mut c.lines;
        px(&mut l.length, 0);
        px(&mut l.gap, 0);
        px(&mut l.thickness, 1);
        px(&mut c.dot.size, 1);
        px(&mut c.ring.radius, 1);
        px(&mut c.ring.thickness, 1);
        for o in [&mut c.lines.outline, &mut c.dot.outline, &mut c.ring.outline] {
            px(&mut o.thickness, 1);
        }
        c.image.scale *= s;
        let shift = |v: &mut i32| *v = (*v as f32 * s).round() as i32;
        for l in &mut c.layers {
            l.scale_sizes(s);
            shift(&mut l.offset_x);
            shift(&mut l.offset_y);
            for k in l.animation.iter_mut().flat_map(|a| &mut a.keyframes) {
                shift(&mut k.offset_x);
                shift(&mut k.offset_y);
            }
        }
        c
    }

    /// Whether a shown layer moves: one with at least two keyframes, in a crosshair small
    /// enough to redraw for every frame (see [`MAX_FRAME_PIXELS`]). A bigger one holds its
    /// first pose; its values stay as they are.
    pub fn animated(&self) -> bool {
        self.layers.iter().any(|l| l.visible && l.animation.as_ref().is_some_and(|a| a.keyframes.len() > 1)) && self.frame_pixels() <= MAX_FRAME_PIXELS
    }

    /// Pixels one frame draws: the whole texture, and each shown layer's own pixmap in
    /// its largest pose. Measured on the scaled crosshair, so it gives the same before
    /// and after [`Crosshair::scaled`].
    pub fn frame_pixels(&self) -> u64 {
        let c = self.scaled();
        let square = |ext: u32| (2 * ext as u64 + 1).pow(2);
        let layer = |l: &Layer| {
            let keys = l.animation.iter().flat_map(|a| &a.keyframes).map(|k| l.shape_reach_at(k.scale));
            let reach = keys.chain([l.shape_reach()]).max().unwrap_or(0);
            square((reach as f32 * 1.42).ceil() as u32 + 2)
        };
        square(c.extent() as u32) + c.layers.iter().filter(|l| l.visible).map(layer).sum::<u64>()
    }

    /// The crosshair as shown `t_ms` into its layer animations, the animations resolved.
    /// Display only: never store it.
    pub fn at(&self, t_ms: u64) -> Crosshair {
        let mut c = self.clone();
        for l in &mut c.layers {
            let Some(a) = l.animation.take() else { continue };
            let p = a.pose(t_ms);
            l.offset_x += p.offset_x;
            l.offset_y += p.offset_y;
            l.rotation += p.rotation;
            l.opacity *= p.opacity;
            l.scale_sizes(p.scale);
        }
        c
    }

    /// Every color with its `adaptive` flag and whether it is an outline: lines, dot,
    /// ring and layers (a pixel art layer's color is unused).
    fn each_color(&mut self, mut f: impl FnMut(&mut Rgba, &mut bool, bool)) {
        let parts = [
            (&mut self.lines.color, &mut self.lines.adaptive, &mut self.lines.outline),
            (&mut self.dot.color, &mut self.dot.adaptive, &mut self.dot.outline),
            (&mut self.ring.color, &mut self.ring.adaptive, &mut self.ring.outline),
        ];
        for (color, adaptive, outline) in parts.into_iter().chain(self.layers.iter_mut().map(|l| (&mut l.color, &mut l.adaptive, &mut l.outline))) {
            f(color, adaptive, false);
            f(&mut outline.color, &mut outline.adaptive, true);
        }
    }

    /// Whether any drawn color follows the background, so the overlay has to measure it.
    /// A part turned off, an outline turned off or a pixel art layer does not count.
    pub fn adaptive(&self) -> bool {
        let parts = [(self.lines.visible(), self.lines.adaptive, self.lines.outline), (self.dot.enabled, self.dot.adaptive, self.dot.outline), (self.ring.enabled, self.ring.adaptive, self.ring.outline)];
        let layers = self.layers.iter().filter(|l| l.visible && !matches!(l.shape, Shape::Pixels(_))).map(|l| (true, l.adaptive, l.outline));
        parts.into_iter().chain(layers).any(|(on, a, o)| on && (a || (o.enabled && o.adaptive)))
    }

    /// The crosshair as shown over the background: every adaptive fill color takes `fill`,
    /// every adaptive outline `outline` (see `render::Tone`), each keeping its own alpha.
    /// Display only: never store it.
    pub fn with_adaptive(&self, fill: [u8; 3], outline: [u8; 3]) -> Crosshair {
        let mut c = self.clone();
        c.each_color(|color, adaptive, is_outline| {
            if *adaptive {
                color[..3].copy_from_slice(if is_outline { &outline } else { &fill });
            }
        });
        c
    }

    /// The color the eye reads as the crosshair's: the lines, else the dot, else the
    /// ring, else the first shown layer.
    pub fn main_color(&self) -> Rgba {
        if self.lines.visible() {
            self.lines.color
        } else if self.dot.enabled {
            self.dot.color
        } else if let Some(l) = self.layers.iter().find(|l| l.visible && !matches!(l.shape, Shape::Pixels(_))).filter(|_| !self.ring.enabled) {
            l.color
        } else {
            self.ring.color
        }
    }

    /// The crosshair as it leaves this machine: the game binding and the lens look are personal.
    /// Also applied to whatever comes in.
    pub fn shareable(&self) -> Crosshair {
        Crosshair { games: Vec::new(), skip_cycle: false, hotkey: Hotkey::default(), lenses: None, monitor: String::new(), ..self.clone() }
    }

    pub fn to_share_code(&self) -> String {
        let json = serde_json::to_vec(&self.shareable()).expect("crosshair serializes");
        format!("{SHARE_PREFIX}{}", URL_SAFE_NO_PAD.encode(json))
    }

    /// Accepts a share code, a Counter-Strike crosshair code or plain JSON.
    pub fn from_share_code(code: &str) -> Result<Self, String> {
        let code = code.trim();
        if code.len() > MAX_IMPORT_BYTES {
            return Err(t("Code is too long.", "Code ist zu lang.").into());
        }
        if code.starts_with("CS") {
            let mut c = crate::cs_code::decode(code)?;
            c.sanitize();
            return Ok(c);
        }
        let json = match code.strip_prefix(SHARE_PREFIX) {
            Some(b64) => URL_SAFE_NO_PAD.decode(b64.trim()).map_err(|e| format!("{} {e}", t("Invalid code:", "Ungültiger Code:")))?,
            None if code.starts_with('{') => code.as_bytes().to_vec(),
            None => return Err(format!("{} {SHARE_PREFIX}, CSGO- {} CS", t("The code must start with", "Der Code muss beginnen mit"), t("or", "oder"))),
        };
        let c: Crosshair = serde_json::from_slice(&json).map_err(|e| format!("{} {e}", t("Invalid crosshair:", "Ungültiges Crosshair:")))?;
        let mut c = c.shareable();
        c.sanitize();
        Ok(c)
    }
}

fn truncate_chars(s: &mut String, max: usize) {
    if let Some((i, _)) = s.char_indices().nth(max) {
        s.truncate(i);
    }
}

impl Lens {
    /// Half width and half height of the shape.
    pub fn half(&self) -> (u32, u32) {
        match self.shape {
            LensShape::Circle => (self.radius, self.radius),
            LensShape::Rect => (self.half_width, self.half_height),
        }
    }

    fn sanitize(&mut self) {
        self.radius = clamp_to(self.radius, &LENS_RADIUS);
        self.half_width = clamp_to(self.half_width, &LENS_RADIUS);
        self.half_height = clamp_to(self.half_height, &LENS_RADIUS);
        self.factor = if self.factor.is_finite() { clamp_to(self.factor, &ZOOM_FACTOR) } else { 2.0 };
        self.steps = ZoomSteps::from(self.steps.sorted());
        self.border = clamp_to(self.border, &LENS_BORDER);
        self.margin = clamp_to(self.margin, &LENS_MARGIN);
        self.sensitivity = clamp_to(self.sensitivity, &MOTION_SENSITIVITY);
    }
}

impl Config {
    pub fn sanitize(&mut self) {
        self.profiles.truncate(MAX_PROFILES);
        if self.profiles.is_empty() {
            self.profiles.push(Crosshair::default());
        }
        self.profiles.iter_mut().for_each(Crosshair::sanitize);
        self.active = self.active.min(self.profiles.len() - 1);
        self.after_game = self.after_game.filter(|&i| i < self.profiles.len());
        self.zoom.sanitize();
        self.invert.sanitize();
        self.filter.sanitize();
        self.grade.sanitize();
        self.motion.sanitize();
        let p = &mut self.motion_pause;
        p.share = clamp_to(p.share, &MOTION_SHARE);
        p.hold_ms = clamp_to(p.hold_ms, &MOTION_HOLD_MS);
        self.lens_fade_ms = clamp_to(self.lens_fade_ms, &LENS_FADE_MS);
        self.profile_toast_ms = clamp_to(self.profile_toast_ms, &PROFILE_TOAST_MS);
        let s = &mut self.sonar;
        s.sensitivity = clamp_to(s.sensitivity, &SONAR_SENSITIVITY);
        s.radius = clamp_to(s.radius, &SONAR_RADIUS);
        s.size = clamp_to(s.size, &SONAR_SIZE);
        truncate_chars(&mut s.device, 256);
        for b in Bind::ALL {
            clamp_key(self.hotkey_mut(b));
        }
        truncate_chars(&mut self.monitor, 64);
        self.hinted_exes.truncate(MAX_HINTED);
        self.hinted_exes.iter_mut().for_each(|e| truncate_chars(e, 260));
    }

    /// The one place that knows where each binding is stored.
    pub fn hotkey_mut(&mut self, b: Bind) -> &mut Hotkey {
        let h = &mut self.hotkeys;
        match b {
            Bind::ToggleCrosshair => &mut h.toggle_crosshair,
            Bind::NextProfile => &mut h.next_profile,
            Bind::PrevProfile => &mut h.prev_profile,
            Bind::OpenSettings => &mut h.open_settings,
            Bind::Zoom => &mut self.zoom.key,
            Bind::Invert => &mut self.invert.key,
            Bind::Filter => &mut self.filter.key,
            Bind::Motion => &mut self.motion.key,
            Bind::ZoomStep => &mut h.zoom_step,
            Bind::MotionPause(i) => &mut self.motion_pause.keys[i as usize],
            Bind::ZoomWheelHold => &mut h.zoom_wheel_hold,
            Bind::Aim => &mut h.aim,
            Bind::Move(i) => &mut h.movement[i as usize],
            Bind::Fire => &mut h.fire,
            Bind::ToggleSonar => &mut h.toggle_sonar,
            Bind::ToggleHideFromCapture => &mut h.toggle_hide_from_capture,
            // Callers check the index: profiles come and go.
            Bind::Profile(i) => &mut self.profiles[i].hotkey,
        }
    }

    /// Every binding with its key: `Bind::ALL` in order, then each profile's own key.
    pub fn binds(&self) -> Vec<(Bind, Hotkey)> {
        let profiles = self.profiles.iter().enumerate().map(|(i, p)| (Bind::Profile(i), p.hotkey));
        Bind::ALL.into_iter().zip(self.hotkeys()).chain(profiles).collect()
    }

    /// Every key of [`Config::binds`]: what the overlay samples and matches presses against.
    pub fn all_keys(&self) -> Vec<Hotkey> {
        self.binds().into_iter().map(|(_, k)| k).collect()
    }

    /// Every binding, in `Bind::ALL` order (the overlay reads this every tick, so
    /// no clone). `every_binding_has_its_own_slot` checks it against `hotkey_mut`.
    pub fn hotkeys(&self) -> [Hotkey; Bind::ALL.len()] {
        let (h, p) = (&self.hotkeys, &self.motion_pause.keys);
        [h.toggle_crosshair, h.next_profile, h.prev_profile, h.open_settings, self.zoom.key, self.invert.key, self.filter.key, self.motion.key, h.zoom_step, p[0], p[1], p[2], h.zoom_wheel_hold, h.aim, h.movement[0], h.movement[1], h.movement[2], h.movement[3], h.fire, h.toggle_sonar, h.toggle_hide_from_capture]
    }

    /// Appends `c` and makes it the active profile.
    pub fn add_profile(&mut self, c: Crosshair) {
        self.profiles.push(c);
        self.active = self.profiles.len() - 1;
    }

    /// Inserts `c` at `i` and makes it the active profile. `after_game` keeps its profile.
    pub fn insert_profile(&mut self, i: usize, c: Crosshair) {
        self.profiles.insert(i, c);
        self.active = i;
        if let Some(a) = &mut self.after_game && *a >= i {
            *a += 1;
        }
    }

    /// Removes profile `i` (never the last one) and keeps the same profile active,
    /// or its neighbour when `i` was the active one. `after_game` keeps its profile,
    /// or goes back to "previous" when that one is removed.
    pub fn remove_profile(&mut self, i: usize) {
        if self.profiles.len() <= 1 || i >= self.profiles.len() {
            return;
        }
        self.profiles.remove(i);
        if self.active > i {
            self.active -= 1;
        }
        self.active = self.active.min(self.profiles.len() - 1);
        self.after_game = match self.after_game {
            Some(a) if a == i => None,
            Some(a) if a > i => Some(a - 1),
            a => a,
        };
    }

    /// Appends the profiles of `other` as far as room is left ([`MAX_PROFILES`]); everything
    /// else stays, the active profile too. Returns how many were added.
    pub fn add_profiles_of(&mut self, other: Config) -> usize {
        let room = MAX_PROFILES.saturating_sub(self.profiles.len());
        let before = self.profiles.len();
        self.profiles.extend(other.profiles.into_iter().take(room));
        self.profiles.len() - before
    }

    /// Swaps profiles `a` and `b` (both in range); the same profiles stay active and
    /// chosen for `after_game`.
    pub fn swap_profiles(&mut self, a: usize, b: usize) {
        self.profiles.swap(a, b);
        for i in [Some(&mut self.active), self.after_game.as_mut()].into_iter().flatten() {
            *i = if *i == a { b } else if *i == b { a } else { *i };
        }
    }

    /// The profile the next (`forward`) or previous profile key goes to: the nearest one
    /// that is not passed by (`Crosshair::skip_cycle`), else the active one.
    pub fn cycled_profile(&self, forward: bool) -> usize {
        let n = self.profiles.len();
        (1..n).map(|k| if forward { (self.active + k) % n } else { (self.active + n - k) % n }).find(|&i| !self.profiles[i].skip_cycle).unwrap_or(self.active)
    }

    /// The monitor the overlay goes on: the game's (`game`, the monitor of a bound game in
    /// front) if it is to be followed, else the active profile's own, else the global one.
    pub fn monitor_for<'a>(&'a self, game: Option<&'a str>) -> &'a str {
        let own = &self.crosshair().monitor;
        match game {
            Some(g) if self.follow_game_monitor => g,
            _ if !own.is_empty() => own,
            _ => &self.monitor,
        }
    }

    pub fn crosshair(&self) -> &Crosshair {
        &self.profiles[self.active]
    }

    /// The lenses in use: the active profile's own look if it has one, else the
    /// global look, with the global keys and key modes either way.
    pub fn lenses(&self) -> LensLook {
        let global = LensLook { zoom: self.zoom, invert: self.invert, filter: self.filter, grade: self.grade, motion: self.motion };
        let Some(mut own) = self.crosshair().lenses else { return global };
        for (o, g) in [(&mut own.zoom, &global.zoom), (&mut own.invert, &global.invert), (&mut own.filter, &global.filter), (&mut own.motion, &global.motion)] {
            (o.key, o.mode) = (g.key, g.mode);
        }
        own
    }

    /// Stores an edited [`Config::lenses`]: keys and key modes globally, the look
    /// where it came from (the active profile or the global one).
    pub fn set_lenses(&mut self, look: LensLook) {
        for (g, l) in [(&mut self.zoom, &look.zoom), (&mut self.invert, &look.invert), (&mut self.filter, &look.filter), (&mut self.motion, &look.motion)] {
            (g.key, g.mode) = (l.key, l.mode);
        }
        match &mut self.profiles[self.active].lenses {
            Some(own) => *own = look,
            None => (self.zoom, self.invert, self.filter, self.grade, self.motion) = (look.zoom, look.invert, look.filter, look.grade, look.motion),
        }
    }

    pub fn path() -> PathBuf {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into());
        base.join("OpenCrosshair").join("config.json")
    }

    /// A missing file gives the defaults. A broken or unreadable one also does, after
    /// a copy is kept (see [`keep_broken`]). Also says whether a config file existed,
    /// and where the copy of a broken one is.
    pub fn load() -> (Self, bool, Option<PathBuf>) {
        Self::load_from(&Self::path())
    }

    fn load_from(path: &Path) -> (Self, bool, Option<PathBuf>) {
        let (mut cfg, broken) = match read_retrying(path) {
            Ok(bytes) => match Self::parse(&bytes) {
                Ok(cfg) => (cfg, None),
                Err(_) => (Config::default(), keep_broken(path, &local_stamp())),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Config::sanitized_default(), false, None),
            Err(e) => {
                // Still unreadable: run on defaults, but try to keep a copy first,
                // since the next autosave replaces the file.
                eprintln!("reading config failed: {e}");
                (Config::default(), keep_broken(path, &local_stamp()))
            }
        };
        cfg.sanitize();
        (cfg, true, broken)
    }

    /// Reads a whole config from a file the user picked or a kept copy: size capped,
    /// migrated like the own file and sanitized, since it may come from anywhere.
    pub fn read_file(path: &Path) -> Result<Self, String> {
        let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
        if len > MAX_CONFIG_BYTES {
            return Err(t("The file is too large for settings.", "Die Datei ist zu groß für Einstellungen.").into());
        }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        // Every field has a default, so any JSON object would read as a fresh config; one
        // without profiles (a single crosshair, a wrong file) is no settings file.
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if !value["profiles"].as_array().is_some_and(|p| !p.is_empty()) {
            return Err(t("This is no OpenCrosshair settings file (it has no profiles).", "Das ist keine OpenCrosshair-Einstellungsdatei (sie hat keine Profile).").into());
        }
        let mut cfg = Self::parse(&bytes).map_err(|e| e.to_string())?;
        cfg.sanitize();
        Ok(cfg)
    }

    /// Reads a config file. The motion highlight used to be a switch of the global filter
    /// look (`"grade": {"motion": true}`) that showed inside the filter lens; that becomes
    /// the motion lens on the filter's key, shape and size. A profile's own look drops it.
    fn parse(bytes: &[u8]) -> serde_json::Result<Self> {
        let mut cfg: Config = serde_json::from_slice(bytes)?;
        let old: serde_json::Value = serde_json::from_slice(bytes)?;
        if old["grade"]["motion"] == true {
            let f = cfg.filter;
            cfg.motion = Lens { shape: f.shape, radius: f.radius, half_width: f.half_width, half_height: f.half_height, mode: f.mode, key: f.key, ..cfg.motion };
        }
        Ok(cfg)
    }

    fn sanitized_default() -> Self {
        let mut cfg = Config::default();
        cfg.sanitize();
        cfg
    }

    /// Writes to a temp file first so a crash never leaves a half-written config.
    /// The app saves through `Shared::save_pending`, which runs one save at a time.
    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        std::fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)
    }
}

pub const MAX_PROFILES: usize = 500;
/// Most programs remembered in `Config::hinted_exes`; later ones are not told.
pub const MAX_HINTED: usize = 200;
/// Copies of broken configs kept beside it; older ones are removed.
const BROKEN_KEPT: usize = 5;
/// The most a config file read by [`Config::read_file`] may have: 500 profiles with images fit.
const MAX_CONFIG_BYTES: u64 = 256 * 1024 * 1024;

/// Keeps a copy of the unreadable config at `path` beside it as
/// `config.broken-<stamp>.json`, unless the newest copy has the same bytes (each start on
/// the same broken file would push the older copies out), and removes all but the newest
/// [`BROKEN_KEPT`] copies. Returns the copy, or `None` if none could be made.
fn keep_broken(path: &Path, stamp: &str) -> Option<PathBuf> {
    let dir = path.parent()?;
    let mut copies: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("config.broken-") && n.ends_with(".json")))
        .collect();
    // The stamp has a fixed width, so the names sort by time.
    copies.sort();
    let bytes = std::fs::read(path).ok();
    let kept = match copies.last() {
        Some(newest) if bytes.is_some() && std::fs::read(newest).ok() == bytes => Some(newest.clone()),
        _ => {
            let to = dir.join(format!("config.broken-{stamp}.json"));
            let copied = std::fs::copy(path, &to).is_ok();
            if copied && !copies.contains(&to) {
                copies.push(to.clone());
            }
            copied.then_some(to)
        }
    };
    for old in &copies[..copies.len().saturating_sub(BROKEN_KEPT)] {
        let _ = std::fs::remove_file(old);
    }
    kept
}

/// The local time as `YYYYMMDD-HHMMSS`.
fn local_stamp() -> String {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Reads a file, retrying for about a second while something (a virus scanner,
/// a sync tool) holds it open. A missing file is reported at once.
fn read_retrying(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut tries = 0;
    loop {
        match std::fs::read(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && tries < 10 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

/// Built-in starting points, offered as "add from template".
pub fn presets() -> Vec<Crosshair> {
    let green = [0, 255, 0, 255];
    let cyan = [0, 255, 255, 255];
    let off = Outline { enabled: false, ..Outline::default() };
    let base = |name: &str| Crosshair { name: name.into(), ..Crosshair::default() };
    vec![
        base("Classic"),
        Crosshair { lines: Lines { length: 5, thickness: 1, gap: 2, color: cyan, ..Lines::default() }, ..base("Small precise") },
        Crosshair {
            lines: Lines { enabled: false, ..Lines::default() },
            dot: Dot { enabled: true, size: 4, shape: DotShape::Circle, color: [255, 40, 40, 255], ..Dot::default() },
            ..base("Red dot")
        },
        Crosshair { dot: Dot { enabled: true, ..Dot::default() }, lines: Lines { gap: 3, ..Lines::default() }, ..base("Cross + dot") },
        Crosshair { lines: Lines { t_style: true, ..Lines::default() }, ..base("T-shape") },
        Crosshair { rotation: 45.0, lines: Lines { gap: 3, length: 7, ..Lines::default() }, ..base("X") },
        Crosshair {
            lines: Lines { enabled: false, ..Lines::default() },
            dot: Dot { enabled: true, size: 2, color: green, ..Dot::default() },
            ring: Ring { enabled: true, radius: 14, thickness: 2, color: green, adaptive: false, outline: Outline::default() },
            ..base("Circle dot")
        },
        Crosshair {
            lines: Lines { length: 60, thickness: 1, gap: 6, color: [0, 0, 0, 255], outline: off, ..Lines::default() },
            dot: Dot { enabled: true, size: 2, color: [255, 0, 0, 255], outline: off, ..Dot::default() },
            ..base("Sniper")
        },
        Crosshair {
            lines: Lines { length: 4, thickness: 2, gap: 8, color: [255, 0, 255, 255], ..Lines::default() },
            ring: Ring { enabled: true, radius: 20, thickness: 1, color: [255, 0, 255, 160], ..Ring::default() },
            ..base("Shotgun")
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_code_roundtrip_and_clamp() {
        let mut c = Crosshair::default();
        c.name = "Test".into();
        c.lines.length = 42;
        c.ring.enabled = true;
        c.games = vec!["secret.exe".into()];
        let back = Crosshair::from_share_code(&c.to_share_code()).unwrap();
        assert_eq!(back, Crosshair { games: Vec::new(), ..c }, "game binding is not shared");

        // Hostile values get clamped, garbage is rejected.
        let evil = r#"{"lines":{"length":4000000000,"thickness":0},"opacity":7.0,"image":{"png":"bm90IGEgcG5n"}}"#;
        let e = Crosshair::from_share_code(evil).unwrap();
        assert_eq!((e.lines.length, e.lines.thickness, e.opacity), (MAX_LEN, 1, 1.0));
        assert!(e.image.png.is_empty(), "non-PNG image is dropped");
        assert!(Crosshair::from_share_code("OCH1:!!!").is_err());
        assert!(Crosshair::from_share_code("hello").is_err());
    }

    #[test]
    fn scale_cannot_blow_up_a_huge_crosshair() {
        let mut c = Crosshair { scale: 3.0, ..Crosshair::default() };
        (c.lines.gap, c.lines.length, c.lines.thickness) = (MAX_LEN, MAX_LEN, MAX_THICK);
        c.sanitize();
        assert!(c.scale < 3.0, "scale capped: {}", c.scale);
        assert!(c.reach() as f32 * c.scale <= MAX_SCALED_REACH + 0.5);
        let mut small = Crosshair { scale: 3.0, ..Crosshair::default() };
        small.sanitize();
        assert_eq!(small.scale, 3.0, "a normal crosshair keeps its scale");
    }

    #[test]
    fn an_old_share_code_without_scale_loads_at_full_size() {
        // Written before `scale` existed.
        let old = format!("{SHARE_PREFIX}{}", URL_SAFE_NO_PAD.encode(r#"{"name":"Old","rotation":0.0,"offset_x":3,"lines":{"gap":2}}"#));
        let c = Crosshair::from_share_code(&old).unwrap();
        assert_eq!((c.name.as_str(), c.scale, c.offset_x, c.lines.gap), ("Old", 1.0, 3, 2));
        let c = Crosshair { scale: 2.5, ..c };
        assert_eq!(Crosshair::from_share_code(&c.to_share_code()).unwrap().scale, 2.5, "scale is shared");
    }

    #[test]
    fn removing_a_profile_keeps_the_active_one_selected() {
        let mut cfg = Config::default();
        for n in ["B", "C"] {
            cfg.add_profile(Crosshair { name: n.into(), ..Crosshair::default() });
        }
        cfg.active = 2; // "C"
        cfg.remove_profile(0);
        assert_eq!(cfg.crosshair().name, "C", "removing one before it keeps C active");
        cfg.remove_profile(1); // C itself
        assert_eq!(cfg.crosshair().name, "B");
        cfg.remove_profile(0);
        assert_eq!(cfg.profiles.len(), 1, "the last profile stays");
    }

    #[test]
    fn cycling_passes_marked_profiles_by() {
        let mut cfg = Config::default();
        for n in ["B", "C", "D"] {
            cfg.add_profile(Crosshair { name: n.into(), ..Crosshair::default() });
        }
        cfg.active = 0;
        cfg.profiles[1].skip_cycle = true;
        assert_eq!(cfg.cycled_profile(true), 2, "B passed by");
        assert_eq!(cfg.cycled_profile(false), 3, "wraps around backwards");
        cfg.active = 1; // a passed profile picked by hand still cycles on
        assert_eq!((cfg.cycled_profile(true), cfg.cycled_profile(false)), (2, 0));
        cfg.profiles.iter_mut().for_each(|p| p.skip_cycle = true);
        assert_eq!(cfg.cycled_profile(true), 1, "all passed: stays");
    }

    #[test]
    fn moving_a_profile_keeps_what_is_active_and_after_a_game() {
        let mut cfg = Config::default();
        cfg.add_profile(Crosshair { name: "B".into(), ..Crosshair::default() });
        cfg.add_profile(Crosshair { name: "C".into(), ..Crosshair::default() });
        (cfg.active, cfg.after_game) = (1, Some(2));
        cfg.swap_profiles(1, 2);
        assert_eq!((cfg.crosshair().name.as_str(), cfg.after_game), ("B", Some(1)));
        assert_eq!(cfg.profiles[cfg.after_game.unwrap()].name, "C");
    }

    #[test]
    fn the_profile_after_a_game_follows_inserts_and_removals() {
        let mut cfg = Config::default();
        for n in ["B", "C"] {
            cfg.add_profile(Crosshair { name: n.into(), ..Crosshair::default() });
        }
        cfg.after_game = Some(1); // "B"
        cfg.insert_profile(1, Crosshair { name: "A2".into(), ..Crosshair::default() });
        assert_eq!((cfg.after_game, cfg.crosshair().name.as_str()), (Some(2), "A2"));
        cfg.remove_profile(0);
        assert_eq!(cfg.after_game, Some(1), "still B");
        cfg.remove_profile(1);
        assert_eq!(cfg.after_game, None, "B gone: back to the previous profile");
        cfg.after_game = Some(7);
        cfg.sanitize();
        assert_eq!(cfg.after_game, None, "out of range");
    }

    #[test]
    fn a_briefly_locked_config_is_read_not_replaced() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = std::env::temp_dir().join(format!("och-lock-test-{}.json", std::process::id()));
        std::fs::write(&path, r#"{"profiles":[{"name":"Mine"}]}"#).unwrap();
        // Exclusive open, like a virus scanner holding the file for a moment.
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(lock);
        });
        let (cfg, existed, broken) = Config::load_from(&path);
        release.join().unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(existed && broken.is_none());
        assert_eq!(cfg.profiles[0].name, "Mine");
    }

    #[test]
    fn a_broken_config_is_kept_under_a_dated_name_and_only_the_newest_five_stay() {
        let dir = std::env::temp_dir().join(format!("och-broken-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let names = || {
            let mut n: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n != "config.json").collect();
            n.sort();
            n
        };
        for day in 1..=6 {
            std::fs::write(&path, format!("broken {day}")).unwrap();
            let kept = keep_broken(&path, &format!("202601{day:02}-120000")).unwrap();
            assert_eq!(std::fs::read_to_string(kept).unwrap(), format!("broken {day}"));
        }
        assert_eq!(names(), (2..=6).map(|d| format!("config.broken-202601{d:02}-120000.json")).collect::<Vec<_>>(), "the oldest went");
        // The same broken file again keeps no second copy.
        let again = keep_broken(&path, "20260107-120000").unwrap();
        assert!(again.ends_with("config.broken-20260106-120000.json"));
        assert_eq!(names().len(), 5);
        // A broken config loads the defaults and names its copy.
        std::fs::write(&path, "{ not json").unwrap();
        let (cfg, existed, broken) = Config::load_from(&path);
        assert!(existed && cfg == Config::sanitized_default());
        assert_eq!(std::fs::read_to_string(broken.unwrap()).unwrap(), "{ not json");
        assert_eq!(names().len(), 5);
        // Restoring it still fails; a good file reads.
        assert!(Config::read_file(&path).is_err());
        std::fs::write(&path, r#"{"profiles":[{"name":"Back"}],"active":9}"#).unwrap();
        let back = Config::read_file(&path).unwrap();
        assert_eq!((back.profiles[0].name.as_str(), back.active), ("Back", 0), "sanitized");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn exported_settings_read_back_whole_and_add_only_their_profiles() {
        let mut cfg = Config::default();
        cfg.profiles[0].games = vec!["cs2.exe".into()];
        cfg.profiles[0].hotkey = Hotkey::new(0x70);
        cfg.profiles[0].lenses = Some(cfg.lenses());
        cfg.profiles.push(Crosshair { name: "B".into(), ..Crosshair::default() });
        cfg.hotkeys.aim = Hotkey::new(0x71);
        cfg.sanitize();
        let path = std::env::temp_dir().join(format!("och-export-test-{}.json", std::process::id()));
        std::fs::write(&path, serde_json::to_vec_pretty(&cfg).unwrap()).unwrap();
        let back = Config::read_file(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(back.as_ref(), Ok(&cfg), "games, own lenses and keys come back");
        std::fs::write(&path, serde_json::to_vec(&Crosshair::default()).unwrap()).unwrap();
        assert!(Config::read_file(&path).is_err(), "a crosshair file is no settings file");
        std::fs::write(&path, "{}").unwrap();
        assert!(Config::read_file(&path).is_err());
        std::fs::remove_file(&path).unwrap();

        let mut mine = Config { active: 0, zoom_wheel: false, ..Config::default() };
        assert_eq!(mine.add_profiles_of(back.unwrap()), 2);
        assert_eq!(mine.profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Default", "Default", "B"]);
        assert_eq!((mine.active, mine.zoom_wheel, mine.hotkeys.aim), (0, false, Config::default().hotkeys.aim), "own settings stay");
        let full = Config { profiles: vec![Crosshair::default(); MAX_PROFILES - 1], ..Config::default() };
        assert_eq!(mine.add_profiles_of(full), MAX_PROFILES - 3, "up to the limit");
        assert_eq!(mine.profiles.len(), MAX_PROFILES);
    }

    #[test]
    fn the_game_monitor_wins_when_followed_then_the_profile_one_then_the_global_one() {
        let mut cfg = Config { monitor: "G".into(), ..Config::default() };
        assert_eq!(cfg.monitor_for(Some("Game")), "G", "not followed");
        cfg.profiles[0].monitor = "P".into();
        assert_eq!(cfg.monitor_for(None), "P");
        cfg.follow_game_monitor = true;
        assert_eq!(cfg.monitor_for(Some("Game")), "Game");
        assert_eq!(cfg.monitor_for(None), "P", "no game in front");
        // Configs from before have neither field.
        let old = Config::parse(br#"{"monitor":"G","profiles":[{"name":"A"}]}"#).unwrap();
        assert_eq!((old.monitor_for(Some("Game")), old.follow_game_monitor), ("G", false));
    }

    #[test]
    fn a_missing_config_gives_the_defaults() {
        let (cfg, existed, broken) = Config::load_from(&std::env::temp_dir().join("och-does-not-exist.json"));
        assert!(!existed && broken.is_none());
        assert_eq!(cfg, { let mut d = Config::default(); d.sanitize(); d });
    }

    #[test]
    fn sanitize_keeps_every_value_a_slider_can_show() {
        // A slider clamps what it draws; if sanitize allowed more, merely viewing a
        // profile would rewrite it. Both sides use these ranges, checked at their ends.
        let mut c = Crosshair::default();
        let o = Outline { thickness: *OUTLINE.end(), ..Outline::default() };
        c.rotation = 359.5;
        c.lines = Lines { length: *LINE_LENGTH.end(), thickness: *LINE_THICKNESS.end(), gap: *LINE_GAP.end(), outline: o, ..Lines::default() };
        c.dot = Dot { size: *DOT_SIZE.end(), outline: o, ..Dot::default() };
        c.ring = Ring { radius: *RING_RADIUS.end(), thickness: *RING_THICKNESS.end(), outline: o, ..Ring::default() };
        let at = |shape| Layer { shape, outline: o, rotation: 359.5, offset_x: *LAYER_OFFSET.start(), offset_y: *LAYER_OFFSET.end(), ..Layer::default() };
        c.layers = vec![
            at(Shape::Cross { length: *LAYER_SIZE.end(), thickness: *LINE_THICKNESS.end(), gap: *LAYER_SIZE.end() }),
            at(Shape::Dot { size: *DOT_SIZE.end() }),
            at(Shape::Ring { radius: *LAYER_SIZE.end(), thickness: *RING_THICKNESS.end() }),
            at(Shape::Rect { width: *RECT_SIDE.end(), height: *RECT_SIDE.start() }),
            at(Shape::Pixels(PixelArt { width: *GRID_SIDE.end(), height: *GRID_SIDE.start(), pixel: *PIXEL_SIZE.end(), cells: STANDARD.encode([7u8; 32 * 4]) })),
        ];
        let k = |at_ms, offset_x, offset_y, rotation, scale| Keyframe { at_ms, offset_x, offset_y, rotation, scale, opacity: 1.0 };
        let keys = vec![k(0, *KEY_OFFSET.start(), *KEY_OFFSET.end(), *KEY_ROTATION.start(), *KEY_SCALE.start()), k(*LOOP_MS.end(), *KEY_OFFSET.end(), 0, *KEY_ROTATION.end(), *KEY_SCALE.end())];
        c.layers[0].animation = Some(Animation { length_ms: *LOOP_MS.end(), ease: true, keyframes: keys });
        let before = c.clone();
        c.sanitize();
        assert_eq!(c, before);
        assert!(ROTATION.contains(&c.rotation));

        let end = *LENS_RADIUS.end();
        let mut lens = Lens { radius: end, half_width: end, half_height: end, border: *LENS_BORDER.end(), margin: *LENS_MARGIN.end(), sensitivity: *MOTION_SENSITIVITY.end(), ..Lens::default() };
        let before = lens;
        lens.sanitize();
        assert_eq!(lens, before);

        let sonar = Sonar { sensitivity: *SONAR_SENSITIVITY.end(), radius: *SONAR_RADIUS.end(), size: *SONAR_SIZE.end(), ..Sonar::default() };
        let motion_pause = MotionPause { share: *MOTION_SHARE.end(), hold_ms: *MOTION_HOLD_MS.end(), ..MotionPause::default() };
        let mut cfg = Config { sonar: sonar.clone(), motion_pause, profile_toast_ms: *PROFILE_TOAST_MS.end(), ..Config::default() };
        cfg.sanitize();
        assert_eq!((cfg.sonar.clone(), cfg.motion_pause, cfg.profile_toast_ms), (sonar, motion_pause, *PROFILE_TOAST_MS.end()));
        cfg.profile_toast_ms = *PROFILE_TOAST_MS.start();
        cfg.sanitize();
        assert_eq!(cfg.profile_toast_ms, *PROFILE_TOAST_MS.start());
    }

    #[test]
    fn old_configs_and_codes_load_without_layers() {
        let cfg: Config = serde_json::from_str(r#"{"profiles":[{"name":"Old","lines":{"gap":2}}]}"#).unwrap();
        assert!(cfg.profiles[0].layers.is_empty());
        let old = format!("{SHARE_PREFIX}{}", URL_SAFE_NO_PAD.encode(r#"{"name":"Old","scale":1.5}"#));
        assert!(Crosshair::from_share_code(&old).unwrap().layers.is_empty());
    }

    #[test]
    fn an_old_adaptive_profile_makes_every_color_adaptive_and_codes_carry_the_flags() {
        let mut cfg: Config = serde_json::from_str(r#"{"profiles":[{"name":"Old","adaptive_color":true,"layers":[{"shape":{"kind":"Dot","size":3}}]}]}"#).unwrap();
        cfg.sanitize();
        let c = &cfg.profiles[0];
        assert!(c.lines.adaptive && c.lines.outline.adaptive && c.dot.adaptive && c.ring.outline.adaptive);
        assert!(c.layers[0].adaptive && c.layers[0].outline.adaptive);
        assert!(!c.adaptive_color, "turned into the flags");
        assert!(!serde_json::to_string(c).unwrap().contains("adaptive_color"), "never written again");
        let old = format!("{SHARE_PREFIX}{}", URL_SAFE_NO_PAD.encode(r#"{"name":"Old","adaptive_color":true}"#));
        assert!(Crosshair::from_share_code(&old).unwrap().ring.adaptive, "an old code too");
        let plain = format!("{SHARE_PREFIX}{}", URL_SAFE_NO_PAD.encode(r#"{"name":"Old","lines":{"gap":2}}"#));
        assert!(!Crosshair::from_share_code(&plain).unwrap().adaptive(), "an old code without it has none");
        let mut c = Crosshair::default();
        c.dot.outline.adaptive = true;
        assert!(!c.adaptive(), "the dot is off, so nothing to measure");
        c.dot.enabled = true;
        let back = Crosshair::from_share_code(&c.to_share_code()).unwrap();
        assert!(back.dot.outline.adaptive && !back.dot.adaptive && back.adaptive());
        c.dot.outline.enabled = false;
        assert!(!c.adaptive(), "nor with its outline off");
    }

    #[test]
    fn layers_are_shared() {
        let c = Crosshair {
            layers: vec![
                Layer { name: "Ring".into(), shape: Shape::Ring { radius: 20, thickness: 2 }, offset_x: -7, rotation: 30.0, opacity: 0.5, animation: Some(Animation::default()), ..Layer::default() },
                Layer { visible: false, shape: Shape::Rect { width: 9, height: 3 }, color: [255, 0, 0, 128], ..Layer::default() },
            ],
            ..Crosshair::default()
        };
        assert_eq!(Crosshair::from_share_code(&c.to_share_code()).unwrap(), c);
    }

    #[test]
    fn layers_are_clamped_and_cannot_blow_up_the_texture() {
        let huge = Layer {
            name: "x".repeat(100),
            shape: Shape::Cross { length: u32::MAX, thickness: u32::MAX, gap: u32::MAX },
            outline: Outline { thickness: u32::MAX, ..Outline::default() },
            offset_x: i32::MIN,
            offset_y: i32::MAX,
            rotation: f32::NAN,
            opacity: 9.0,
            ..Layer::default()
        };
        let wild = Keyframe { at_ms: u32::MAX, offset_x: i32::MAX, offset_y: i32::MIN, rotation: f32::INFINITY, scale: 1e9, opacity: -3.0 };
        let huge = Layer { animation: Some(Animation { length_ms: 0, ease: true, keyframes: vec![wild; 40] }), ..huge };
        let mut c = Crosshair { scale: *SCALE.end(), layers: vec![huge; 40], ..Crosshair::default() };
        c.sanitize();
        assert_eq!(c.layers.len(), MAX_LAYERS);
        let a = c.layers[0].animation.as_ref().unwrap();
        assert_eq!((a.length_ms, a.keyframes.len()), (*LOOP_MS.start(), MAX_KEYFRAMES));
        let k = Keyframe { at_ms: *LOOP_MS.end(), offset_x: *KEY_OFFSET.end(), offset_y: *KEY_OFFSET.start(), rotation: 0.0, scale: *KEY_SCALE.end(), opacity: 0.0 };
        assert_eq!(a.keyframes[0], k);
        let l = &c.layers[0];
        assert_eq!(l.shape, Shape::Cross { length: *LAYER_SIZE.end(), thickness: *LINE_THICKNESS.end(), gap: *LAYER_SIZE.end() });
        assert_eq!((l.offset_x, l.offset_y, l.rotation, l.opacity), (*LAYER_OFFSET.start(), *LAYER_OFFSET.end(), 0.0, 1.0));
        assert_eq!((l.outline.thickness, l.name.chars().count()), (*OUTLINE.end(), 32));
        assert!(c.reach() as f32 * c.scale <= MAX_SCALED_REACH + 0.5, "scale capped: {}", c.scale);
        assert!(c.reach() as f32 <= MAX_SCALED_REACH, "a layer at every limit fits unscaled");
        assert!(!c.animated(), "too big to redraw for every frame: {} px", c.frame_pixels());
    }

    #[test]
    fn pixel_art_keeps_its_cells_only_when_they_fit_the_grid() {
        let mut art = PixelArt { width: 2, height: 1, ..PixelArt::default() };
        art.set_rgba(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let shared = Crosshair { layers: vec![Layer { shape: Shape::Pixels(art.clone()), ..Layer::default() }], ..Crosshair::default() };
        assert_eq!(Crosshair::from_share_code(&shared.to_share_code()).unwrap(), shared, "pixel art is shared");
        let mut l = Layer { shape: Shape::Pixels(PixelArt { width: 999, height: 0, pixel: 99, ..art.clone() }), ..Layer::default() };
        l.sanitize();
        let Shape::Pixels(a) = &l.shape else { unreachable!() };
        assert_eq!((a.width, a.height, a.pixel), (*GRID_SIDE.end(), 1, *PIXEL_SIZE.end()));
        assert_eq!(a.rgba(), vec![0; 32 * 4], "cells of another size are cleared");
        art.resize(3, 2);
        assert_eq!(art.rgba(), [[1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0], [0; 12]].concat(), "kept from the top left");
        art.resize(1, 1);
        assert_eq!(art.rgba(), [1, 2, 3, 4]);
    }

    #[test]
    fn an_animation_moves_between_keyframes_and_loops_without_a_jump() {
        let key = |at_ms, offset_x, scale| Keyframe { at_ms, offset_x, scale, ..Keyframe::default() };
        // Out of order on purpose: the order in the list does not count.
        let a = Animation { length_ms: 1000, ease: false, keyframes: vec![key(500, 10, 2.0), key(0, 0, 1.0)] };
        assert_eq!(a.pose(0), key(0, 0, 1.0), "on a keyframe: exactly it");
        assert_eq!(a.pose(500), key(500, 10, 2.0));
        assert_eq!(a.pose(250), key(250, 5, 1.5), "half way");
        assert_eq!(a.pose(750), key(750, 5, 1.5), "after the last keyframe back toward the first");
        assert_eq!(a.pose(1000), a.pose(0), "the loop starts over");
        assert_eq!(a.pose(3250), a.pose(250));
        // Not starting at 0: before the first keyframe it comes from the last.
        let late = Animation { keyframes: vec![key(200, 0, 1.0), key(600, 8, 1.0)], ..a.clone() };
        // From 8 at 600 to 0 at 1200 (the 200 of the next loop): time 0 is 1000, 400 of 600 ms on.
        assert_eq!(late.pose(0).offset_x, 3);
        let eased = Animation { ease: true, ..a.clone() };
        assert_eq!(eased.pose(250).offset_x, 5, "ease meets linear half way");
        assert!(eased.pose(100).scale < a.pose(100).scale, "and is slower near a keyframe");
        let one = Animation { keyframes: vec![key(300, 7, 0.5)], ..a.clone() };
        assert_eq!((one.pose(0).offset_x, one.pose(900).scale), (7, 0.5), "one keyframe holds still");
        let none = Animation { keyframes: vec![], ..a.clone() };
        assert_eq!(none.pose(400), Keyframe { at_ms: 400, ..Keyframe::default() }, "no keyframe: the layer as it is");

        // A loop shortened past a keyframe ends on it, and keeps it for when it grows again.
        let mut short = Animation { length_ms: 300, ..a.clone() };
        short.sanitize();
        assert_eq!(short.keyframes[0].at_ms, 500, "kept");
        assert_eq!(short.pose(299).offset_x, 10, "reached at the end of the shorter loop");
        short.length_ms = 1000;
        short.sanitize();
        assert_eq!(short, a, "back as it was");
    }

    #[test]
    fn a_shown_pose_changes_only_the_copy() {
        let key = |at_ms, offset_x, rotation, scale, opacity| Keyframe { at_ms, offset_x, offset_y: 0, rotation, scale, opacity };
        let animation = Animation { length_ms: 1000, ease: false, keyframes: vec![key(0, 0, 0.0, 1.0, 1.0), key(500, 20, 90.0, 2.0, 0.5)] };
        let moving = Layer { shape: Shape::Rect { width: 4, height: 2 }, offset_x: 3, rotation: 10.0, opacity: 0.8, animation: Some(animation), ..Layer::default() };
        let still = Layer { shape: Shape::Dot { size: 3 }, ..Layer::default() };
        let c = Crosshair { layers: vec![moving, still.clone()], ..Crosshair::default() };
        assert!(c.animated());
        let shown = c.at(500);
        let l = &shown.layers[0];
        assert_eq!((l.offset_x, l.rotation, l.opacity, &l.shape), (23, 100.0, 0.4, &Shape::Rect { width: 8, height: 4 }));
        assert!(l.animation.is_none() && shown.layers[1] == still && !shown.animated());
        assert_eq!(c.layers[0].offset_x, 3, "the stored layer keeps its values");
        let hidden = Crosshair { layers: vec![Layer { visible: false, ..c.layers[0].clone() }], ..c.clone() };
        assert!(!hidden.animated(), "a hidden layer does not redraw anything");
    }

    #[test]
    fn only_a_crosshair_quick_to_redraw_plays() {
        let pulse = Layer { shape: Shape::Dot { size: 6 }, animation: Some(Animation::default()), ..Layer::default() };
        let mut c = Crosshair { layers: vec![pulse; MAX_LAYERS], ..Crosshair::default() };
        c.sanitize();
        assert!(c.animated() && c.frame_pixels() * 10 < MAX_FRAME_PIXELS, "small pulsing layers play: {}", c.frame_pixels());
        // As large as sanitize allows: it holds its first pose and keeps every value.
        c.scale = *SCALE.end();
        (c.lines.length, c.lines.gap) = (*LINE_LENGTH.end(), *LINE_GAP.end());
        c.sanitize();
        let kept = c.clone();
        assert!(!c.animated() && c.frame_pixels() > MAX_FRAME_PIXELS);
        c.sanitize();
        assert_eq!(c, kept);
        assert_eq!(c.frame_pixels(), c.scaled().frame_pixels(), "the same verdict as drawn");
    }

    #[test]
    fn lines_are_visible_only_when_on_and_long() {
        assert!(Lines::default().visible());
        assert!(!Lines { enabled: false, ..Lines::default() }.visible());
        assert!(!Lines { length: 0, ..Lines::default() }.visible());
    }

    #[test]
    fn spread_wants_its_amount_only_while_a_chosen_trigger_is_held() {
        let s = Spread { enabled: true, amount: 5, on_move: true, on_fire: false };
        assert_eq!(s.target(true, false), 5.0);
        assert_eq!(s.target(false, true), 0.0, "firing is not a trigger here");
        assert_eq!(s.target(false, false), 0.0);
        assert_eq!(Spread { enabled: false, ..s }.target(true, true), 0.0, "off");
    }

    #[test]
    fn a_disabled_outline_has_no_width() {
        assert_eq!(Outline { enabled: false, thickness: 3, ..Outline::default() }.width(), 0);
        assert_eq!(Outline { enabled: true, thickness: 3, ..Outline::default() }.width(), 3);
    }

    #[test]
    fn shareable_drops_only_the_personal_parts() {
        let c = Crosshair { name: "Mine".into(), games: vec!["cs2.exe".into()], skip_cycle: true, hotkey: Hotkey::new(0x70), lenses: Some(LensLook::default()), monitor: "\\\\.\\DISPLAY2".into(), ..Crosshair::default() };
        assert_eq!(c.shareable(), Crosshair { games: Vec::new(), skip_cycle: false, hotkey: Hotkey::default(), lenses: None, monitor: String::new(), ..c.clone() });
        let code = Crosshair::from_share_code(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(code, c.shareable(), "nothing personal comes in either");
    }

    #[test]
    fn a_single_game_from_before_loads_as_a_list() {
        let cfg = Config::parse(br#"{"profiles":[{"name":"A","game":""},{"name":"B","game":"cs2.exe"},{"name":"C","games":["a.exe","b.exe"]}]}"#).unwrap();
        let games: Vec<_> = cfg.profiles.iter().map(|p| p.games.clone()).collect();
        assert_eq!(games, [vec![], vec!["cs2.exe".to_string()], vec!["a.exe".into(), "b.exe".into()]]);
        assert!(cfg.profiles[2].has_game("B.EXE") && !cfg.profiles[0].has_game(""));
        // An old share code carries `"game": ""` (or a name, from a hand-made one): none comes in.
        let old = format!("{SHARE_PREFIX}{}", URL_SAFE_NO_PAD.encode(r#"{"name":"Old","game":"x.exe"}"#));
        assert!(Crosshair::from_share_code(&old).unwrap().games.is_empty());
        let mut many = Crosshair { games: vec!["y".repeat(300); 20], ..Crosshair::default() };
        many.sanitize();
        assert_eq!((many.games.len(), many.games[0].len()), (MAX_GAMES, 260));
    }

    #[test]
    fn a_profile_can_have_its_own_lens_look_but_not_its_own_keys() {
        let mut cfg = Config::default();
        cfg.add_profile(Crosshair { lenses: Some(LensLook::default()), ..Crosshair::default() });
        let mut look = cfg.lenses();
        look.zoom.factor = 6.0;
        look.zoom.key = Hotkey::new(0x41);
        cfg.set_lenses(look);
        assert_eq!(cfg.crosshair().lenses.unwrap().zoom.factor, 6.0, "look goes to the profile");
        assert_eq!(cfg.zoom.factor, Config::default().zoom.factor, "global look untouched");
        assert_eq!(cfg.zoom.key, Hotkey::new(0x41), "key goes global");
        cfg.active = 0;
        assert_eq!(cfg.lenses().zoom.factor, Config::default().zoom.factor, "other profile: global look");
        assert_eq!(cfg.lenses().zoom.key, Hotkey::new(0x41), "same key everywhere");
    }

    #[test]
    fn bindings_sharing_a_press_are_found() {
        let mut cfg = Config::default();
        let ctrl = |k| Hotkey { ctrl: true, ..Hotkey::new(k) };
        cfg.filter.key = cfg.zoom.key; // Mouse 5 twice
        cfg.hotkeys.zoom_step = ctrl(0x77); // Ctrl+F8 next to the plain F8 toggle
        cfg.hotkeys.aim = ctrl(0x57); // Ctrl+W, while W moves whatever the modifiers
        cfg.motion_pause.keys[0] = Hotkey::new(0x41); // A, also a movement key
        cfg.add_profile(Crosshair { hotkey: ctrl(0x77), ..Crosshair::default() }); // Ctrl+F8 again
        let keys = cfg.binds();
        assert_eq!(Bind::Profile(1).sharing(&keys), vec![Bind::ZoomStep], "a profile key counts too");
        assert_eq!(Bind::ZoomStep.sharing(&keys), vec![Bind::Profile(1)]);
        assert!(Bind::Profile(0).sharing(&keys).is_empty(), "unbound");
        assert!(Bind::Profile(9).sharing(&keys).is_empty(), "a profile gone shares nothing");
        assert_eq!(Bind::Zoom.sharing(&keys), vec![Bind::Filter]);
        assert_eq!(Bind::Filter.sharing(&keys), vec![Bind::Zoom]);
        assert!(Bind::ToggleCrosshair.sharing(&keys).is_empty(), "F8 and Ctrl+F8 fire apart");
        assert_eq!(Bind::Aim.sharing(&keys), vec![Bind::Move(0)], "W moves while Ctrl+W aims");
        assert_eq!(Bind::Move(0).sharing(&keys), vec![Bind::Aim]);
        assert_eq!(Bind::Move(1).sharing(&keys), vec![Bind::MotionPause(0)]);
        assert!(Bind::Invert.sharing(&keys).is_empty(), "unbound shares nothing");
        assert!(Bind::Motion.sharing(&keys).is_empty(), "two unbound keys are no pair");
    }

    #[test]
    fn every_binding_has_its_own_slot() {
        let mut cfg = Config::default();
        for (i, b) in Bind::ALL.into_iter().enumerate() {
            *cfg.hotkey_mut(b) = Hotkey::new(0x41 + i as u32);
        }
        let keys: Vec<u32> = cfg.hotkeys().iter().map(|h| h.key).collect();
        assert_eq!(keys, (0x41..0x41 + Bind::ALL.len() as u32).collect::<Vec<_>>());
        assert_eq!(cfg.zoom.key.key, 0x41 + 4);
        assert_eq!(cfg.invert.key.key, 0x41 + 5);
        assert_eq!(cfg.filter.key.key, 0x41 + 6);
        assert_eq!(cfg.motion.key.key, 0x41 + 7);
        assert_eq!(cfg.motion_pause.keys.map(|k| k.key), [0x41 + 9, 0x41 + 10, 0x41 + 11]);
        assert_eq!(cfg.hotkeys.zoom_wheel_hold.key, 0x41 + 12);
        assert_eq!(cfg.hotkeys.aim.key, 0x41 + 13);
        assert_eq!(cfg.hotkeys.movement.map(|k| k.key), [0x41 + 14, 0x41 + 15, 0x41 + 16, 0x41 + 17]);
        assert_eq!(cfg.hotkeys.fire.key, 0x41 + 18);
    }

    #[test]
    fn motion_marks_hide_while_a_chosen_trigger_is_on_and_a_moment_after() {
        let p = MotionPause { move_keys: true, mouse: false, auto: true, hold_ms: 250, ..MotionPause::default() };
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let mut last = None;
        assert!(!p.hides(false, false, false, false, &mut last, at(0)), "nothing on: shown");
        assert!(!p.hides(false, false, true, false, &mut last, at(0)), "the mouse is not chosen");
        assert!(p.hides(true, false, false, false, &mut last, at(10)), "W held");
        assert!(p.hides(false, false, false, false, &mut last, at(250)), "still hidden 240 ms after");
        assert!(!p.hides(false, false, false, false, &mut last, at(261)), "shown again after 250 ms");
        assert!(p.hides(false, true, false, false, &mut last, at(300)), "a chosen key held");
        assert!(p.hides(false, false, false, true, &mut last, at(600)), "most of the lens changed");
        let off = MotionPause { auto: false, hold_ms: 0, ..p };
        let mut last = None;
        assert!(!off.hides(false, false, false, true, &mut last, at(0)), "automatic off");
        assert!(off.hides(true, false, false, false, &mut last, at(0)) && !off.hides(false, false, false, false, &mut last, at(1)), "no hold");
    }

    #[test]
    fn an_old_motion_highlight_becomes_the_motion_lens_on_the_filter_key() {
        let old = br#"{"filter":{"shape":"Circle","radius":90,"key":{"key":70},"mode":"Hold"},"grade":{"motion":true,"gamma":1.2},
            "profiles":[{"name":"Own","lenses":{"grade":{"motion":true}}}]}"#;
        let cfg = Config::parse(old).unwrap();
        assert_eq!((cfg.motion.shape, cfg.motion.radius, cfg.motion.key, cfg.motion.mode), (LensShape::Circle, 90, Hotkey::new(70), KeyMode::Hold));
        assert_eq!((cfg.grade.gamma, cfg.motion.tint, cfg.motion_pause), (1.2, Lens::default().tint, MotionPause::default()));
        assert_eq!(cfg.profiles[0].lenses.unwrap().motion, LensLook::default().motion, "a profile's own look drops it");
        let off = Config::parse(br#"{"grade":{"motion":false}}"#).unwrap();
        assert_eq!(off.motion, Config::default().motion);
    }

    #[test]
    fn zoom_steps_go_up_then_wrap() {
        let d = ZoomSteps::default();
        assert_eq!(next_zoom_step(1.0, &d), 2.0);
        assert_eq!(next_zoom_step(2.0, &d), 4.0);
        assert_eq!(next_zoom_step(3.0, &d), 4.0, "an in-between factor goes to the next step");
        assert_eq!(next_zoom_step(8.0, &d), 2.0);
        assert_eq!(next_zoom_step(10.0, &d), 2.0);
        let own = ZoomSteps::from(vec![6.0, 1.5, 3.0]);
        assert_eq!(next_zoom_step(1.0, &own), 1.5, "in any order");
        assert_eq!(next_zoom_step(1.5, &own), 3.0);
        assert_eq!(next_zoom_step(6.0, &own), 1.5);
        assert_eq!(next_zoom_step(4.0, &ZoomSteps::from(vec![4.0])), 4.0, "a single step stays");
    }

    #[test]
    fn zoom_steps_are_sorted_clamped_and_loaded_from_any_list() {
        let mut lens: Lens = serde_json::from_str(r#"{"steps":[8.0,2.1,40.0,2.0,0.0,1e40,3.0,5.0]}"#).unwrap();
        lens.sanitize();
        assert_eq!(lens.steps.values(), [1.0, 2.0, 8.0, 10.0], "the first six, rounded to quarters, clamped, sorted, once each");
        let mut empty: Lens = serde_json::from_str(r#"{"steps":[]}"#).unwrap();
        empty.sanitize();
        assert_eq!(empty.steps, ZoomSteps::default());
        let old: Lens = serde_json::from_str(r#"{"factor":2.0}"#).unwrap();
        assert_eq!(old.steps.values(), [2.0, 4.0, 8.0], "older configs keep 2x / 4x / 8x");
        let back: Lens = serde_json::from_str(&serde_json::to_string(&lens).unwrap()).unwrap();
        assert_eq!(back.steps, lens.steps);
    }

    #[test]
    fn old_hotkey_format_still_loads() {
        let cfg: Config = serde_json::from_str(r#"{"hotkeys":{"toggle_crosshair":119},"zoom":{"key":{"key":6,"shift":true}}}"#).unwrap();
        assert_eq!(cfg.hotkeys.toggle_crosshair, Hotkey::new(0x77));
        assert_eq!(cfg.zoom.key, Hotkey { key: 6, shift: true, ..Hotkey::default() });
        assert_eq!((cfg.hotkeys.aim, cfg.hotkeys.aim_mode), (Hotkey::new(0x02), KeyMode::Hold), "aim key from before it was bindable");
        assert_eq!((cfg.hotkeys.movement, cfg.hotkeys.fire), (DEFAULT_MOVEMENT, DEFAULT_FIRE), "W A S D and left mouse from before they were bindable");
        assert_eq!((cfg.hotkeys.toggle_sonar.key, cfg.hotkeys.toggle_hide_from_capture.key), (0, 0), "unbound from before they existed");
    }

    #[test]
    fn grade_presets_survive_sanitize() {
        for (name, _, mut g) in ColorGrade::presets() {
            let before = g;
            g.sanitize();
            assert_eq!(g, before, "{name}");
        }
    }

    #[test]
    fn configs_without_shapes_or_filter_still_load() {
        let mut cfg: Config = serde_json::from_str(r#"{"zoom":{"radius":200,"factor":2.0}}"#).unwrap();
        cfg.sanitize();
        assert_eq!((cfg.zoom.shape, cfg.zoom.radius, cfg.zoom.factor), (LensShape::Circle, 200, 2.0));
        assert_eq!((cfg.zoom.position, cfg.zoom.margin), (LensPosition::Center, 20), "zoom over the center");
        assert_eq!(cfg.filter, Config::default().filter);
        assert_eq!(cfg.grade, ColorGrade::default());
        assert_eq!(cfg.sonar, Sonar::default(), "written before the sonar: off");
        assert_eq!((cfg.motion, cfg.motion_pause), (Config::default().motion, MotionPause::default()), "written before the motion lens");
        let mut hostile: Config = serde_json::from_str(r#"{"sonar":{"enabled":true,"radius":99999,"size":0}}"#).unwrap();
        hostile.sanitize();
        assert_eq!((hostile.sonar.enabled, hostile.sonar.radius, hostile.sonar.size, hostile.sonar.sensitivity), (true, *SONAR_RADIUS.end(), *SONAR_SIZE.start(), 50));
    }

    #[test]
    fn presets_are_sane() {
        for mut p in presets() {
            let before = p.clone();
            p.sanitize();
            assert_eq!(p, before, "preset {} survives sanitize unchanged", p.name);
        }
    }
}
