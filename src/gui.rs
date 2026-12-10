//! Settings window. Closing it only hides it; the overlay and tray icon keep running.
//! This file holds the app state, the frame loop and small shared widgets;
//! `chrome` holds the window frame, `profiles` the sidebar, `crosshair` and `pages` the pages,
//! `layers` the layer editor on the crosshair page, `history` undo and redo.

mod chrome;
mod crosshair;
mod history;
mod layers;
mod lenses;
mod pages;
mod profiles;

use crate::config::{Bind, Config, Crosshair, Hotkey};
use crate::i18n;
use crate::input::{Capture, Captured};
use crate::state::Shared;
use crate::theme;
use eframe::egui::{self, TextureHandle, Ui, ViewportCommand};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Crosshair,
    Lenses,
    Hotkeys,
    Share,
    General,
}

pub struct App {
    shared: Arc<Shared>,
    tab: Tab,
    /// The preview texture, the crosshair it shows and at which animation time.
    preview: Option<(Crosshair, u64, TextureHandle)>,
    /// When the preview may draw its next animation frame.
    preview_due: Option<Instant>,
    preview_bg: usize,
    /// The preview magnification picked with the mouse wheel; `None`: the largest that fits.
    preview_zoom: Option<u32>,
    import_text: String,
    /// Text, success, when it was raised.
    toast: Option<(String, bool, Instant)>,
    /// Title bar mark and the pixel side it was rendered at.
    logo: Option<(u32, TextureHandle)>,
    center_guides: bool,
    binding: Option<(Bind, Capture)>,
    /// Every binding as this frame started (`Config::binds`), to mark shared keys.
    bound: Vec<(Bind, Hotkey)>,
    /// The profile names as this frame started, to name profile keys.
    profile_names: Vec<String>,
    /// A key just bound that another action uses too, the key it had before, and when.
    clash: Option<(Bind, Hotkey, Instant)>,
    /// Profile the delete confirmation is open for. Fixed when it opens, so a
    /// profile switch (F6/F7, tray) meanwhile cannot change what gets deleted.
    confirm_delete: Option<usize>,
    /// The sidebar's filter by name (shown with many profiles).
    profile_filter: String,
    autostart: Option<bool>,
    /// Part selected in the parts panel of the Crosshair page.
    part: crosshair::Part,
    /// Layer selected in the layer editor; may point past the list after a profile switch.
    layer: usize,
    /// Pixel art brush color.
    paint: crate::config::Rgba,
    /// Keyframe selected in the animation card; may point past the list.
    keyframe: usize,
    /// Preview time of the layer animations: `anim_at` ms, plus the time since
    /// `anim_since` while playing.
    anim_at: u64,
    anim_since: Option<Instant>,
    /// The sonar preview texture and the arcs and settings it shows.
    sonar_preview: Option<(([f32; 8], crate::config::Sonar), TextureHandle)>,
    /// The copy of a config that could not be read at startup, and why restoring it
    /// failed, if it did. Shown until dismissed or restored.
    broken: Option<(std::path::PathBuf, Option<String>)>,
    /// A program the overlay may fail over, from `State::hint`, shown until closed.
    hint: Option<(String, crate::system::Trouble)>,
    /// The monitor entry under the pointer this frame, device name and number (see
    /// `State::identify_monitor`).
    identify: Option<(String, usize)>,
    /// A whole config read by "Import all settings...", waiting for replace or add.
    import_all: Option<Config>,
    /// Started from autostart: hide once eframe has shown the window.
    start_hidden: bool,
    history: history::History,
    /// The shared config as this window last left it, to tell changes made outside.
    seen: Config,
    /// When `seen` last changed, for committing typed text after a pause.
    seen_changed: Instant,
}

/// Text-heavy pages stop growing here; wider lines are harder to scan.
const PAGE_MAX_WIDTH: f32 = 760.0;
/// Typing in a field that keeps focus becomes an undo step after this pause.
const TYPING_PAUSE: Duration = Duration::from_secs(1);

impl App {
    pub fn new(shared: Arc<Shared>, start_hidden: bool, broken: Option<std::path::PathBuf>) -> Self {
        let cfg = shared.lock().cfg.clone();
        Self {
            shared,
            tab: Tab::Crosshair,
            preview: None,
            preview_due: None,
            preview_bg: 0,
            preview_zoom: None,
            import_text: String::new(),
            toast: None,
            logo: None,
            center_guides: true,
            binding: None,
            bound: cfg.binds(),
            profile_names: Vec::new(),
            clash: None,
            confirm_delete: None,
            profile_filter: String::new(),
            autostart: None,
            part: crosshair::Part::Lines,
            layer: 0,
            paint: [255, 255, 255, 255],
            keyframe: 0,
            anim_at: 0,
            anim_since: Some(Instant::now()),
            sonar_preview: None,
            broken: broken.map(|p| (p, None)),
            import_all: None,
            identify: None,
            hint: None,
            start_hidden,
            history: history::History::new(cfg.clone()),
            seen: cfg,
            seen_changed: Instant::now(),
        }
    }

