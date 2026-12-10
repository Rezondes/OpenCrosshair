//! One crosshair design: lines, dot, ring, image and spread; how big it draws (scale,
//! reach, extent, frame budget); its adaptive colors; the built-in templates.

use super::*;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use crate::i18n::t;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Outline {
    pub enabled: bool,
    pub thickness: u32,
    pub color: Rgba,
    /// The color follows the background (see [`Crosshair::with_adaptive`]); its alpha stays.
    pub adaptive: bool,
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

pub const MAX_IMAGE_SIDE: u32 = 256;
const MAX_IMAGE_BYTES: usize = 256 * 1024;

/// One crosshair design. This is what gets shared.
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Crosshair {
    pub name: String,
    pub opacity: f32,
    /// Degrees, clockwise.
    pub rotation: f32,
    /// Size of the whole crosshair; offsets are not scaled.
    pub scale: Scale,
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
    pub layers: BoundedVec<Layer, MAX_LAYERS>,
}

impl Default for Crosshair {
    fn default() -> Self {
        Self {
            name: "Default".into(),
            opacity: 1.0,
            rotation: 0.0,
            scale: Scale::new(1.0),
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
            layers: BoundedVec::default(),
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

pub(super) fn clamp_outline(o: &mut Outline) {
    o.thickness = clamp_to(o.thickness, &OUTLINE);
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
        self.layers.iter_mut().for_each(Layer::sanitize);
        // Scale may only enlarge a crosshair up to about the reach an unscaled one can have,
        // so a hostile share code cannot blow up the texture.
        let reach = self.reach() as f32;
        if reach * self.scale.get() > MAX_SCALED_REACH {
            self.scale = Scale::new((MAX_SCALED_REACH / reach).max(1.0).min(self.scale.get()));
        }
    }

    /// Distance from the center to the farthest drawn pixel at scale 1, without rotation
    /// or the crosshair's offset (layer offsets count).
    pub(super) fn reach(&self) -> u32 {
        self.drawn(1.0).reach()
    }

    /// Half the side of a square that holds the whole crosshair, offset included.
    pub fn extent(&self) -> i32 {
        // Rotation can push a corner out by up to sqrt(2).
        let r = (self.reach() as f32 * self.scale.get() * 1.42).ceil() as i32 + 2;
        r + self.offset_x.abs().max(self.offset_y.abs())
    }

    /// The crosshair as drawn, every size times `scale` in whole pixels.
    pub fn scaled(&self) -> Drawn {
        self.drawn(self.scale.get())
    }

    /// The crosshair as drawn at `s` times its size, in whole pixels; sizes that must not
    /// be 0 stay at least 1. At 1 every size stays as it is.
    pub(super) fn drawn(&self, s: f32) -> Drawn {
        let px = |v: u32, min: u32| if s == 1.0 { v } else { ((v as f32 * s).round() as u32).max(min) };
        let outline = |o: &Outline| DrawnOutline { enabled: o.enabled, thickness: px(o.thickness, 1), color: o.color };
        let (l, d, r) = (&self.lines, &self.dot, &self.ring);
        Drawn {
            opacity: self.opacity,
            rotation: self.rotation,
            offset_x: self.offset_x,
            offset_y: self.offset_y,
            lines: DrawnLines { enabled: l.enabled, length: px(l.length, 0), thickness: px(l.thickness, 1), gap: px(l.gap, 0), t_style: l.t_style, color: l.color, outline: outline(&l.outline) },
            dot: DrawnDot { enabled: d.enabled, size: px(d.size, 1), shape: d.shape, color: d.color, outline: outline(&d.outline) },
            ring: DrawnRing { enabled: r.enabled, radius: px(r.radius, 1), thickness: px(r.thickness, 1), color: r.color, outline: outline(&r.outline) },
            image: DrawnImage { png: self.image.png.clone(), size: self.image.size, scale: self.image.scale * s },
            layers: self.layers.iter().map(|l| l.drawn(s)).collect(),
        }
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
        let layer = |l: &DrawnLayer| {
            let keys = l.animation.iter().flat_map(|a| a.keyframes.iter()).map(|k| l.shape_reach_at(k.scale));
            let reach = keys.chain([l.shape_reach()]).max().unwrap_or(0);
            square((reach as f32 * 1.42).ceil() as u32 + 2)
        };
        square(c.extent() as u32) + c.layers.iter().filter(|l| l.visible).map(layer).sum::<u64>()
    }

    /// The crosshair at scale 1 as shown `t_ms` into its layer animations, see [`Drawn::at`].
    pub fn at(&self, t_ms: u64) -> Drawn {
        self.drawn(1.0).at(t_ms)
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
}

/// An outline as drawn, see [`Drawn`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DrawnOutline {
    pub enabled: bool,
    pub thickness: u32,
    pub color: Rgba,
}

impl DrawnOutline {
    /// Drawn width in pixels; 0 when off. `extent` and the renderer both use it,
    /// so the window always holds the full outline.
    pub fn width(&self) -> u32 {
        if self.enabled { self.thickness } else { 0 }
    }
}

/// Lines as drawn, see [`Drawn`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DrawnLines {
    pub enabled: bool,
    pub length: u32,
    pub thickness: u32,
    pub gap: u32,
    pub t_style: bool,
    pub color: Rgba,
    pub outline: DrawnOutline,
}

impl DrawnLines {
    /// Whether any line is drawn, as [`Lines::visible`].
    pub fn visible(&self) -> bool {
        self.enabled && self.length > 0
    }
}

/// The dot as drawn, see [`Drawn`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DrawnDot {
    pub enabled: bool,
    pub size: u32,
    pub shape: DotShape,
    pub color: Rgba,
    pub outline: DrawnOutline,
}

/// The ring as drawn, see [`Drawn`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DrawnRing {
    pub enabled: bool,
    pub radius: u32,
    pub thickness: u32,
    pub color: Rgba,
    pub outline: DrawnOutline,
}

