//! State shared by the overlay thread, the settings window and the tray:
//! the config plus runtime flags, behind one mutex.

use crate::config::Config;
use crate::i18n::t;
use crate::system::bring_to_front;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// What went wrong out of sight: release builds have no console. The overlay sets it
/// on a change only; the settings window shows it.
#[derive(Clone, PartialEq, Default)]
pub struct Status {
    /// The lenses' path: `None` until first set up, then whether the GPU runs them
    /// (otherwise the CPU fallback).
    pub lens_gpu: Option<bool>,
    /// Windows refused the low-level mouse hook (wheel zoom, motion pause by mouse).
    pub mouse_hook_refused: bool,
    /// Why the sonar hears nothing; `None` while it works or is off.
    pub sonar: Option<crate::sonar::Problem>,
}

pub struct State {
    pub cfg: Config,
    /// Bumped on every config change so readers can skip unchanged frames.
    pub revision: u64,
    pub changed_at: Option<Instant>,
    pub visible: bool,
    /// "Only in games" holds the overlay back: no game from a profile is in front. Set by
    /// the overlay on a change only. The crosshair still shows while the settings window
    /// has focus, so it can be edited.
    pub waiting: bool,
    /// Zoom, inversion, filter, motion: whether each shows now (set by the overlay each tick).
    pub lens_on: [bool; 4],
    /// Switched on by a key in toggle mode or the settings window's button, until switched
    /// again (see `overlay::lens_shows`). Runtime only, never part of the config.
    pub lens_latched: [bool; 4],
    /// The settings window is waiting for a key to bind.
    pub binding: bool,
    /// A text field in the settings window has keyboard focus.
    pub typing: bool,
    /// The settings window shows the lens tab: outline every lens on screen.
    pub lens_preview: bool,
    /// The settings window's pointer is over a monitor entry: that monitor's device name
    /// and number, which the overlay shows big on it. Display only, set every frame.
    pub identify_monitor: Option<(String, usize)>,
    /// A program the overlay may fail over, told once (`Config::hinted_exes`); the settings
    /// window takes it and shows it until closed.
    pub hint: Option<(String, crate::system::Trouble)>,
    /// A hotkey, the tray or a game switched profiles; the overlay shows the name.
    pub profile_switched: bool,
    /// The settings window shows the general page: the overlay copies the sonar arcs and
    /// the sound level below for its preview. Display only, never part of the config.
    pub sonar_preview: bool,
    pub sonar_arcs: [f32; 8],
    pub sonar_level: f32,
    /// The settings window asks for a sonar direction test.
    pub sonar_test: bool,
    pub status: Status,
}

impl State {
    pub fn mark_changed(&mut self) {
        self.revision += 1;
        self.changed_at = Some(Instant::now());
    }

    /// Switches lens `i` (zoom, inversion, filter, motion) like its key in toggle mode.
    /// The overlay shows it on its next tick.
    pub fn flip_lens(&mut self, i: usize) {
        self.lens_latched[i] = !self.lens_on[i];
    }

    /// Why the crosshair does not show, for the title bar chip and the tray tooltip:
    /// hidden by its hotkey or the tray (naming the key), or waiting for a game.
    pub fn hidden_note(&self) -> Option<String> {
        let key = self.cfg.hotkeys.toggle_crosshair;
        if !self.visible {
            let hidden = t("hidden", "ausgeblendet");
            return Some(if key.key == 0 { hidden.into() } else { format!("{hidden} ({})", crate::input::hotkey_name(&key)) });
        }
        self.waiting.then(|| t("waiting for a game", "wartet auf ein Spiel").into())
    }

    /// The tray icon's tooltip: the active profile and why the crosshair does not show.
    pub fn tooltip(&self) -> String {
        let name = &self.cfg.crosshair().name;
        match self.hidden_note() {
            Some(note) => format!("OpenCrosshair: {name}, {note}"),
            None => format!("OpenCrosshair: {name}"),
        }
    }

    /// Switches the sonar from outside the settings window (hotkey, tray); saved and shown
    /// there like its own edit.
    pub fn flip_sonar(&mut self) {
        self.cfg.sonar.enabled = !self.cfg.sonar.enabled;
        self.mark_changed();
    }

    /// Switches hiding from recordings from outside the settings window (hotkey, tray).
    pub fn flip_hide_from_capture(&mut self) {
        self.cfg.hide_from_capture = !self.cfg.hide_from_capture;
        self.mark_changed();
    }

    /// Makes profile `i` active from outside the settings window (hotkey, tray, game).
    pub fn switch_profile(&mut self, i: usize) {
        self.cfg.active = i;
        self.profile_switched = true;
        self.mark_changed();
    }

    /// Applies what the settings window changed during one frame. The window edits a
    /// copy taken at the frame's start; a profile switch the overlay made meanwhile
    /// (hotkey, tray, game focus) survives unless the window switched profiles itself.
    pub fn apply_gui_edit(&mut self, before: &Config, mut edited: Config) {
        if edited == *before {
            return;
        }
        if edited.active == before.active {
            edited.active = self.cfg.active;
        }
        edited.sanitize();
        self.cfg = edited;
        self.mark_changed();
    }

