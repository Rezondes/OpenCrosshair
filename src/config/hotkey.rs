//! Keys: a key with its modifiers, every binding (`Bind`), and the global keys.

use serde::{Deserialize, Serialize};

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

pub(super) fn clamp_key(h: &mut Hotkey) {
    if h.key > MAX_VK {
        *h = Hotkey::default();
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Crosshair};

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
    fn old_hotkey_format_still_loads() {
        let cfg: Config = serde_json::from_str(r#"{"hotkeys":{"toggle_crosshair":119},"zoom":{"key":{"key":6,"shift":true}}}"#).unwrap();
        assert_eq!(cfg.hotkeys.toggle_crosshair, Hotkey::new(0x77));
        assert_eq!(cfg.zoom.key, Hotkey { key: 6, shift: true, ..Hotkey::default() });
        assert_eq!((cfg.hotkeys.aim, cfg.hotkeys.aim_mode), (Hotkey::new(0x02), KeyMode::Hold), "aim key from before it was bindable");
        assert_eq!((cfg.hotkeys.movement, cfg.hotkeys.fire), (DEFAULT_MOVEMENT, DEFAULT_FIRE), "W A S D and left mouse from before they were bindable");
        assert_eq!((cfg.hotkeys.toggle_sonar.key, cfg.hotkeys.toggle_hide_from_capture.key), (0, 0), "unbound from before they existed");
    }
}
