//! Profile sidebar, crosshair editor, preview and the delete confirmation.

use super::{App, card_full, color, slider};
use crate::config::{self, Config, Crosshair, DotShape, ImageLayer, Outline};
use crate::i18n::t;
use crate::render;
use crate::theme::{self, icon};
use eframe::egui::{self, Align2, Color32, CursorIcon, Id, Rect, RichText, Sense, TextureOptions, Ui, vec2};

/// Largest preview magnification; smaller boxes step down so the whole crosshair fits.
const PREVIEW_ZOOM_MAX: f32 = 4.0;
/// Editor column bounds on the crosshair page.
const EDITOR_MIN: f32 = 340.0;
const EDITOR_MAX: f32 = 420.0;
/// Preview box bounds; it takes the room the editor leaves.
const PREVIEW_MIN: f32 = 200.0;
const PREVIEW_MAX: f32 = 640.0;

impl App {
    pub(super) fn profiles(&mut self, ui: &mut Ui, cfg: &mut Config) {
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
                c.game.clear();
                cfg.profiles.insert(cfg.active + 1, c);
                cfg.active += 1;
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
        egui::ScrollArea::vertical().auto_shrink(false).max_height(ui.available_height() - 44.0).show(ui, |ui| {
            for i in 0..cfg.profiles.len() {
                if self.profile_row(ui, cfg, i) {
                    cfg.active = i;
                    self.confirm_delete = None;
                }
            }
        });
        ui.add_space(theme::SP_1);
        let can = cfg.profiles.len() > 1;
        let tip = if can { t("Asks before deleting.", "Fragt vor dem Löschen nach.") } else { t("The last profile cannot be deleted.", "Das letzte Profil kann nicht gelöscht werden.") };
        if ui.add_enabled_ui(can, |ui| theme::quiet_button(ui, icon::DELETE, theme::DANGER, t("Delete profile...", "Profil löschen..."))).inner.on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
            self.confirm_delete = Some(cfg.active);
        }
    }

    /// One profile row: hover fades in, the active one gets an accent tint and bar.
    fn profile_row(&mut self, ui: &mut Ui, cfg: &Config, i: usize) -> bool {
        let p = &cfg.profiles[i];
        let active = i == cfg.active;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if p.game.is_empty() { 30.0 } else { 42.0 }), Sense::click());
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
        if p.game.is_empty() {
            painter.text(egui::pos2(x, rect.center().y), Align2::LEFT_CENTER, name, body, theme::TEXT);
        } else {
            painter.text(egui::pos2(x, rect.top() + 13.0), Align2::LEFT_CENTER, name, body, theme::TEXT);
            let game = format!("{}  {}", icon::GAME, p.game);
            painter.text(egui::pos2(x, rect.top() + 30.0), Align2::LEFT_CENTER, game, egui::FontId::new(theme::SIZE_SMALL, theme::icon_family()), theme::TEXT_MUTED);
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
                ui.label(format!("\"{name}\" {}", t("will be deleted for good. This cannot be undone.", "wird endgültig gelöscht. Das lässt sich nicht rückgängig machen.")));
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

    fn preview(&mut self, ui: &mut Ui, c: &Crosshair, box_side: f32) {
        let fresh = matches!(&self.preview, Some((p, _)) if p == c);
        if !fresh {
            let pm = render::crosshair(&Crosshair { offset_x: 0, offset_y: 0, ..c.clone() });
            let side = pm.width() as usize;
            // Real alpha, so the backdrop and centre guides show through; nearest keeps pixels sharp.
            let img = egui::ColorImage::from_rgba_premultiplied([side, side], pm.data());
            let tex = ui.ctx().load_texture("preview", img, TextureOptions::NEAREST);
            self.preview = Some((c.clone(), tex));
        }
        let (_, tex) = self.preview.as_ref().unwrap();
        theme::card().show(ui, |ui| {
            ui.label(theme::section_title(t("Preview", "Vorschau")));
            ui.add_space(theme::SP_1);
            let (rect, _) = ui.allocate_exact_size(vec2(box_side, box_side), Sense::hover());
            let bg = theme::PREVIEW_BGS[self.preview_bg];
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(rect, theme::R_CONTROL, bg);
            // Scope glass: faint centre guides through the true centre (a pixel corner).
            // Texture side in pixels; odd, its middle pixel is the screen centre.
            let side = tex.resolution()[0];
            // Whole steps keep every screen pixel a sharp block.
            let ppp = ui.ctx().pixels_per_point();
            let zoom = ((box_side * ppp) / side as f32).floor().clamp(1.0, PREVIEW_ZOOM_MAX);
            let px = zoom / ppp;
            let center = rect.center();
            if self.center_guides {
                // Lighter on dark backdrops, darker on the light one.
                let toward = if bg.r() > 128 { Color32::BLACK } else { Color32::WHITE };
                let guide = egui::Stroke::new(1.0, theme::mix(bg, toward, 0.22));
                painter.line_segment([egui::pos2(rect.left(), center.y), egui::pos2(rect.right(), center.y)], guide);
                painter.line_segment([egui::pos2(center.x, rect.top()), egui::pos2(center.x, rect.bottom())], guide);
            }
            // The middle pixel's top-left corner sits on the box centre.
            let before_middle = (side / 2) as f32 * px;
            let img_rect = Rect::from_min_size(center - vec2(before_middle, before_middle), vec2(side as f32 * px, side as f32 * px));
            let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(tex.id(), img_rect, uv, Color32::WHITE);
            ui.add_space(theme::SP_1);
            // Wraps on a small preview instead of widening the card past it.
            ui.set_max_width(box_side);
            ui.horizontal_wrapped(|ui| {
                for (i, name) in [t("Dark", "Dunkel"), t("Gray", "Grau"), t("Light", "Hell")].into_iter().enumerate() {
                    ui.selectable_value(&mut self.preview_bg, i, name);
                }
                ui.add_space(theme::SP_2);
                ui.checkbox(&mut self.center_guides, t("Centre lines", "Mittellinien"));
            });
            ui.label(RichText::new(format!("{zoom}x")).small().color(theme::TEXT_MUTED));
        });
    }

    /// Editor left, preview right. The preview takes the room the editor leaves;
    /// wide windows split the editor into two columns instead of leaving a void.
    pub(super) fn crosshair_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        let active = cfg.active;
        let avail = ui.available_width();
        let card_pad = 2.0 * theme::SP_3;
        let two_columns = avail >= 2.0 * EDITOR_MIN + 2.0 * theme::SP_4 + PREVIEW_MAX * 0.6 + card_pad;
        let columns = if two_columns { 2.0 } else { 1.0 };
        let editor = ((avail - PREVIEW_MIN - card_pad - theme::SP_4 * columns) / columns).clamp(EDITOR_MIN, EDITOR_MAX);
        let editor_total = editor * columns + theme::SP_4 * (columns - 1.0);
        // The preview also stops at the height that keeps its controls on screen.
        let preview = (avail - editor_total - theme::SP_4 - card_pad).min(ui.available_height() - 110.0).clamp(PREVIEW_MIN, PREVIEW_MAX);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(editor_total);
                egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                    // Leave a lane for the scroll bar so it never sits on a card edge.
                    let lane = ui.available_width() - theme::SP_3;
                    let c = &mut cfg.profiles[active];
                    if two_columns {
                        let col = (lane - theme::SP_4) / 2.0;
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(col);
                                self.general_editor(ui, c);
                                lines_editor(ui, c);
                            });
                            ui.add_space(theme::SP_4);
                            ui.vertical(|ui| {
                                ui.set_width(col);
                                dot_and_ring_editor(ui, c);
                                self.image_editor(ui, c);
                            });
                        });
                    } else {
                        ui.set_max_width(lane);
                        self.general_editor(ui, c);
                        lines_editor(ui, c);
                        dot_and_ring_editor(ui, c);
                        self.image_editor(ui, c);
                    }
                    ui.add_space(theme::SP_4);
                });
            });
            ui.add_space(theme::SP_4);
            ui.vertical(|ui| self.preview(ui, &cfg.profiles[active], preview));
        });
    }

    fn general_editor(&mut self, ui: &mut Ui, c: &mut Crosshair) {
        card_full(ui, |ui| {
        ui.label(theme::section_title(t("Profile", "Profil")));
        egui::Grid::new("general").num_columns(2).spacing([theme::SP_3, theme::SP_2]).show(ui, |ui| {
            ui.label(t("Name", "Name"));
            ui.text_edit_singleline(&mut c.name);
            ui.end_row();
            ui.label(t("Game", "Spiel")).on_hover_text(t(
                "This profile turns on by itself when this program comes to the front.",
                "Dieses Profil wird automatisch aktiv, wenn dieses Programm in den Vordergrund kommt.",
            ));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut c.game).desired_width(150.0).hint_text(t("e.g. cs2.exe", "z. B. cs2.exe")));
                if theme::icon_only_button(ui, icon::OPEN, t("Pick the game's exe", "Exe des Spiels wählen")).clicked()
                    && let Some(path) = rfd::FileDialog::new().add_filter(t("Program", "Programm"), &["exe"]).pick_file()
                    && let Some(name) = path.file_name()
                {
                    c.game = name.to_string_lossy().to_lowercase();
                }
            });
            ui.end_row();
            ui.label(t("Opacity", "Deckkraft"));
            ui.add(egui::Slider::new(&mut c.opacity, 0.0..=1.0));
            ui.end_row();
            ui.label(t("Rotation", "Drehung"));
            ui.add(egui::Slider::new(&mut c.rotation, config::ROTATION).suffix("°"));
            ui.end_row();
            ui.label(t("Offset X / Y", "Versatz X / Y")).on_hover_text(t(
                "Moves the crosshair away from the screen center, in pixels.",
                "Verschiebt das Crosshair von der Bildschirmmitte, in Pixeln.",
            ));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut c.offset_x).range(config::OFFSET));
                ui.add(egui::DragValue::new(&mut c.offset_y).range(config::OFFSET));
                if ui.add_enabled_ui(c.offset_x != 0 || c.offset_y != 0, |ui| theme::icon_button(ui, icon::CENTER, t("Center", "Zentrieren"))).inner.clicked() {
                    (c.offset_x, c.offset_y) = (0, 0);
                }
            });
            ui.end_row();
        });
        });
    }

    fn image_editor(&mut self, ui: &mut Ui, c: &mut Crosshair) {
        card_full(ui, |ui| {
        ui.label(theme::section_title(t("Image", "Bild")));
        let side = config::MAX_IMAGE_SIDE;
        let text = format!(
            "{} {side}x{side} px. {}",
            t("A PNG drawn under the shapes above, at most", "Ein PNG unter den Formen oben, höchstens"),
            t("Turn off lines, dot and circle to use only the image.", "Linien, Punkt und Kreis ausschalten, um nur das Bild zu nutzen."),
        );
        ui.label(RichText::new(text).small().color(theme::TEXT_MUTED));
        ui.horizontal(|ui| {
            if theme::icon_button(ui, icon::IMAGE, t("Load PNG...", "PNG laden...")).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("PNG", &["png"]).pick_file()
            {
                let r = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| ImageLayer::from_png(&b));
                match r {
                    Ok(img) => {
                        c.image = ImageLayer { scale: c.image.scale, ..img };
                        self.ok(t("Image loaded.", "Bild geladen."));
                    }
                    Err(e) => self.fail(format!("{} {e}", t("Could not load image:", "Bild nicht geladen:"))),
                }
            }
            if ui.add_enabled_ui(!c.image.png.is_empty(), |ui| theme::icon_only_button(ui, icon::DELETE, t("Remove", "Entfernen"))).inner.clicked() {
                c.image = ImageLayer::default();
            }
        });
        if !c.image.png.is_empty() {
            ui.horizontal(|ui| {
                ui.label(format!("{}x{} px, {}", c.image.size.0, c.image.size.1, t("scale", "Skalierung")));
                ui.add(egui::Slider::new(&mut c.image.scale, config::IMAGE_SCALE).suffix("x").step_by(0.05));
            });
        }
        });
    }
}

