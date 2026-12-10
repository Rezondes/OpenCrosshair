//! Undo and redo for edits made in the settings window: whole-config snapshots,
//! kept in memory only, never saved.

use crate::config::Config;

/// Older steps fall off the end.
const MAX_STEPS: usize = 100;

pub(super) struct History {
    undo: Vec<Config>,
    redo: Vec<Config>,
    /// The last committed state; the next step is taken against it.
    base: Config,
}

impl History {
    pub(super) fn new(cfg: Config) -> Self {
        Self { undo: Vec::new(), redo: Vec::new(), base: cfg }
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Records `now` as one step if it differs from the last committed state.
    pub(super) fn commit(&mut self, now: &Config) {
        if *now == self.base {
            return;
        }
        if self.undo.len() == MAX_STEPS {
            self.undo.remove(0);
        }
        self.undo.push(std::mem::replace(&mut self.base, now.clone()));
        self.redo.clear();
    }

    /// The state before the last step. An edit still in progress in `now` counts as that step.
    pub(super) fn undo(&mut self, now: &Config) -> Option<Config> {
        self.commit(now);
        let prev = self.undo.pop()?;
        self.redo.push(std::mem::replace(&mut self.base, prev.clone()));
        Some(prev)
    }

    /// The state the last undo left. An edit still in progress in `now` is a new step and ends redo.
    pub(super) fn redo(&mut self, now: &Config) -> Option<Config> {
        self.commit(now);
        let next = self.redo.pop()?;
        self.undo.push(std::mem::replace(&mut self.base, next.clone()));
        Some(next)
    }

    /// Something outside the window (hotkey, tray, game, mouse wheel) changed `was` into `now`.
    /// That is no step and undo must not revert it: a profile switch and the programs told
    /// a hint (`hinted_exes`) are carried into every snapshot; any other outside change
    /// clears the history.
    pub(super) fn rebase(&mut self, was: &Config, now: &Config) {
        if (Config { active: was.active, hinted_exes: was.hinted_exes.clone(), ..now.clone() }) != *was {
            *self = Self::new(now.clone());
            return;
        }
        for c in self.undo.iter_mut().chain(&mut self.redo).chain([&mut self.base]) {
            c.active = now.active.min(c.profiles.len() - 1);
            c.hinted_exes.clone_from(&now.hinted_exes);
        }
        // A step that only switched profiles is gone now; an undo must never do nothing.
        for stack in [&mut self.undo, &mut self.redo] {
            stack.dedup();
            if stack.last() == Some(&self.base) {
                stack.pop();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Crosshair;

    fn with_length(n: u32) -> Config {
        let mut c = Config::default();
        c.profiles[0].lines.length = n.into();
        c
    }

    #[test]
    fn undo_and_redo_walk_the_steps_in_order() {
        let mut h = History::new(with_length(1));
        h.commit(&with_length(2));
        h.commit(&with_length(3));
        assert_eq!(h.undo(&with_length(3)), Some(with_length(2)));
        assert_eq!(h.undo(&with_length(2)), Some(with_length(1)));
        assert_eq!(h.undo(&with_length(1)), None, "nothing left");
        assert_eq!(h.redo(&with_length(1)), Some(with_length(2)));
        assert_eq!(h.redo(&with_length(2)), Some(with_length(3)));
        assert_eq!(h.redo(&with_length(3)), None);
    }

    #[test]
    fn a_new_edit_clears_redo() {
        let mut h = History::new(with_length(1));
        h.commit(&with_length(2));
        h.undo(&with_length(2));
        assert!(h.can_redo());
        h.commit(&with_length(5));
        assert!(!h.can_redo());
        assert_eq!(h.undo(&with_length(5)), Some(with_length(1)));
    }

    #[test]
    fn an_unchanged_config_is_no_step() {
        let mut h = History::new(with_length(1));
        h.commit(&with_length(1));
        assert!(!h.can_undo());
    }

    #[test]
    fn an_edit_in_progress_is_undone_as_one_step() {
        let mut h = History::new(with_length(1));
        assert_eq!(h.undo(&with_length(9)), Some(with_length(1)));
        assert_eq!(h.redo(&with_length(1)), Some(with_length(9)));
    }

    #[test]
    fn keeps_at_most_100_steps() {
        let mut h = History::new(with_length(0));
        for n in 1..=150 {
            h.commit(&with_length(n));
        }
        let mut last = with_length(150);
        while let Some(c) = h.undo(&last) {
            last = c;
        }
        assert_eq!(last, with_length(50));
    }

    #[test]
    fn an_outside_profile_switch_is_kept_by_undo() {
        let mut two = with_length(1);
        two.profiles.push(Crosshair { name: "B".into(), ..Crosshair::default() });
        let mut h = History::new(two.clone());
        let mut edited = two.clone();
        edited.profiles[0].lines.length = 2.into();
        h.commit(&edited);
        // A hotkey switches to profile 1.
        let mut switched = edited.clone();
        switched.active = 1;
        h.rebase(&edited, &switched);
        h.commit(&switched);
        assert!(h.can_undo(), "the switch is no step of its own");
        let undone = h.undo(&switched).unwrap();
        assert_eq!((undone.active, undone.profiles[0].lines.length.get()), (1, 1), "the edit is undone, the switch stays");
    }

    #[test]
    fn a_window_profile_switch_overtaken_by_an_outside_one_leaves_no_empty_step() {
        let mut two = with_length(1);
        two.profiles.push(Crosshair { name: "B".into(), ..Crosshair::default() });
        let mut h = History::new(two.clone());
        let mut picked = two.clone();
        picked.active = 1; // picked in the sidebar
        h.commit(&picked);
        h.rebase(&picked, &two); // a hotkey switches back to profile 0
        assert!(!h.can_undo());
    }

    #[test]
    fn a_program_told_a_hint_meanwhile_keeps_undo_and_stays_told() {
        let mut h = History::new(with_length(1));
        h.commit(&with_length(2));
        let mut hinted = with_length(2);
        hinted.hinted_exes.push("game.exe".into());
        h.rebase(&with_length(2), &hinted);
        let undone = h.undo(&hinted).unwrap();
        assert_eq!((undone.profiles[0].lines.length.get(), undone.hinted_exes.len()), (1, 1));
    }

    #[test]
    fn another_outside_change_clears_the_history() {
        let mut h = History::new(with_length(1));
        h.commit(&with_length(2));
        let mut zoomed = with_length(2);
        zoomed.zoom.factor = crate::config::ZoomFactor::new(zoomed.zoom.factor.get() + 1.0);
        h.rebase(&with_length(2), &zoomed);
        h.commit(&zoomed);
        assert!(!h.can_undo() && !h.can_redo());
    }
}
