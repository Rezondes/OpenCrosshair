//! Data model, persistence and share codes.
//!
//! Everything loaded from disk or imported from a share code is untrusted. The numbers
//! that size buffers have types that clamp them while they are read (`limits`);
//! `sanitize` clamps the rest and checks what depends on several values, so a hostile
//! value cannot make the renderer allocate huge buffers.
//!
//! Here: the settings as a whole, loading and saving them, and the ranges every part is
//! clamped to. The parts live in the submodules.

mod crosshair;
mod hotkey;
mod layer;
mod lens;
mod limits;
mod share;
mod sonar;

pub use crosshair::*;
pub use hotkey::*;
pub use layer::*;
pub use lens::*;
pub use limits::*;
pub use share::*;
pub use sonar::*;

use crate::i18n::t;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

/// RGBA, not premultiplied.
pub type Rgba = [u8; 4];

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
            invert: Lens { radius: LensRadius::new(100), factor: ZoomFactor::new(1.0), border: 0, mode: KeyMode::Toggle, ..Lens::default() },
            filter: Lens { shape: LensShape::Rect, factor: ZoomFactor::new(1.0), border: 0, mode: KeyMode::Toggle, ..Lens::default() },
            grade: ColorGrade::default(),
            motion: Lens { radius: LensRadius::new(200), factor: ZoomFactor::new(1.0), border: 0, mode: KeyMode::Toggle, ..Lens::default() },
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

