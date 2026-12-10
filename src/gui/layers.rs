//! Layer editor on the crosshair page: the layer list and the selected layer's card.

use super::crosshair::outline;
use super::{App, card_full, color, slider};
use crate::config::{self, Crosshair, Layer, Shape};
use crate::i18n::t;
use crate::theme::{self, icon};
use eframe::egui::{self, Align2, CursorIcon, Layout, Rect, RichText, Sense, Ui, vec2};

impl App {
    pub(super) fn layers_editor(&mut self, ui: &mut Ui, c: &mut Crosshair) {
        // The config can change under the selection (profile switch by hotkey, tray, game).
        self.layer = self.layer.min(c.layers.len().saturating_sub(1));
        card_full(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::section_title(t("Layers", "Ebenen")));
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    let room = c.layers.len() < config::MAX_LAYERS;
                    let full = format!("{} {}.", t("At most", "Höchstens"), config::MAX_LAYERS);
                    ui.add_enabled_ui(room, |ui| {
                        ui.menu_button((theme::icon_text(icon::ADD, theme::ICON_SIZE), RichText::new(t("Add layer", "Ebene hinzufügen"))), |ui| {
                            for shape in Shape::kinds() {
                                if ui.button(shape.kind_name()).clicked() {
                                    // Starts in the crosshair's color, so it fits in.
                                    let (name, color) = (format!("{} {}", shape.kind_name(), c.layers.len() + 1), c.main_color());
                                    c.layers.push(Layer { name, shape, color, ..Layer::default() });
                                    self.layer = c.layers.len() - 1;
                                    ui.close();
                                }
                            }
                        })
                    })
                    .response
                    .on_disabled_hover_text(full);
                });
            });
            if c.layers.is_empty() {
                ui.label(RichText::new(t("Extra shapes drawn over the lines, dot, circle and image.", "Zusätzliche Formen über Linien, Punkt, Kreis und Bild.")).small().color(theme::TEXT_MUTED));
                return;
            }
            ui.label(RichText::new(t("The top row lies on top.", "Die oberste Zeile liegt oben.")).small().color(theme::TEXT_MUTED));
            // Shown top layer first: the list reads like the stack it draws.
            for i in (0..c.layers.len()).rev() {
                if layer_row(ui, &mut c.layers[i], i == self.layer) {
                    self.layer = i;
                }
            }
            ui.add_space(theme::SP_1);
            let (i, n) = (self.layer, c.layers.len());
            ui.horizontal(|ui| {
                if ui.add_enabled_ui(i + 1 < n, |ui| theme::icon_only_button(ui, icon::UP, t("Move up", "Nach oben"))).inner.clicked() {
                    c.layers.swap(i, i + 1);
                    self.layer += 1;
                }
                if ui.add_enabled_ui(i > 0, |ui| theme::icon_only_button(ui, icon::DOWN, t("Move down", "Nach unten"))).inner.clicked() {
                    c.layers.swap(i, i - 1);
                    self.layer -= 1;
                }
                if ui.add_enabled_ui(n < config::MAX_LAYERS, |ui| theme::icon_only_button(ui, icon::COPY, t("Duplicate", "Duplizieren"))).inner.clicked() {
                    let mut copy = c.layers[i].clone();
                    copy.name.push_str(t(" copy", " Kopie"));
                    c.layers.insert(i + 1, copy);
                    self.layer += 1;
                }
                // Apart from the others, at the far end.
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::quiet_button(ui, icon::DELETE, theme::DANGER, t("Delete layer", "Ebene löschen")).clicked() {
                        c.layers.remove(i);
                        self.layer = i.saturating_sub(1);
                    }
                });
            });
        });
        if let Some(l) = c.layers.get_mut(self.layer) {
            layer_editor(ui, l);
        }
    }
}