fn lines_editor(ui: &mut Ui, c: &mut Crosshair) {
    let l = &mut c.lines;
    section(ui, "lines", t("Lines", "Linien"), &mut l.enabled, |ui| {
        slider(ui, t("Length", "Länge"), &mut l.length, config::LINE_LENGTH);
        slider(ui, t("Thickness", "Dicke"), &mut l.thickness, config::LINE_THICKNESS);
        slider(ui, t("Gap", "Abstand"), &mut l.gap, config::LINE_GAP);
        ui.label(t("T-style", "T-Form"));
        ui.checkbox(&mut l.t_style, t("no top line", "ohne obere Linie"));
        ui.end_row();
        color(ui, t("Color", "Farbe"), &mut l.color);
        outline(ui, &mut l.outline);
    });
}

fn dot_and_ring_editor(ui: &mut Ui, c: &mut Crosshair) {
    // Lines and dot share one center; mixed odd/even sizes cannot be both centered and sharp.
    let parity_clash = c.lines.visible() && c.dot.shape == DotShape::Square && c.lines.thickness % 2 != c.dot.size % 2;
    let d = &mut c.dot;
    section(ui, "dot", t("Center dot", "Mittelpunkt"), &mut d.enabled, |ui| {
        slider(ui, t("Size", "Größe"), &mut d.size, config::DOT_SIZE);
        if parity_clash {
            ui.label("");
            ui.small(t(
                "Tip: pick an even size with even line thickness (odd with odd), or the dot gets soft edges.",
                "Tipp: Bei gerader Liniendicke eine gerade Größe wählen (ungerade bei ungerader), sonst wird der Punkt an den Rändern weich.",
            ));
            ui.end_row();
        }
        ui.label(t("Shape", "Form"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut d.shape, DotShape::Square, t("Square", "Eckig"));
            ui.selectable_value(&mut d.shape, DotShape::Circle, t("Circle", "Rund"));
        });
        ui.end_row();
        color(ui, t("Color", "Farbe"), &mut d.color);
        outline(ui, &mut d.outline);
    });
    let r = &mut c.ring;
    section(ui, "ring", t("Circle", "Kreis"), &mut r.enabled, |ui| {
        slider(ui, t("Radius", "Radius"), &mut r.radius, config::RING_RADIUS);
        slider(ui, t("Thickness", "Dicke"), &mut r.thickness, config::RING_THICKNESS);
        color(ui, t("Color", "Farbe"), &mut r.color);
        outline(ui, &mut r.outline);
    });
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

fn section(ui: &mut Ui, id: &str, title: &str, enabled: &mut bool, body: impl FnOnce(&mut Ui)) {
    card_full(ui, |ui| {
        ui.checkbox(enabled, theme::section_title(title));
        if *enabled {
            ui.add_space(theme::SP_1);
            egui::Grid::new(id).num_columns(2).spacing([theme::SP_3, theme::SP_2]).show(ui, body);
        }
    });
}
