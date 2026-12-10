//! Profile sidebar: the list, adding, duplicating, templates, and the delete confirmation.

use super::App;
use crate::config::{self, Config, Crosshair};
use crate::i18n::t;
use crate::theme::{self, icon};
use eframe::egui::{self, Align2, CursorIcon, Id, Rect, RichText, Sense, Ui, vec2};

/// With more profiles than this, the sidebar offers a filter by name.
const FILTER_FROM: usize = 10;

impl App {
    pub(super) fn profile_sidebar(&mut self, ui: &mut Ui, cfg: &mut Config) {
        ui.label(RichText::new(t("PROFILES", "PROFILE")).family(theme::display_family()).size(theme::SIZE_SECTION).color(theme::TEXT_MUTED));
        ui.add_space(theme::SP_1);
        ui.horizontal(|ui| {
            if theme::icon_button(ui, icon::ADD, t("New", "Neu")).clicked() {
                let name = format!("Crosshair {}", cfg.profiles.len() + 1);
                cfg.add_profile(Crosshair { name, ..Crosshair::default() });
            }
            if theme::icon_only_button(ui, icon::COPY, t("Duplicate", "Duplizieren")).clicked() {
                let mut c = cfg.crosshair().clone();
                c.name.push_str(t(" copy", " Kopie"));
                c.games.clear();
                c.hotkey = Default::default();
                cfg.insert_profile(cfg.active + 1, c);
            }
            ui.menu_button((theme::icon_text(icon::LIBRARY, theme::ICON_SIZE), RichText::new(t("Template", "Vorlage"))), |ui| {
                for p in config::presets() {
                    if ui.button(&p.name).clicked() {
                        cfg.add_profile(p);
                        ui.close();
                    }
                }
            });
        });
        ui.add_space(theme::SP_3);
        // Many profiles: a filter by name. With few it is cleared, so no list stays filtered unseen.
        if cfg.profiles.len() > FILTER_FROM {
            ui.add(egui::TextEdit::singleline(&mut self.profile_filter).hint_text(t("Filter by name", "Nach Namen filtern")).desired_width(f32::INFINITY));
            ui.add_space(theme::SP_2);
        } else {
            self.profile_filter.clear();
        }
        let filter = self.profile_filter.to_lowercase();
        egui::ScrollArea::vertical().auto_shrink(false).max_height(ui.available_height() - 44.0).show(ui, |ui| {
            // Rows of one list sit close, like the layer list.
            ui.spacing_mut().item_spacing.y = theme::SP_1;
            for i in 0..cfg.profiles.len() {
                if !filter.is_empty() && !cfg.profiles[i].name.to_lowercase().contains(&filter) {
                    continue;
                }
                if self.profile_row(ui, cfg, i) {
                    cfg.active = i;
                    self.confirm_delete = None;
                }
            }
        });
        ui.add_space(theme::SP_1);
        ui.horizontal(|ui| {
            let (i, n) = (cfg.active, cfg.profiles.len());
            if ui.add_enabled_ui(i > 0, |ui| theme::icon_only_button(ui, icon::UP, t("Move up", "Nach oben"))).inner.clicked() {
                cfg.swap_profiles(i, i - 1);
            }
            if ui.add_enabled_ui(i + 1 < n, |ui| theme::icon_only_button(ui, icon::DOWN, t("Move down", "Nach unten"))).inner.clicked() {
                cfg.swap_profiles(i, i + 1);
            }
            let can = n > 1;
            let tip = if can { t("Delete profile. Asks before deleting.", "Profil löschen. Fragt vor dem Löschen nach.") } else { t("The last profile cannot be deleted.", "Das letzte Profil kann nicht gelöscht werden.") };
            // Apart from the moves, at the far end.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled_ui(can, |ui| theme::quiet_button(ui, icon::DELETE, theme::DANGER, t("Delete...", "Löschen..."))).inner.on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
                    self.confirm_delete = Some(cfg.active);
                }
            });
        });
    }

    /// One profile row: hover fades in, the active one gets an accent tint and bar.
    fn profile_row(&mut self, ui: &mut Ui, cfg: &Config, i: usize) -> bool {
        let p = &cfg.profiles[i];
        let active = i == cfg.active;
        let games = games_summary(&p.games);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if games.is_none() { 30.0 } else { 42.0 }), Sense::click());
        let (fill, _) = if active {
            let tint = theme::mix(theme::BG, theme::ACCENT, 0.16);
            theme::interaction_fill(ui, &resp, tint, tint, false)
        } else {
            theme::interaction_fill(ui, &resp, theme::BG, theme::RAISED, true)
        };
        let painter = ui.painter();
        painter.rect_filled(rect, theme::R_CONTROL, fill);
        if active {
            painter.rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 6.0), vec2(3.0, rect.height() - 12.0)), 2, theme::ACCENT);
        }
        let name = if p.name.trim().is_empty() { t("(unnamed)", "(ohne Namen)").to_string() } else { p.name.clone() };
        let x = rect.left() + theme::SP_3;
        let body = egui::FontId::proportional(theme::SIZE_BODY);
        if let Some(games) = games {
            painter.text(egui::pos2(x, rect.top() + 13.0), Align2::LEFT_CENTER, name, body, theme::TEXT);
            let game = format!("{}  {games}", icon::GAME);
            painter.text(egui::pos2(x, rect.top() + 30.0), Align2::LEFT_CENTER, game, egui::FontId::new(theme::SIZE_SMALL, theme::icon_family()), theme::TEXT_MUTED);
        } else {
            painter.text(egui::pos2(x, rect.center().y), Align2::LEFT_CENTER, name, body, theme::TEXT);
        }
        resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
    }

    /// Delete confirmation: the screen dims and the choice sits in the middle, so a
    /// misclick in the sidebar cannot cost a crosshair someone tuned for hours.
    pub(super) fn delete_modal(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let Some(target) = self.confirm_delete.filter(|&i| i < cfg.profiles.len()) else {
            self.confirm_delete = None;
            return;
        };
        let name = cfg.profiles[target].name.clone();
        let mut delete = false;
        let mut cancel = false;
        let modal = egui::Modal::new(Id::unique("delete_profile"))
            .backdrop_color(theme::BACKDROP)
            .frame(egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::R_CARD).shadow(theme::SHADOW_POPUP).inner_margin(egui::Margin::same(theme::SP_4 as i8)))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.horizontal(|ui| {
                    ui.label(theme::icon_text(icon::DELETE, 18.0).color(theme::DANGER));
                    ui.label(theme::section_title(t("Delete profile?", "Profil löschen?")));
                });
                ui.add_space(theme::SP_2);
                ui.label(format!("\"{name}\" {}", t("will be deleted. Ctrl+Z brings it back.", "wird gelöscht. Strg+Z holt es zurück.")));
                ui.add_space(theme::SP_4);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::danger_button(ui, icon::DELETE, t("Delete", "Löschen")).clicked() {
                        delete = true;
                    }
                    if ui.button(t("Cancel", "Abbrechen")).clicked() {
                        cancel = true;
                    }
                });
            });
        // Escape and a click on the dimmed backdrop cancel.
        if cancel || modal.should_close() {
            self.confirm_delete = None;
        }
        if delete {
            cfg.remove_profile(target);
            self.confirm_delete = None;
            self.ok(format!("\"{name}\" {}", t("deleted.", "gelöscht.")));
        }
    }
}

/// A profile's games in a few words: the first, then "+2" for two more; `None` without one.
pub(super) fn games_summary(games: &[String]) -> Option<String> {
    let mut games = games.iter().filter(|g| !g.is_empty());
    match (games.next(), games.count()) {
        (None, _) => None,
        (Some(g), 0) => Some(g.clone()),
        (Some(g), more) => Some(format!("{g} +{more}")),
    }
}