/// One list row: the show switch, the name and the kind. A click on the row selects it.
fn layer_row(ui: &mut Ui, l: &mut Layer, selected: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    let (fill, _) = if selected {
        let tint = theme::mix(theme::SURFACE, theme::ACCENT, 0.16);
        theme::interaction_fill(ui, &resp, tint, tint, false)
    } else {
        theme::interaction_fill(ui, &resp, theme::SURFACE, theme::RAISED, true)
    };
    ui.painter().rect_filled(rect, theme::R_CONTROL, fill);
    if selected {
        ui.painter().rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 6.0), vec2(3.0, rect.height() - 12.0)), 2, theme::ACCENT);
    }
    let check = Rect::from_center_size(egui::pos2(rect.left() + theme::SP_3 + 10.0, rect.center().y), vec2(20.0, 20.0));
    ui.place(check, egui::Checkbox::without_text(&mut l.visible)).on_hover_text(t("Show", "Anzeigen"));
    let body = egui::FontId::proportional(theme::SIZE_BODY);
    let name_color = if l.visible { theme::TEXT } else { theme::TEXT_MUTED };
    let name = if l.name.trim().is_empty() { t("(unnamed)", "(ohne Namen)").to_string() } else { l.name.clone() };
    ui.painter().text(egui::pos2(check.right() + theme::SP_2, rect.center().y), Align2::LEFT_CENTER, name, body, name_color);
    let small = egui::FontId::proportional(theme::SIZE_SMALL);
    ui.painter().text(egui::pos2(rect.right() - theme::SP_3, rect.center().y), Align2::RIGHT_CENTER, l.shape.kind_name(), small, theme::TEXT_MUTED);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// The selected layer's settings: its sizes by kind, then color, place, turn and opacity.
fn layer_editor(ui: &mut Ui, l: &mut Layer) {
    card_full(ui, |ui| {
        ui.label(theme::section_title(&format!("{}: {}", t("Layer", "Ebene"), l.shape.kind_name())));
        theme::form_grid("layer").show(ui, |ui| {
            ui.label(t("Name", "Name"));
            ui.text_edit_singleline(&mut l.name);
            ui.end_row();
            match &mut l.shape {
                Shape::Cross { length, thickness, gap } => {
                    slider(ui, t("Length", "Länge"), length, config::LAYER_SIZE);
                    slider(ui, t("Thickness", "Dicke"), thickness, config::LINE_THICKNESS);
                    slider(ui, t("Gap", "Abstand"), gap, config::LAYER_SIZE);
                }
                Shape::Dot { size } => slider(ui, t("Size", "Größe"), size, config::DOT_SIZE),
                Shape::Ring { radius, thickness } => {
                    slider(ui, t("Radius", "Radius"), radius, config::LAYER_SIZE);
                    slider(ui, t("Thickness", "Dicke"), thickness, config::RING_THICKNESS);
                }
                Shape::Rect { width, height } => {
                    slider(ui, t("Width", "Breite"), width, config::RECT_SIDE);
                    slider(ui, t("Height", "Höhe"), height, config::RECT_SIDE);
                }
            }
            color(ui, t("Color", "Farbe"), &mut l.color);
            outline(ui, &mut l.outline);
            ui.label(t("Offset X / Y", "Versatz X / Y")).on_hover_text(t(
                "Moves the layer away from the crosshair center, in pixels. Scales and turns with the whole crosshair.",
                "Verschiebt die Ebene von der Crosshair-Mitte, in Pixeln. Skaliert und dreht sich mit dem ganzen Crosshair.",
            ));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut l.offset_x).range(config::LAYER_OFFSET));
                ui.add(egui::DragValue::new(&mut l.offset_y).range(config::LAYER_OFFSET));
                if ui.add_enabled_ui(l.offset_x != 0 || l.offset_y != 0, |ui| theme::icon_button(ui, icon::CENTER, t("Center", "Zentrieren"))).inner.clicked() {
                    (l.offset_x, l.offset_y) = (0, 0);
                }
            });
            ui.end_row();
            ui.label(t("Rotation", "Drehung"));
            ui.add(egui::Slider::new(&mut l.rotation, config::ROTATION).suffix("°"));
            ui.end_row();
            ui.label(t("Opacity", "Deckkraft"));
            ui.add(egui::Slider::new(&mut l.opacity, 0.0..=1.0));
            ui.end_row();
        });
    });
}