fn truncate_chars(s: &mut String, max: usize) {
    if let Some((i, _)) = s.char_indices().nth(max) {
        s.truncate(i);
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


#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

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
        let o = Outline { thickness: OutlineWidth::new(*OUTLINE.end()), ..Outline::default() };
        c.rotation = 359.5;
        c.lines = Lines { length: LineLength::new(*LINE_LENGTH.end()), thickness: LineThickness::new(*LINE_THICKNESS.end()), gap: LineGap::new(*LINE_GAP.end()), outline: o, ..Lines::default() };
        c.dot = Dot { size: DotSize::new(*DOT_SIZE.end()), outline: o, ..Dot::default() };
        c.ring = Ring { radius: RingRadius::new(*RING_RADIUS.end()), thickness: RingThickness::new(*RING_THICKNESS.end()), outline: o, ..Ring::default() };
        let at = |shape| Layer { shape, outline: o, rotation: 359.5, offset_x: *LAYER_OFFSET.start(), offset_y: *LAYER_OFFSET.end(), ..Layer::default() };
        c.layers = vec![
            at(Shape::Cross { length: LayerSize::new(*LAYER_SIZE.end()), thickness: LineThickness::new(*LINE_THICKNESS.end()), gap: LayerSize::new(*LAYER_SIZE.end()) }),
            at(Shape::Dot { size: DotSize::new(*DOT_SIZE.end()) }),
            at(Shape::Ring { radius: LayerSize::new(*LAYER_SIZE.end()), thickness: RingThickness::new(*RING_THICKNESS.end()) }),
            at(Shape::Rect { width: RectSide::new(*RECT_SIDE.end()), height: RectSide::new(*RECT_SIDE.start()) }),
            at(Shape::Pixels(PixelArt { width: GridSide::new(*GRID_SIDE.end()), height: GridSide::new(*GRID_SIDE.start()), pixel: PixelSize::new(*PIXEL_SIZE.end()), cells: STANDARD.encode([7u8; 32 * 4]) })),
        ]
        .into();
        let k = |at_ms, offset_x, offset_y, rotation, scale| Keyframe { at_ms, offset_x, offset_y, rotation, scale, opacity: 1.0 };
        let keys = vec![k(0, *KEY_OFFSET.start(), *KEY_OFFSET.end(), *KEY_ROTATION.start(), *KEY_SCALE.start()), k(*LOOP_MS.end(), *KEY_OFFSET.end(), 0, *KEY_ROTATION.end(), *KEY_SCALE.end())];
        c.layers[0].animation = Some(Animation { length_ms: *LOOP_MS.end(), ease: true, keyframes: keys.into() });
        let before = c.clone();
        c.sanitize();
        assert_eq!(c, before);
        assert!(ROTATION.contains(&c.rotation));

        let end = *LENS_RADIUS.end();
        let mut lens = Lens { radius: LensRadius::new(end), half_width: LensRadius::new(end), half_height: LensRadius::new(end), border: *LENS_BORDER.end(), margin: LensMargin::new(*LENS_MARGIN.end()), sensitivity: *MOTION_SENSITIVITY.end(), ..Lens::default() };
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
    fn a_profile_can_have_its_own_lens_look_but_not_its_own_keys() {
        let mut cfg = Config::default();
        cfg.add_profile(Crosshair { lenses: Some(LensLook::default()), ..Crosshair::default() });
        let mut look = cfg.lenses();
        look.zoom.factor = ZoomFactor::new(6.0);
        look.zoom.key = Hotkey::new(0x41);
        cfg.set_lenses(look);
        assert_eq!(cfg.crosshair().lenses.unwrap().zoom.factor.get(), 6.0, "look goes to the profile");
        assert_eq!(cfg.zoom.factor, Config::default().zoom.factor, "global look untouched");
        assert_eq!(cfg.zoom.key, Hotkey::new(0x41), "key goes global");
        cfg.active = 0;
        assert_eq!(cfg.lenses().zoom.factor, Config::default().zoom.factor, "other profile: global look");
        assert_eq!(cfg.lenses().zoom.key, Hotkey::new(0x41), "same key everywhere");
    }

    #[test]
    fn an_old_motion_highlight_becomes_the_motion_lens_on_the_filter_key() {
        let old = br#"{"filter":{"shape":"Circle","radius":90,"key":{"key":70},"mode":"Hold"},"grade":{"motion":true,"gamma":1.2},
            "profiles":[{"name":"Own","lenses":{"grade":{"motion":true}}}]}"#;
        let cfg = Config::parse(old).unwrap();
        assert_eq!((cfg.motion.shape, cfg.motion.radius.get(), cfg.motion.key, cfg.motion.mode), (LensShape::Circle, 90, Hotkey::new(70), KeyMode::Hold));
        assert_eq!((cfg.grade.gamma, cfg.motion.tint, cfg.motion_pause), (1.2, Lens::default().tint, MotionPause::default()));
        assert_eq!(cfg.profiles[0].lenses.unwrap().motion, LensLook::default().motion, "a profile's own look drops it");
        let off = Config::parse(br#"{"grade":{"motion":false}}"#).unwrap();
        assert_eq!(off.motion, Config::default().motion);
    }

    #[test]
    fn configs_without_shapes_or_filter_still_load() {
        let mut cfg: Config = serde_json::from_str(r#"{"zoom":{"radius":200,"factor":2.0}}"#).unwrap();
        cfg.sanitize();
        assert_eq!((cfg.zoom.shape, cfg.zoom.radius.get(), cfg.zoom.factor.get()), (LensShape::Circle, 200, 2.0));
        assert_eq!((cfg.zoom.position, cfg.zoom.margin.get()), (LensPosition::Center, 20), "zoom over the center");
        assert_eq!(cfg.filter, Config::default().filter);
        assert_eq!(cfg.grade, ColorGrade::default());
        assert_eq!(cfg.sonar, Sonar::default(), "written before the sonar: off");
        assert_eq!((cfg.motion, cfg.motion_pause), (Config::default().motion, MotionPause::default()), "written before the motion lens");
        let mut hostile: Config = serde_json::from_str(r#"{"sonar":{"enabled":true,"radius":99999,"size":0}}"#).unwrap();
        hostile.sanitize();
        assert_eq!((hostile.sonar.enabled, hostile.sonar.radius, hostile.sonar.size, hostile.sonar.sensitivity), (true, *SONAR_RADIUS.end(), *SONAR_SIZE.start(), 50));
    }
}
