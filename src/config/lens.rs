//! The zoom, inversion, filter and motion lenses: shape and size, zoom steps, the
//! filter's color grade, and when the motion marks pause.

use super::*;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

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

    pub(super) fn sanitize(&mut self) {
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

impl Lens {
    /// Half width and half height of the shape.
    pub fn half(&self) -> (u32, u32) {
        match self.shape {
            LensShape::Circle => (self.radius, self.radius),
            LensShape::Rect => (self.half_width, self.half_height),
        }
    }

    pub(super) fn sanitize(&mut self) {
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


#[cfg(test)]
mod tests {
    use super::*;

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
    fn grade_presets_survive_sanitize() {
        for (name, _, mut g) in ColorGrade::presets() {
            let before = g;
            g.sanitize();
            assert_eq!(g, before, "{name}");
        }
    }
}