    fn undo(&mut self, cfg: &mut Config) {
        if let Some(c) = self.history.undo(cfg) {
            *cfg = c;
        }
    }

    fn redo(&mut self, cfg: &mut Config) {
        if let Some(c) = self.history.redo(cfg) {
            *cfg = c;
        }
    }

    fn hide_window(&self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
        let hwnd = self.shared.settings_hwnd.load(Ordering::Relaxed);
        if hwnd != 0 {
            unsafe { ShowWindow(hwnd as _, SW_HIDE) };
        }
    }

    fn anim_ms(&self) -> u64 {
        self.anim_at + self.anim_since.map_or(0, |s| s.elapsed().as_millis() as u64)
    }

    /// Stops the preview animation at `ms`.
    fn seek(&mut self, ms: u64) {
        (self.anim_at, self.anim_since) = (ms, None);
    }

    fn play_or_pause(&mut self) {
        match self.anim_since.take() {
            Some(since) => self.anim_at += since.elapsed().as_millis() as u64,
            None => self.anim_since = Some(Instant::now()),
        }
    }

    fn ok(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), true, Instant::now()));
    }

    fn fail(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), false, Instant::now()));
    }

    fn close_to_tray(&mut self) {
        self.binding = None;
        self.clash = None;
        self.shared.save_pending(Duration::ZERO);
        self.hide_window();
    }

    /// `focused`: key state is global, so leaving the window (Alt+Tab) must end the
    /// capture, or the combo used to leave would be bound.
    fn poll_binding(&mut self, cfg: &mut Config, focused: bool) {
        if !focused {
            self.binding = None;
        }
        let Some((target, capture)) = &mut self.binding else { return };
        let target = *target;
        // The profile whose key is being bound was deleted meanwhile (undo).
        if let Bind::Profile(i) = target && i >= cfg.profiles.len() {
            self.binding = None;
            return;
        }
        let key = match capture.poll() {
            Captured::Pending => return,
            Captured::Cancelled => {
                self.binding = None;
                return;
            }
            Captured::Done(k) => k,
        };
        self.binding = None;
        let previous = *cfg.hotkey_mut(target);
        set_key(cfg, target, key);
        self.clash = (!target.sharing(&cfg.binds()).is_empty()).then_some((target, previous, Instant::now()));
    }

}

/// Binds `key` to `b`, without modifiers where `b` reads none.
fn set_key(cfg: &mut Config, b: Bind, key: Hotkey) {
    *cfg.hotkey_mut(b) = if b.ignores_modifiers() { Hotkey::new(key.key) } else { key };
}

fn color(ui: &mut Ui, label: &str, c: &mut [u8; 4]) {
    ui.label(label);
    ui.color_edit_button_srgba_unmultiplied(c);
    ui.end_row();
}

fn slider(ui: &mut Ui, label: &str, v: &mut u32, range: std::ops::RangeInclusive<u32>) {
    ui.label(label);
    ui.add(egui::Slider::new(v, range));
    ui.end_row();
}

/// A card header's reset button, at the right of the row it is placed in; true when
/// clicked. Disabled while the card already shows its defaults. The caller copies them in,
/// a normal edit that Ctrl+Z undoes.
fn reset_button(ui: &mut Ui, changed: bool) -> bool {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let tip = i18n::t("Reset to default", "Auf Standard zurücksetzen");
        ui.add_enabled_ui(changed, |ui| theme::icon_only_button(ui, theme::icon::RESET, tip)).inner.clicked()
    })
    .inner
}

/// A card's title row at one control's height, whether or not it holds buttons, so
/// every card's body starts at the same depth. The caller adds SP_1 before a body.
fn title_row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(ui.spacing().interact_size.y);
        add(ui)
    })
    .inner
}

/// A card's title with [`reset_button`] at the right, then the gap to the body
/// (SP_1 on top of the item spacing, as under the lens titles); true when reset was clicked.
fn card_title(ui: &mut Ui, title: &str, changed: bool) -> bool {
    let reset = title_row(ui, |ui| {
        ui.label(theme::section_title(title));
        reset_button(ui, changed)
    });
    ui.add_space(theme::SP_1);
    reset
}

/// A card titled `title`, `header` adding to its title row (told whether the body shows).
/// `fold`: the title folds the body away, open at first as given; `None`: a plain card.
fn fold_card<R>(ui: &mut Ui, id: egui::Id, title: &str, fold: Option<bool>, header: impl FnOnce(&mut Ui, bool) -> R, body: impl FnOnce(&mut Ui)) -> R {
    let mut out = None;
    card_full(ui, |ui| {
        let Some(open) = fold else {
            out = Some(title_row(ui, |ui| {
                ui.label(theme::section_title(title));
                header(ui, true)
            }));
            ui.add_space(theme::SP_1);
            body(ui);
            return;
        };
        let state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open);
        let shown = state.is_open();
        let mut toggle = false;
        let mut head = state.show_header(ui, |ui| {
            ui.set_min_height(ui.spacing().interact_size.y);
            let title = ui.add(egui::Label::new(theme::section_title(title)).sense(egui::Sense::click()));
            toggle = title.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            header(ui, shown)
        });
        if toggle {
            head.toggle();
        }
        let (_, inner, _) = head.body_unindented(|ui| {
            ui.add_space(theme::SP_1);
            body(ui);
        });
        out = Some(inner.inner);
    });
    out.expect("the card always shows its title")
}

