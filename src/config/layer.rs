//! Layers: extra shapes over the crosshair, pixel art, and their keyframe animation.

use super::*;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use crate::i18n::t;
use serde::{Deserialize, Serialize};

/// What a layer draws, with its sizes in pixels at scale 1.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(tag = "kind")]
pub enum Shape {
    /// Four arms around a gap, like the lines.
    Cross { length: LayerSize, thickness: LineThickness, gap: LayerSize },
    /// A filled circle `size` pixels across.
    Dot { size: DotSize },
    Ring { radius: LayerSize, thickness: RingThickness },
    /// Filled, `width` by `height` pixels.
    Rect { width: RectSide, height: RectSide },
    /// Its own colors; the layer's color and outline do not apply.
    Pixels(PixelArt),
}

/// A small picture of `width` by `height` cells, each drawn as a `pixel` by `pixel`
/// square, centered on the layer.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct PixelArt {
    pub width: GridSide,
    pub height: GridSide,
    /// Screen pixels per cell side, at scale 1.
    pub pixel: PixelSize,
    /// `width * height` RGBA cells (not premultiplied), row by row, base64: at most
    /// 4 KB, so share codes stay short. `sanitize` clears cells that do not fit the grid.
    pub cells: String,
}

impl Default for PixelArt {
    fn default() -> Self {
        Self { width: GridSide::new(8), height: GridSide::new(8), pixel: PixelSize::new(2), cells: STANDARD.encode([0u8; 8 * 8 * 4]) }
    }
}

impl PixelArt {
    /// The cells as RGBA bytes, row by row; all clear if they do not fit the grid.
    /// Call on a sanitized grid only.
    pub fn rgba(&self) -> Vec<u8> {
        let n = self.width.get() as usize * self.height.get() as usize * 4;
        STANDARD.decode(&self.cells).ok().filter(|b| b.len() == n).unwrap_or_else(|| vec![0; n])
    }

    pub fn set_rgba(&mut self, rgba: &[u8]) {
        self.cells = STANDARD.encode(rgba);
    }

    /// Changes the grid size, keeping the cells that still fit, from the top left.
    pub fn resize(&mut self, new_width: GridSide, new_height: GridSide) {
        let (width, height) = (new_width.get(), new_height.get());
        let (old, w) = (self.rgba(), self.width.get() as usize);
        let mut cells = vec![0; width as usize * height as usize * 4];
        for y in 0..height.min(self.height.get()) as usize {
            let n = width.min(self.width.get()) as usize * 4;
            let (from, to) = (y * w * 4, y * width as usize * 4);
            cells[to..to + n].copy_from_slice(&old[from..from + n]);
        }
        (self.width, self.height) = (new_width, new_height);
        self.set_rgba(&cells);
    }
}

