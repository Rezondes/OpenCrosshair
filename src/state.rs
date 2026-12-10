//! State shared by the overlay thread, the settings window and the tray:
//! the config plus runtime flags, behind one mutex.

use crate::config::Config;
use crate::overlay::bring_to_front;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;

pub struct State {
    pub cfg: Config,
    /// Bumped on every config change so readers can skip unchanged frames.
    pub revision: u64,
    pub changed_at: Option<Instant>,
    pub visible: bool,
    pub zoom_on: bool,
    pub invert_on: bool,
    /// The settings window is waiting for a key to bind.
    pub binding: bool,
    /// A text field in the settings window has keyboard focus.
    pub typing: bool,
    /// The settings window shows the lens tab: outline both lens radii on screen.
    pub lens_preview: bool,
}

impl State {
    pub fn mark_changed(&mut self) {
        self.revision += 1;
        self.changed_at = Some(Instant::now());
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

    /// Saves now if anything changed since the last save.
    pub fn save_if_changed(&mut self) {
        if self.changed_at.take().is_some()
            && let Err(e) = self.cfg.save()
        {
            eprintln!("saving config failed: {e}");
        }
    }
}

pub struct Shared {
    pub state: Mutex<State>,
    pub settings_hwnd: AtomicIsize,
    pub egui: OnceLock<eframe::egui::Context>,
}

impl Shared {
    pub fn new(cfg: Config) -> Self {
        let state = State { cfg, revision: 0, changed_at: None, visible: true, zoom_on: false, invert_on: false, binding: false, typing: false, lens_preview: false };
        Self { state: Mutex::new(state), settings_hwnd: AtomicIsize::new(0), egui: OnceLock::new() }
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
    fn gui_edit_keeps_a_profile_switch_made_meanwhile() {
        let mut cfg = Config::default();
        cfg.profiles.push(Crosshair { name: "B".into(), ..Crosshair::default() });
        let shared = Shared::new(cfg.clone());
        let mut st = shared.lock();
        let before = st.cfg.clone();
        // The settings window edits a slider on profile 0 ...
        let mut edited = before.clone();
        edited.profiles[0].lines.length = 30;
        // ... while a hotkey switches to profile 1 during that frame.
        st.cfg.active = 1;
        st.apply_gui_edit(&before, edited);
        assert_eq!(st.cfg.active, 1, "the switch survives");
        assert_eq!(st.cfg.profiles[0].lines.length, 30, "the edit lands");

        // A switch made in the window itself still wins.
        let before = st.cfg.clone();
        let mut edited = before.clone();
        edited.active = 0;
        st.apply_gui_edit(&before, edited);
        assert_eq!(st.cfg.active, 0);
    }
}
