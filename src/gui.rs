//! Settings window. Closing it only hides it; the overlay and tray icon keep running.
//! This file holds the app state, the frame loop and small shared widgets;
//! `chrome`, `crosshair` and `pages` hold the window frame and the pages.

mod chrome;
mod crosshair;
mod pages;

use crate::config::{self, Bind, Config, Crosshair, DotShape, Hotkey, ImageLayer, KeyMode, Language, Lens, Outline};
use crate::i18n::{self, t};
use crate::input::{self, Capture, Captured};
use crate::state::Shared;
use crate::theme::{self, icon};
use crate::{render, system, tray};
use eframe::egui::{self, Align2, Color32, CursorIcon, Id, Rect, ResizeDirection, RichText, Sense, TextureHandle, TextureOptions, Ui, ViewportCommand, vec2};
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
    preview: Option<(Crosshair, TextureHandle)>,
    preview_bg: usize,
    import_text: String,
    /// Text, success, when it was raised.
    toast: Option<(String, bool, Instant)>,
    /// Title bar mark and the pixel side it was rendered at.
    icon: Option<(u32, TextureHandle)>,
    center_guides: bool,
    binding: Option<(Bind, Capture)>,
    /// Profile the delete confirmation is open for. Fixed when it opens, so a
    /// profile switch (F6/F7, tray) meanwhile cannot change what gets deleted.
    confirm_delete: Option<usize>,
    autostart: Option<bool>,
    /// Started from autostart: hide once eframe has shown the window.
    start_hidden: bool,
}

/// Text-heavy pages stop growing here; wider lines are harder to scan.
const PAGE_MAX_WIDTH: f32 = 760.0;

impl App {
    pub fn new(shared: Arc<Shared>, start_hidden: bool) -> Self {
        Self {
            shared,
            tab: Tab::Crosshair,
            preview: None,
            preview_bg: 0,
            import_text: String::new(),
            toast: None,
            icon: None,
            center_guides: true,
            binding: None,
            confirm_delete: None,
            autostart: None,
            start_hidden,
        }
    }

    fn hide_window(&self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
        let hwnd = self.shared.settings_hwnd.load(Ordering::Relaxed);
        if hwnd != 0 {
            unsafe { ShowWindow(hwnd as _, SW_HIDE) };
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
        let key = match capture.poll() {
            Captured::Pending => return,
            Captured::Cancelled => {
                self.binding = None;
                return;
            }
            Captured::Done(k) => k,
        };
        self.binding = None;
        *cfg.hotkey_mut(target) = key;
    }

    fn key_button(&mut self, ui: &mut Ui, label: &str, target: Bind, key: &mut Hotkey) {
        ui.label(label);
        let listening = self.binding.as_ref().is_some_and(|(b, _)| *b == target);
        let text = if listening { t("Press keys... (Esc or click cancels)", "Tasten drücken... (Esc oder Klick bricht ab)").to_string() } else { input::hotkey_name(key) };
        let label = (theme::icon_text(icon::KEYBOARD, theme::ICON_SIZE), RichText::new(text));
        if ui.add(egui::Button::new(label).selected(listening).min_size(vec2(220.0, 0.0))).clicked() {
            self.binding = Some((target, Capture::new()));
        }
        if ui.add_enabled_ui(key.key != 0, |ui| theme::icon_only_button(ui, icon::DELETE, t("Clear", "Entfernen"))).inner.clicked() {
            *key = Hotkey::default();
        }
        ui.end_row();
    }

}

fn color(ui: &mut Ui, label: &str, c: &mut [u8; 4]) {
    ui.label(label);
    ui.color_edit_button_srgba_unmultiplied(c);
    ui.end_row();
}

fn outline(ui: &mut Ui, o: &mut Outline) {
    ui.label(t("Outline", "Umrandung"));
    ui.horizontal(|ui| {
        ui.checkbox(&mut o.enabled, "");
        ui.spacing_mut().slider_width = 70.0;
        ui.add_enabled(o.enabled, egui::Slider::new(&mut o.thickness, config::OUTLINE));
        ui.add_enabled_ui(o.enabled, |ui| ui.color_edit_button_srgba_unmultiplied(&mut o.color));
    });
    ui.end_row();
}

fn slider(ui: &mut Ui, label: &str, v: &mut u32, range: std::ops::RangeInclusive<u32>) {
    ui.label(label);
    ui.add(egui::Slider::new(v, range));
    ui.end_row();
}

fn section(ui: &mut Ui, id: &str, title: &str, enabled: &mut bool, body: impl FnOnce(&mut Ui)) {
    card_full(ui, |ui| {
        ui.checkbox(enabled, theme::section_title(title));
        if *enabled {
            ui.add_space(theme::SP_1);
            egui::Grid::new(id).num_columns(2).spacing([theme::SP_3, theme::SP_2]).show(ui, body);
        }
    });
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

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(theme::TEXT_MUTED));
}

fn row_label(ui: &mut Ui, ic: char, text: &str) {
    ui.horizontal(|ui| {
        ui.label(theme::icon_text(ic, theme::ICON_SIZE).color(theme::TEXT_MUTED));
        ui.label(text);
    });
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
        let mut cfg = before.clone();
        self.poll_binding(&mut cfg, ctx.input(|i| i.viewport().focused.unwrap_or(true)));

        self.resize_edges(&ctx);
        egui::Panel::top("titlebar")
            .exact_size(chrome::TITLE_BAR_HEIGHT)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: theme::SP_3 as i8, ..Default::default() }))
            .show(ui, |ui| self.title_bar(ui, &cfg));
        egui::Panel::left("profiles")
            .resizable(false)
            .exact_size(230.0)
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::same(theme::SP_3 as i8)))
            .show(ui, |ui| self.profiles(ui, &mut cfg));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: theme::SP_2 as i8, right: theme::SP_4 as i8, top: theme::SP_2 as i8, bottom: 0 }))
            .show(ui, |ui| {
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
        self.toast(&ctx);

        let mut st = self.shared.lock();
        st.binding = self.binding.is_some();
        st.typing = ctx.egui_wants_keyboard_input();
        st.lens_preview = self.tab == Tab::Lenses;
        if cfg.language != before.language {
            i18n::set(cfg.language);
        }
        st.apply_gui_edit(&before, cfg);
        drop(st);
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