    /// A copy to save if a change is at least `min_age` old; marks it as taken.
    fn take_due(&mut self, min_age: Duration) -> Option<Config> {
        let due = self.changed_at.is_some_and(|t| t.elapsed() >= min_age);
        if due {
            self.changed_at = None;
        }
        due.then(|| self.cfg.clone())
    }

    /// Marks the config unsaved again after a failed write, so the next tick retries
    /// (a locked file or a full disk is often temporary). A newer change keeps its time.
    fn save_failed(&mut self) {
        self.changed_at.get_or_insert_with(Instant::now);
    }
}

pub struct Shared {
    pub state: Mutex<State>,
    pub settings_hwnd: AtomicIsize,
    pub egui: OnceLock<eframe::egui::Context>,
    /// A newer release, once the update check found one.
    pub update: OnceLock<crate::update::Release>,
    /// Held from taking a change to finishing its write, so saves run one at a
    /// time and in order: quitting waits for a running write, and an older
    /// snapshot can never land after a newer one.
    saving: Mutex<()>,
}

impl Shared {
    pub fn new(cfg: Config) -> Self {
        let state = State { cfg, revision: 0, changed_at: None, visible: true, waiting: false, lens_on: [false; 4], lens_latched: [false; 4], binding: false, typing: false, lens_preview: false, identify_monitor: None, hint: None, profile_switched: false, sonar_preview: false, sonar_arcs: [0.0; 8], sonar_level: 0.0, sonar_test: false, status: Status::default() };
        Self { state: Mutex::new(state), settings_hwnd: AtomicIsize::new(0), egui: OnceLock::new(), update: OnceLock::new(), saving: Mutex::new(()) }
    }

    /// Writes the config if a change is at least `min_age` old. The state lock is
    /// held only for the copy, never for the disk write. Call without holding it.
    pub fn save_pending(&self, min_age: Duration) {
        let _in_order = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let Some(cfg) = self.lock().take_due(min_age) else { return };
        if let Err(e) = cfg.save() {
            eprintln!("saving config failed, will retry: {e}");
            self.lock().save_failed();
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        // A panic elsewhere must not take the overlay down with it.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn show_settings(&self) {
        let hwnd = self.settings_hwnd.load(Ordering::Relaxed);
        if hwnd != 0 {
            bring_to_front(hwnd as _);
        }
        if let Some(ctx) = self.egui.get() {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Crosshair;

    #[test]
    fn a_failed_save_is_due_again() {
        let shared = Shared::new(Config::default());
        let mut st = shared.lock();
        st.mark_changed();
        assert!(st.take_due(Duration::ZERO).is_some());
        st.save_failed();
        assert!(st.take_due(Duration::ZERO).is_some(), "retried");
    }

    #[test]
    fn a_change_is_due_for_saving_once_and_only_when_old_enough() {
        let shared = Shared::new(Config::default());
        let mut st = shared.lock();
        assert!(st.take_due(Duration::ZERO).is_none(), "nothing changed");
        st.mark_changed();
        assert!(st.take_due(Duration::from_secs(60)).is_none(), "too fresh");
        assert!(st.take_due(Duration::ZERO).is_some(), "due now");
        assert!(st.take_due(Duration::ZERO).is_none(), "taken once");
    }

    #[test]
    fn the_note_says_hidden_with_its_key_before_waiting() {
        use crate::config::Hotkey;
        let shared = Shared::new(Config::default());
        let mut st = shared.lock();
        assert_eq!(st.hidden_note(), None, "shown");
        st.waiting = true;
        assert_eq!(st.hidden_note().as_deref(), Some("waiting for a game"));
        st.visible = false;
        st.cfg.hotkeys.toggle_crosshair = Hotkey::new(0x05);
        assert_eq!(st.hidden_note().as_deref(), Some("hidden (Mouse 4)"), "hidden first");
        st.cfg.hotkeys.toggle_crosshair = Hotkey::default();
        assert_eq!(st.tooltip(), "OpenCrosshair: Default, hidden", "no key, no \"(None)\"");
    }

    #[test]
    fn gui_edit_keeps_a_profile_switch_made_meanwhile() {
        let mut cfg = Config::default();
        cfg.profiles.push(Crosshair { name: "B".into(), ..Crosshair::default() });
        let shared = Shared::new(cfg.clone());
        let mut st = shared.lock();
        let before = st.cfg.clone();
        // The settings window edits a slider on profile 0 ...
        let mut edited = before.clone();
        edited.profiles[0].lines.length = 30.into();
        // ... while a hotkey switches to profile 1 during that frame.
        st.cfg.active = 1;
        st.apply_gui_edit(&before, edited);
        assert_eq!(st.cfg.active, 1, "the switch survives");
        assert_eq!(st.cfg.profiles[0].lines.length.get(), 30, "the edit lands");

        // A switch made in the window itself still wins.
        let before = st.cfg.clone();
        let mut edited = before.clone();
        edited.active = 0;
        st.apply_gui_edit(&before, edited);
        assert_eq!(st.cfg.active, 0);
    }
}