impl Shape {
    /// One of each kind, at its starting size.
    pub fn kinds() -> [Shape; 5] {
        [
            Shape::Cross { length: 6.into(), thickness: 2.into(), gap: 3.into() },
            Shape::Dot { size: 4.into() },
            Shape::Ring { radius: 10.into(), thickness: 1.into() },
            Shape::Rect { width: 10.into(), height: 4.into() },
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
    pub keyframes: BoundedVec<Keyframe, MAX_KEYFRAMES>,
}

impl Default for Animation {
    /// A gentle pulse, so turning it on shows at once that it plays.
    fn default() -> Self {
        Self { length_ms: 1000, ease: true, keyframes: vec![Keyframe::default(), Keyframe { at_ms: 500, scale: 1.5, ..Keyframe::default() }].into() }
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
        for k in self.keyframes.iter_mut() {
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

/// A layer as drawn, see [`Drawn`]: sizes and offsets in whole screen pixels.
#[derive(Clone, PartialEq, Debug)]
pub struct DrawnLayer {
    pub visible: bool,
    pub shape: DrawnShape,
    pub color: Rgba,
    pub outline: DrawnOutline,
    pub offset_x: i32,
    pub offset_y: i32,
    pub rotation: f32,
    pub opacity: f32,
    /// Keyframe offsets in screen pixels too; [`Drawn::at`] resolves it.
    pub animation: Option<Animation>,
}

/// A layer's shape as drawn, see [`DrawnLayer`].
#[derive(Clone, PartialEq, Debug)]
pub enum DrawnShape {
    Cross { length: u32, thickness: u32, gap: u32 },
    Dot { size: u32 },
    Ring { radius: u32, thickness: u32 },
    Rect { width: u32, height: u32 },
    /// The cells of `art`, each `pixel` screen pixels wide (`art.pixel` is unscaled).
    Pixels { art: PixelArt, pixel: u32 },
}

impl DrawnLayer {
    /// Cross, dot and circle as a crosshair with only that part on, centered and
    /// unturned, so they draw and measure exactly like the lines, dot and ring.
    pub fn part(&self) -> Option<Drawn> {
        let mut c = Crosshair::default().drawn(1.0);
        c.lines.enabled = false;
        let (color, outline) = (self.color, self.outline);
        match self.shape {
            DrawnShape::Cross { length, thickness, gap } => c.lines = DrawnLines { enabled: true, length, thickness, gap, t_style: false, color, outline },
            DrawnShape::Dot { size } => c.dot = DrawnDot { enabled: true, size, shape: DotShape::Circle, color, outline },
            DrawnShape::Ring { radius, thickness } => c.ring = DrawnRing { enabled: true, radius, thickness, color, outline },
            DrawnShape::Rect { .. } | DrawnShape::Pixels { .. } => return None,
        }
        Some(c)
    }

    /// Distance from the layer's center to its farthest pixel, unturned.
    pub fn shape_reach(&self) -> u32 {
        match &self.shape {
            DrawnShape::Rect { width, height } => (*width).max(*height).div_ceil(2) + self.outline.width(),
            DrawnShape::Pixels { art, pixel } => (art.width.get().max(art.height.get()) * pixel).div_ceil(2),
            _ => self.part().map_or(0, |c| c.reach()),
        }
    }

    /// Distance from the crosshair center to the layer's farthest pixel,
    /// unturned, in any pose: every pose lies between two keyframes, so the largest
    /// keyframe covers it, and the pixmap keeps its size while the layer moves.
    pub(super) fn reach(&self) -> u32 {
        let keys = self.animation.iter().flat_map(|a| a.keyframes.iter());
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
    pub(super) fn shape_reach_at(&self, s: f32) -> u32 {
        if s == 1.0 {
            return self.shape_reach();
        }
        // Without the pixel art cells: only the sizes count, and this runs per keyframe.
        let shape = match &self.shape {
            DrawnShape::Pixels { art, pixel } => DrawnShape::Pixels { art: PixelArt { cells: String::new(), ..*art }, pixel: *pixel },
            other => other.clone(),
        };
        let mut l = DrawnLayer { shape, animation: None, ..*self };
        l.scale_sizes(s);
        l.shape_reach()
    }

    /// Every size times `s` in whole pixels; sizes that must not be 0 stay at least 1.
    pub(super) fn scale_sizes(&mut self, s: f32) {
        let px = |v: &mut u32, min: u32| *v = ((*v as f32 * s).round() as u32).max(min);
        match &mut self.shape {
            DrawnShape::Cross { length, thickness, gap } => {
                px(length, 0);
                px(gap, 0);
                px(thickness, 1);
            }
            DrawnShape::Dot { size } => px(size, 1),
            DrawnShape::Ring { radius, thickness } => {
                px(radius, 0);
                px(thickness, 1);
            }
            DrawnShape::Rect { width, height } => {
                px(width, 1);
                px(height, 1);
            }
            DrawnShape::Pixels { pixel, .. } => px(pixel, 1),
        }
        px(&mut self.outline.thickness, 1);
    }
}

impl Layer {
    /// The layer as drawn at `s` times its size, offsets too, see [`Crosshair::scaled`].
    pub(super) fn drawn(&self, s: f32) -> DrawnLayer {
        let o = self.outline;
        let shape = match &self.shape {
            Shape::Cross { length, thickness, gap } => DrawnShape::Cross { length: length.get(), thickness: thickness.get(), gap: gap.get() },
            Shape::Dot { size } => DrawnShape::Dot { size: size.get() },
            Shape::Ring { radius, thickness } => DrawnShape::Ring { radius: radius.get(), thickness: thickness.get() },
            Shape::Rect { width, height } => DrawnShape::Rect { width: width.get(), height: height.get() },
            Shape::Pixels(art) => DrawnShape::Pixels { art: art.clone(), pixel: art.pixel.get() },
        };
        let mut l = DrawnLayer {
            visible: self.visible,
            shape,
            color: self.color,
            outline: DrawnOutline { enabled: o.enabled, thickness: o.thickness.get(), color: o.color },
            offset_x: self.offset_x,
            offset_y: self.offset_y,
            rotation: self.rotation,
            opacity: self.opacity,
            animation: self.animation.clone(),
        };
        if s != 1.0 {
            l.scale_sizes(s);
            let shift = |v: &mut i32| *v = (*v as f32 * s).round() as i32;
            shift(&mut l.offset_x);
            shift(&mut l.offset_y);
            for k in l.animation.iter_mut().flat_map(|a| a.keyframes.iter_mut()) {
                shift(&mut k.offset_x);
                shift(&mut k.offset_y);
            }
        }
        l
    }

    pub(super) fn sanitize(&mut self) {
        truncate_chars(&mut self.name, 32);
        self.opacity = finite_or(self.opacity, 1.0).clamp(0.0, 1.0);
        self.rotation = finite_or(self.rotation, 0.0).rem_euclid(360.0);
        self.offset_x = clamp_to(self.offset_x, &LAYER_OFFSET);
        self.offset_y = clamp_to(self.offset_y, &LAYER_OFFSET);
        if let Shape::Pixels(a) = &mut self.shape {
            // Cells that do not fit the grid are cleared.
            let cells = a.rgba();
            a.set_rgba(&cells);
        }
        if let Some(a) = &mut self.animation {
            a.sanitize();
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    #[test]
    fn old_configs_and_codes_load_without_layers() {
        let cfg: Config = serde_json::from_str(r#"{"profiles":[{"name":"Old","lines":{"gap":2}}]}"#).unwrap();
        assert!(cfg.profiles[0].layers.is_empty());
        let old = format!("{SHARE_PREFIX}{}", URL_SAFE_NO_PAD.encode(r#"{"name":"Old","scale":1.5}"#));
        assert!(Crosshair::from_share_code(&old).unwrap().layers.is_empty());
    }

    #[test]
    fn layers_are_shared() {
        let c = Crosshair {
            layers: vec![
                Layer { name: "Ring".into(), shape: Shape::Ring { radius: 20.into(), thickness: 2.into() }, offset_x: -7, rotation: 30.0, opacity: 0.5, animation: Some(Animation::default()), ..Layer::default() },
                Layer { visible: false, shape: Shape::Rect { width: 9.into(), height: 3.into() }, color: [255, 0, 0, 128], ..Layer::default() },
            ]
            .into(),
            ..Crosshair::default()
        };
        assert_eq!(Crosshair::from_share_code(&c.to_share_code()).unwrap(), c);
    }

    #[test]
    fn layers_are_clamped_and_cannot_blow_up_the_texture() {
        let huge = Layer {
            name: "x".repeat(100),
            shape: Shape::Cross { length: u32::MAX.into(), thickness: u32::MAX.into(), gap: u32::MAX.into() },
            outline: Outline { thickness: u32::MAX.into(), ..Outline::default() },
            offset_x: i32::MIN,
            offset_y: i32::MAX,
            rotation: f32::NAN,
            opacity: 9.0,
            ..Layer::default()
        };
        let wild = Keyframe { at_ms: u32::MAX, offset_x: i32::MAX, offset_y: i32::MIN, rotation: f32::INFINITY, scale: 1e9, opacity: -3.0 };
        let huge = Layer { animation: Some(Animation { length_ms: 0, ease: true, keyframes: vec![wild; 40].into() }), ..huge };
        let mut c = Crosshair { scale: Scale::new(*SCALE.end()), layers: vec![huge; 40].into(), ..Crosshair::default() };
        c.sanitize();
        assert_eq!(c.layers.len(), MAX_LAYERS);
        let a = c.layers[0].animation.as_ref().unwrap();
        assert_eq!((a.length_ms, a.keyframes.len()), (*LOOP_MS.start(), MAX_KEYFRAMES));
        let k = Keyframe { at_ms: *LOOP_MS.end(), offset_x: *KEY_OFFSET.end(), offset_y: *KEY_OFFSET.start(), rotation: 0.0, scale: *KEY_SCALE.end(), opacity: 0.0 };
        assert_eq!(a.keyframes[0], k);
        let l = &c.layers[0];
        assert_eq!(l.shape, Shape::Cross { length: LayerSize::new(*LAYER_SIZE.end()), thickness: LineThickness::new(*LINE_THICKNESS.end()), gap: LayerSize::new(*LAYER_SIZE.end()) });
        assert_eq!((l.offset_x, l.offset_y, l.rotation, l.opacity), (*LAYER_OFFSET.start(), *LAYER_OFFSET.end(), 0.0, 1.0));
        assert_eq!((l.outline.thickness.get(), l.name.chars().count()), (*OUTLINE.end(), 32));
        assert!(c.reach() as f32 * c.scale.get() <= MAX_SCALED_REACH + 0.5, "scale capped: {}", c.scale.get());
        assert!(c.reach() as f32 <= MAX_SCALED_REACH, "a layer at every limit fits unscaled");
        assert!(!c.animated(), "too big to redraw for every frame: {} px", c.frame_pixels());
    }

    #[test]
    fn pixel_art_keeps_its_cells_only_when_they_fit_the_grid() {
        let mut art = PixelArt { width: GridSide::new(2), height: GridSide::new(1), ..PixelArt::default() };
        art.set_rgba(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let shared = Crosshair { layers: vec![Layer { shape: Shape::Pixels(art.clone()), ..Layer::default() }].into(), ..Crosshair::default() };
        assert_eq!(Crosshair::from_share_code(&shared.to_share_code()).unwrap(), shared, "pixel art is shared");
        let mut l = Layer { shape: Shape::Pixels(PixelArt { width: GridSide::new(999), height: GridSide::new(0), pixel: PixelSize::new(99), ..art.clone() }), ..Layer::default() };
        l.sanitize();
        let Shape::Pixels(a) = &l.shape else { unreachable!() };
        assert_eq!((a.width.get(), a.height.get(), a.pixel.get()), (*GRID_SIDE.end(), 1, *PIXEL_SIZE.end()));
        assert_eq!(a.rgba(), vec![0; 32 * 4], "cells of another size are cleared");
        art.resize(GridSide::new(3), GridSide::new(2));
        assert_eq!(art.rgba(), [[1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0], [0; 12]].concat(), "kept from the top left");
        art.resize(GridSide::new(1), GridSide::new(1));
        assert_eq!(art.rgba(), [1, 2, 3, 4]);
    }

    #[test]
    fn an_animation_moves_between_keyframes_and_loops_without_a_jump() {
        let key = |at_ms, offset_x, scale| Keyframe { at_ms, offset_x, scale, ..Keyframe::default() };
        // Out of order on purpose: the order in the list does not count.
        let a = Animation { length_ms: 1000, ease: false, keyframes: vec![key(500, 10, 2.0), key(0, 0, 1.0)].into() };
        assert_eq!(a.pose(0), key(0, 0, 1.0), "on a keyframe: exactly it");
        assert_eq!(a.pose(500), key(500, 10, 2.0));
        assert_eq!(a.pose(250), key(250, 5, 1.5), "half way");
        assert_eq!(a.pose(750), key(750, 5, 1.5), "after the last keyframe back toward the first");
        assert_eq!(a.pose(1000), a.pose(0), "the loop starts over");
        assert_eq!(a.pose(3250), a.pose(250));
        // Not starting at 0: before the first keyframe it comes from the last.
        let late = Animation { keyframes: vec![key(200, 0, 1.0), key(600, 8, 1.0)].into(), ..a.clone() };
        // From 8 at 600 to 0 at 1200 (the 200 of the next loop): time 0 is 1000, 400 of 600 ms on.
        assert_eq!(late.pose(0).offset_x, 3);
        let eased = Animation { ease: true, ..a.clone() };
        assert_eq!(eased.pose(250).offset_x, 5, "ease meets linear half way");
        assert!(eased.pose(100).scale < a.pose(100).scale, "and is slower near a keyframe");
        let one = Animation { keyframes: vec![key(300, 7, 0.5)].into(), ..a.clone() };
        assert_eq!((one.pose(0).offset_x, one.pose(900).scale), (7, 0.5), "one keyframe holds still");
        let none = Animation { keyframes: vec![].into(), ..a.clone() };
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
        let animation = Animation { length_ms: 1000, ease: false, keyframes: vec![key(0, 0, 0.0, 1.0, 1.0), key(500, 20, 90.0, 2.0, 0.5)].into() };
        let moving = Layer { shape: Shape::Rect { width: 4.into(), height: 2.into() }, offset_x: 3, rotation: 10.0, opacity: 0.8, animation: Some(animation), ..Layer::default() };
        let still = Layer { shape: Shape::Dot { size: 3.into() }, ..Layer::default() };
        let c = Crosshair { layers: vec![moving, still.clone()].into(), ..Crosshair::default() };
        assert!(c.animated());
        let shown = c.at(500);
        let l = &shown.layers[0];
        assert_eq!((l.offset_x, l.rotation, l.opacity, &l.shape), (23, 100.0, 0.4, &DrawnShape::Rect { width: 8, height: 4 }));
        assert!(l.animation.is_none() && shown.layers[1] == still.drawn(1.0));
        assert_eq!(c.layers[0].offset_x, 3, "the stored layer keeps its values");
        let hidden = Crosshair { layers: vec![Layer { visible: false, ..c.layers[0].clone() }].into(), ..c.clone() };
        assert!(!hidden.animated(), "a hidden layer does not redraw anything");
    }
}