/// A card that fills the width, followed by the gap between cards.
fn card_full(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    // Fixed from the outside, so cards in one column share one width.
    let inner = ui.available_width() - 2.0 * theme::SP_3;
    theme::card().show(ui, |ui| {
        ui.set_width(inner);
        body(ui);
    });
    ui.add_space(theme::SP_3);
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // eframe always shows the window after its first frame, so hide on the second.
        // ponytail: the window flashes for one frame; a tray-only start needs eframe support.
        // Frames, not ui() calls: egui may run several passes per frame.
        if self.start_hidden {
            if ctx.cumulative_frame_nr() > 0 {
                self.hide_window();
                self.start_hidden = false;
            } else {
                ctx.request_repaint();
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.close_to_tray();
        }

        let before = self.shared.lock().cfg.clone();
        if before != self.seen {
            self.history.rebase(&self.seen, &before);
        }
        let mut cfg = before.clone();
        self.poll_binding(&mut cfg, ctx.input(|i| i.viewport().focused.unwrap_or(true)));
        self.bound = cfg.binds();
        self.profile_names = cfg.profiles.iter().map(|p| p.name.clone()).collect();
        // A focused text field keeps Ctrl+Z for its own text undo; a key being bound takes any
        // combo; the delete confirmation must keep the profile it was opened for.
        if !ctx.text_edit_focused() && self.binding.is_none() && self.confirm_delete.is_none() {
            use egui::{Key, KeyboardShortcut, Modifiers};
            let (undo, redo) = ctx.input_mut(|i| {
                // Ctrl+Z also matches Ctrl+Shift+Z, so take the redo combo first.
                let redo = i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)) | i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Y));
                (i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Z)), redo)
            });
            if undo {
                self.undo(&mut cfg);
            }
            if redo {
                self.redo(&mut cfg);
            }
        }

        self.resize_edges(&ctx);
        egui::Panel::top("titlebar")
            .exact_size(chrome::TITLE_BAR_HEIGHT)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: theme::SP_3 as i8, ..Default::default() }))
            .show(ui, |ui| self.title_bar(ui, &mut cfg));
        egui::Panel::left("profiles")
            .resizable(false)
            .exact_size(230.0)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::same(theme::SP_3 as i8)))
            .show(ui, |ui| self.profile_sidebar(ui, &mut cfg));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: theme::SP_2 as i8, right: theme::SP_4 as i8, top: theme::SP_2 as i8, bottom: 0 }))
            .show(ui, |ui| {
                self.broken_banner(ui, &mut cfg);
                self.hint_banner(ui);
                self.tab_bar(ui);
                ui.add_space(theme::SP_3);
                match self.tab {
                    Tab::Crosshair => self.crosshair_tab(ui, &mut cfg),
                    Tab::Lenses => egui::ScrollArea::vertical().show(ui, |ui| self.lenses_tab(ui, &mut cfg)).inner,
                    tab => {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.set_max_width(PAGE_MAX_WIDTH);
                            match tab {
                                Tab::Hotkeys => self.hotkeys_tab(ui, &mut cfg),
                                Tab::Share => self.share_tab(ui, &mut cfg),
                                _ => self.general_tab(ui, &mut cfg),
                            }
                        });
                    }
                }
            });
        self.delete_modal(&ctx, &mut cfg);
        self.import_all_modal(&ctx, &mut cfg);
        // The clash notice takes the toast's place until answered.
        if self.clash.is_some() {
            self.clash_notice(&ctx, &mut cfg);
        } else {
            self.toast(&ctx);
        }

        let mut st = self.shared.lock();
        st.binding = self.binding.is_some();
        st.typing = ctx.egui_wants_keyboard_input();
        st.lens_preview = self.tab == Tab::Lenses;
        st.identify_monitor = self.identify.take();
        if let Some(h) = st.hint.take() {
            self.hint = Some(h);
        }
        st.sonar_preview = self.tab == Tab::General;
        if cfg.language != before.language {
            i18n::set(cfg.language);
        }
        if st.cfg != before {
            // Changed outside the window during this frame.
            self.history.rebase(&before, &st.cfg);
        }
        st.apply_gui_edit(&before, cfg);
        if st.cfg != self.seen {
            self.seen = st.cfg.clone();
            self.seen_changed = Instant::now();
        }
        drop(st);
        // One step per action: a drag or paint stroke on release, typing once the field
        // loses focus or pauses.
        let typing = ctx.text_edit_focused() && self.seen_changed.elapsed() < TYPING_PAUSE;
        if !typing && !ctx.input(|i| i.pointer.any_down()) {
            self.history.commit(&self.seen);
        }
        if self.binding.is_some() {
            ctx.request_repaint();
        } else {
            // Pick up profile switches made by hotkeys, tray or game detection.
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    fn on_exit(&mut self) {
        self.shared.save_pending(Duration::ZERO);
    }
}