/// The image as drawn, see [`Drawn`]: `scale` is its own times the crosshair's.
#[derive(Clone, PartialEq, Debug)]
pub struct DrawnImage {
    pub png: String,
    pub size: (u32, u32),
    pub scale: f32,
}

impl DrawnImage {
    pub fn bytes(&self) -> Option<Vec<u8>> {
        if self.png.is_empty() { None } else { STANDARD.decode(&self.png).ok() }
    }
}

/// A crosshair as drawn, made by [`Crosshair::scaled`]: every size in whole screen
/// pixels, scaled, so it can be larger than the editor allows. Display only: never store it.
#[derive(Clone, PartialEq, Debug)]
pub struct Drawn {
    pub opacity: f32,
    /// Degrees, clockwise.
    pub rotation: f32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub lines: DrawnLines,
    pub dot: DrawnDot,
    pub ring: DrawnRing,
    pub image: DrawnImage,
    pub layers: Vec<DrawnLayer>,
}

impl Drawn {
    /// Distance from the center to the farthest drawn pixel, without rotation or the
    /// crosshair's offset (layer offsets count).
    pub(super) fn reach(&self) -> u32 {
        let lines = self.lines.gap + self.lines.length + self.lines.thickness + self.lines.outline.width();
        let ring = self.ring.radius + self.ring.thickness + self.ring.outline.width();
        let dot = self.dot.size + self.dot.outline.width();
        let image = (self.image.size.0.max(self.image.size.1) as f32 * self.image.scale / 2.0).ceil() as u32;
        let layers = self.layers.iter().map(DrawnLayer::reach).max().unwrap_or(0);
        lines.max(ring).max(dot).max(image).max(layers)
    }

    /// Half the side of a square that holds the whole crosshair, offset included.
    pub fn extent(&self) -> i32 {
        // Rotation can push a corner out by up to sqrt(2).
        let r = (self.reach() as f32 * 1.42).ceil() as i32 + 2;
        r + self.offset_x.abs().max(self.offset_y.abs())
    }

    /// The crosshair as shown `t_ms` into its layer animations, the animations resolved.
    pub fn at(&self, t_ms: u64) -> Drawn {
        let mut c = self.clone();
        for l in c.layers.iter_mut() {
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
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    #[test]
    fn scale_cannot_blow_up_a_huge_crosshair() {
        let mut c = Crosshair { scale: Scale::new(3.0), ..Crosshair::default() };
        (c.lines.gap, c.lines.length, c.lines.thickness) = (MAX_LEN, MAX_LEN, MAX_THICK);
        c.sanitize();
        assert!(c.scale.get() < 3.0, "scale capped: {}", c.scale.get());
        assert!(c.reach() as f32 * c.scale.get() <= MAX_SCALED_REACH + 0.5);
        let mut small = Crosshair { scale: Scale::new(3.0), ..Crosshair::default() };
        small.sanitize();
        assert_eq!(small.scale.get(), 3.0, "a normal crosshair keeps its scale");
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
    fn only_a_crosshair_quick_to_redraw_plays() {
        let pulse = Layer { shape: Shape::Dot { size: 6 }, animation: Some(Animation::default()), ..Layer::default() };
        let mut c = Crosshair { layers: vec![pulse; MAX_LAYERS].into(), ..Crosshair::default() };
        c.sanitize();
        assert!(c.animated() && c.frame_pixels() * 10 < MAX_FRAME_PIXELS, "small pulsing layers play: {}", c.frame_pixels());
        // As large as sanitize allows: it holds its first pose and keeps every value.
        c.scale = Scale::new(*SCALE.end());
        (c.lines.length, c.lines.gap) = (*LINE_LENGTH.end(), *LINE_GAP.end());
        c.sanitize();
        let kept = c.clone();
        assert!(!c.animated() && c.frame_pixels() > MAX_FRAME_PIXELS);
        c.sanitize();
        assert_eq!(c, kept);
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
        assert_eq!(DrawnOutline { enabled: false, thickness: 3, color: [0; 4] }.width(), 0);
        assert_eq!(DrawnOutline { enabled: true, thickness: 3, color: [0; 4] }.width(), 3);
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
    fn presets_are_sane() {
        for mut p in presets() {
            let before = p.clone();
            p.sanitize();
            assert_eq!(p, before, "preset {} survives sanitize unchanged", p.name);
        }
    }
}
