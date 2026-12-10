//! Layer editor on the crosshair page: the layer list, the selected layer's card, its
//! pixel art and its animation.

use super::crosshair::{form_grid, outline, part_color};
use super::{App, card_full, fold_card, slider, title_row};
use crate::config::{self, Animation, Crosshair, Layer, PixelArt, Rgba, Shape};
use crate::i18n::t;
use crate::theme::{self, icon};
use eframe::egui::{self, Align2, CursorIcon, Layout, Rect, RichText, Sense, Ui, vec2};

impl App {
    /// The layer list, in the parts card: the title with "Add layer", the rows, then
    /// move, duplicate and delete for the selected layer.
    pub(super) fn layers_list(&mut self, ui: &mut Ui, c: &mut Crosshair) {
        // The config can change under the selection (profile switch by hotkey, tray, game).
        self.layer = self.layer.min(c.layers.len().saturating_sub(1));
        title_row(ui, |ui| {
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
        ui.add_space(theme::SP_1);
        if c.layers.is_empty() {
            ui.label(RichText::new(t("Extra shapes drawn over the lines, dot, circle and image.", "Zusätzliche Formen über Linien, Punkt, Kreis und Bild.")).small().color(theme::TEXT_MUTED));
            return;
        }
        ui.label(RichText::new(t("The top row lies on top.", "Die oberste Zeile liegt oben.")).small().color(theme::TEXT_MUTED));
        // Shown top layer first: the list reads like the stack it draws.
        ui.scope(|ui| {
            // Rows of one list sit close; the card's 8 px rhythm is for separate rows.
            ui.spacing_mut().item_spacing.y = theme::SP_1;
            for i in (0..c.layers.len()).rev() {
                if layer_row(ui, &mut c.layers[i], i == self.layer) {
                    self.layer = i;
                }
            }
        });
        // The last row's gap is the list's SP_1; with this the buttons sit SP_3 below.
        ui.add_space(theme::SP_2);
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
    }

    /// The selected layer's cards under the parts card: its settings, its pixel art, its
    /// animation.
    pub(super) fn layer_cards(&mut self, ui: &mut Ui, c: &mut Crosshair) {
        if let Some(l) = c.layers.get_mut(self.layer) {
            layer_editor(ui, l);
            if let Shape::Pixels(art) = &mut l.shape {
                pixel_editor(ui, art, &mut self.paint);
            }
            self.animation_editor(ui, l);
        }
    }

    /// The selected layer's keyframes: play or pause and the time strip on top, then the
    /// loop, then the selected keyframe. What plays is the preview; the overlay always plays.
    fn animation_editor(&mut self, ui: &mut Ui, l: &mut Layer) {
        let animated = l.animation.is_some();
        // Folds per layer, open at first where the layer has an animation. Keyed on that
        // too, so a profile switch or "Animate" opens it for an animated layer.
        let header = |ui: &mut Ui, _| {
            animated
                && ui
                    .with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        theme::quiet_button(ui, icon::DELETE, theme::DANGER, t("Remove", "Entfernen")).on_hover_text(t("Removes every keyframe of this layer.", "Entfernt alle Keyframes dieser Ebene.")).clicked()
                    })
                    .inner
        };
        let remove = fold_card(ui, egui::Id::unique(("layer_animation", self.layer, animated)), t("Animation", "Animation"), Some(animated), header, |ui| {
            let Some(a) = l.animation.as_mut() else {
                ui.label(RichText::new(t("Moves, turns, scales or fades this layer in a loop, on the overlay and in the preview.", "Bewegt, dreht, skaliert oder blendet diese Ebene in einer Schleife, im Overlay und in der Vorschau.")).small().color(theme::TEXT_MUTED));
                if theme::icon_button(ui, icon::ADD, t("Animate", "Animieren")).clicked() {
                    l.animation = Some(Animation::default());
                    self.keyframe = 1;
                }
                return;
            };
            self.keyframe = self.keyframe.min(a.keyframes.len().saturating_sub(1));
            let now = self.anim_ms() % a.length_ms.max(1) as u64;
            let seconds = |ms: u64| format!("{:.2} s", ms as f32 / 1000.0);
            ui.horizontal(|ui| {
                let (glyph, tip) = if self.anim_since.is_some() { (icon::PAUSE, t("Pause", "Anhalten")) } else { (icon::PLAY, t("Play", "Abspielen")) };
                if theme::icon_only_button(ui, glyph, tip).clicked() {
                    self.play_or_pause();
                }
                let width = ui.available_width() - 48.0 - theme::SP_2;
                let (seek, pick) = keyframe_strip(ui, a, now, self.keyframe, width);
                if let Some(ms) = seek {
                    self.seek(ms);
                }
                if let Some(i) = pick {
                    self.keyframe = i;
                }
                ui.label(RichText::new(seconds(now)).color(theme::TEXT_MUTED));
            });
            form_grid("animation").show(ui, |ui| {
                ui.label(t("Loop", "Schleife"));
                ui.scope(|ui| {
                    // The value box reads up to "10000 ms", 26 px wider than VALUE_W.
                    ui.spacing_mut().slider_width = theme::SLIDER_W - 26.0;
                    ui.add(egui::Slider::new(&mut a.length_ms, config::LOOP_MS).suffix(" ms"));
                });
                ui.end_row();
                ui.label(t("Motion", "Bewegung"));
                ui.checkbox(&mut a.ease, t("ease in and out of keyframes", "an Keyframes sanft an- und auslaufen"));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                let room = a.keyframes.len() < config::MAX_KEYFRAMES;
                let full = format!("{} {}.", t("At most", "Höchstens"), config::MAX_KEYFRAMES);
                // A fixed label: one that showed the time would change width while playing.
                let add = ui.add_enabled_ui(room, |ui| theme::icon_button(ui, icon::ADD, t("Add keyframe", "Keyframe hinzufügen")));
                if add.inner.on_hover_text(t("At the time shown next to the strip.", "Bei der Zeit neben der Leiste.")).on_disabled_hover_text(full).clicked() {
                    match a.keyframes.iter().position(|k| a.time_of(k) == now) {
                        Some(i) => self.keyframe = i,
                        // The pose shown now, so adding a keyframe changes nothing yet.
                        None => {
                            a.keyframes.push(a.pose(now));
                            self.keyframe = a.keyframes.len() - 1;
                        }
                    }
                }
            });
            let (i, loop_ms) = (self.keyframe, a.length_ms);
            let mut delete = false;
            if let Some(k) = a.keyframes.get_mut(i) {
                ui.add_space(theme::SP_1);
                title_row(ui, |ui| {
                    ui.label(RichText::new(format!("{} {}", t("Keyframe", "Keyframe"), i + 1)).family(theme::semibold_family()));
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        delete = theme::quiet_button(ui, icon::DELETE, theme::DANGER, t("Delete keyframe", "Keyframe löschen")).clicked();
                    });
                });
                form_grid("keyframe").show(ui, |ui| {
                    ui.label(t("Time", "Zeit"));
                    // Not clamped while only shown: a time past a shortened loop is kept for later.
                    ui.add(egui::DragValue::new(&mut k.at_ms).range(0..=loop_ms).clamp_existing_to_range(false).suffix(" ms"));
                    ui.end_row();
                    ui.label(t("Offset X / Y", "Versatz X / Y")).on_hover_text(t("Added to the layer's offset.", "Kommt zum Versatz der Ebene hinzu."));
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut k.offset_x).range(config::KEY_OFFSET));
                        ui.add(egui::DragValue::new(&mut k.offset_y).range(config::KEY_OFFSET));
                    });
                    ui.end_row();
                    ui.label(t("Rotation", "Drehung")).on_hover_text(t("Added to the layer's rotation; 360 is a whole turn.", "Kommt zur Drehung der Ebene hinzu; 360 ist eine ganze Umdrehung."));
                    ui.add(egui::Slider::new(&mut k.rotation, config::KEY_ROTATION).suffix("°"));
                    ui.end_row();
                    ui.label(t("Scale", "Skalierung"));
                    ui.add(egui::Slider::new(&mut k.scale, config::KEY_SCALE).suffix("x").step_by(0.05));
                    ui.end_row();
                    ui.label(t("Opacity", "Deckkraft")).on_hover_text(t("Times the layer's opacity.", "Mal die Deckkraft der Ebene."));
                    ui.add(egui::Slider::new(&mut k.opacity, 0.0..=1.0));
                    ui.end_row();
                });
            }
            if delete {
                a.keyframes.remove(i);
                self.keyframe = i.saturating_sub(1);
            }
        });
        if remove {
            l.animation = None;
        }
    }
}

/// The loop as a rail: a diamond per keyframe (the selected one lit) and a line at `now`.
/// Pressing scrubs; pressing on a diamond also picks that keyframe and jumps to it.
/// Returns the time to show and the keyframe picked.
fn keyframe_strip(ui: &mut Ui, a: &Animation, now: u64, selected: usize, width: f32) -> (Option<u64>, Option<usize>) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width.max(80.0), 28.0), Sense::click_and_drag());
    // Room for half a diamond at either end.
    let track = rect.shrink2(vec2(6.0, 0.0));
    let len = a.length_ms.max(1) as f32;
    let x_of = |ms: u64| track.left() + track.width() * ms.min(a.length_ms as u64) as f32 / len;
    let mut out = (None, None);
    if resp.is_pointer_button_down_on()
        && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
    {
        out.0 = Some((((pos.x - track.left()) / track.width()).clamp(0.0, 1.0) * len).round() as u64);
        let near = a.keyframes.iter().enumerate().map(|(i, k)| (i, a.time_of(k), (x_of(a.time_of(k)) - pos.x).abs())).filter(|k| k.2 <= 7.0);
        if ui.input(|i| i.pointer.any_pressed())
            && let Some((i, at, _)) = near.min_by(|a, b| a.2.total_cmp(&b.2))
        {
            out = (Some(at), Some(i));
        }
    }
    let painter = ui.painter();
    painter.rect_filled(Rect::from_center_size(track.center(), vec2(track.width(), 4.0)), 2, theme::CONTROL);
    for (i, k) in a.keyframes.iter().enumerate() {
        let c = egui::pos2(x_of(a.time_of(k)), rect.center().y);
        let fill = if i == selected { theme::ACCENT } else { theme::TEXT_MUTED };
        let d = 6.0;
        painter.add(egui::Shape::convex_polygon(vec![c - vec2(0.0, d), c + vec2(d, 0.0), c + vec2(0.0, d), c - vec2(d, 0.0)], fill, egui::Stroke::NONE));
    }
    let x = x_of(now);
    painter.line_segment([egui::pos2(x, rect.top() + 2.0), egui::pos2(x, rect.bottom() - 2.0)], egui::Stroke::new(2.0, theme::TEXT));
    resp.on_hover_cursor(CursorIcon::PointingHand);
    out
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
        title_row(ui, |ui| ui.label(theme::section_title(&format!("{}: {}", t("Layer", "Ebene"), l.shape.kind_name()))));
        ui.add_space(theme::SP_1);
        form_grid("layer").show(ui, |ui| {
            ui.label(t("Name", "Name"));
            ui.add(egui::TextEdit::singleline(&mut l.name).desired_width(theme::FIELD_W));
            ui.end_row();
            match &mut l.shape {
                Shape::Cross { length, thickness, gap } => {
                    length.edit(|v| slider(ui, t("Length", "Länge"), v, config::LAYER_SIZE));
                    thickness.edit(|v| slider(ui, t("Thickness", "Dicke"), v, config::LINE_THICKNESS));
                    gap.edit(|v| slider(ui, t("Gap", "Abstand"), v, config::LAYER_SIZE));
                }
                Shape::Dot { size } => size.edit(|v| slider(ui, t("Size", "Größe"), v, config::DOT_SIZE)),
                Shape::Ring { radius, thickness } => {
                    radius.edit(|v| slider(ui, t("Radius", "Radius"), v, config::LAYER_SIZE));
                    thickness.edit(|v| slider(ui, t("Thickness", "Dicke"), v, config::RING_THICKNESS));
                }
                Shape::Rect { width, height } => {
                    width.edit(|v| slider(ui, t("Width", "Breite"), v, config::RECT_SIDE));
                    height.edit(|v| slider(ui, t("Height", "Höhe"), v, config::RECT_SIDE));
                }
                Shape::Pixels(art) => {
                    ui.label(t("Cells", "Zellen")).on_hover_text(t("Width and height of the grid. Cells outside a smaller grid are lost.", "Breite und Höhe des Rasters. Zellen außerhalb eines kleineren Rasters gehen verloren."));
                    ui.horizontal(|ui| {
                        let (mut w, mut h) = (art.width, art.height);
                        w.edit(|v| ui.add(egui::DragValue::new(v).range(config::GRID_SIDE)));
                        ui.label("x");
                        h.edit(|v| ui.add(egui::DragValue::new(v).range(config::GRID_SIDE)));
                        if (w, h) != (art.width, art.height) {
                            art.resize(w, h);
                        }
                    });
                    ui.end_row();
                    art.pixel.edit(|v| slider(ui, t("Pixel size", "Pixelgröße"), v, config::PIXEL_SIZE));
                }
            }
            if !matches!(l.shape, Shape::Pixels(_)) {
                part_color(ui, &mut l.color, &mut l.adaptive);
                outline(ui, &mut l.outline);
            }
            ui.label(t("Offset X / Y", "Versatz X / Y")).on_hover_text(t(
                "Moves the layer away from the crosshair center, in pixels. Scales and turns with the whole crosshair.",
                "Verschiebt die Ebene von der Crosshair-Mitte, in Pixeln. Skaliert und dreht sich mit dem ganzen Crosshair.",
            ));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut l.offset_x).range(config::LAYER_OFFSET));
                ui.add(egui::DragValue::new(&mut l.offset_y).range(config::LAYER_OFFSET));
                if ui.add_enabled_ui(l.offset_x != 0 || l.offset_y != 0, |ui| theme::icon_only_button(ui, icon::CENTER, t("Center", "Zentrieren"))).inner.clicked() {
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

/// Grid editor for a pixel art layer: the left button paints, the right one erases.
fn pixel_editor(ui: &mut Ui, art: &mut PixelArt, paint: &mut Rgba) {
    card_full(ui, |ui| {
        title_row(ui, |ui| {
            ui.label(theme::section_title(t("Pixel art", "Pixelbild")));
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::quiet_button(ui, icon::DELETE, theme::DANGER, t("Clear", "Leeren")).on_hover_text(t("Clears every cell.", "Leert alle Zellen.")).clicked() {
                    art.set_rgba(&vec![0; art.rgba().len()]);
                }
                ui.color_edit_button_srgba_unmultiplied(paint);
                ui.label(t("Paint", "Farbe"));
            });
        });
        ui.add_space(theme::SP_1);
        ui.label(RichText::new(t("Left button paints, right button erases.", "Linke Maustaste malt, rechte radiert.")).small().color(theme::TEXT_MUTED));
        ui.add_space(theme::SP_1);
        let (w, h) = (art.width.get() as usize, art.height.get() as usize);
        let cell = (ui.available_width() / w.max(h) as f32).floor().clamp(4.0, 20.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(cell * w as f32, cell * h as f32), Sense::click_and_drag());
        let mut cells = art.rgba();
        let (pos, primary, secondary) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down(), i.pointer.secondary_down()));
        // Held down on the grid and dragged across it, like a brush.
        if resp.is_pointer_button_down_on()
            && let Some(pos) = pos.filter(|p| rect.contains(*p))
            && let Some(want) = if primary { Some(*paint) } else if secondary { Some([0; 4]) } else { None }
        {
            let x = (((pos.x - rect.left()) / cell) as usize).min(w - 1);
            let y = (((pos.y - rect.top()) / cell) as usize).min(h - 1);
            let i = (y * w + x) * 4;
            if cells[i..i + 4] != want {
                cells[i..i + 4].copy_from_slice(&want);
                art.set_rgba(&cells);
            }
        }
        let painter = ui.painter_at(rect);
        for (i, c) in cells.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % w, i / w);
            let r = Rect::from_min_size(rect.min + vec2(x as f32 * cell, y as f32 * cell), vec2(cell, cell));
            // A checkerboard shows through clear and see-through cells.
            painter.rect_filled(r, 0, if (x + y) % 2 == 0 { theme::RAISED } else { theme::LINE });
            painter.rect_filled(r, 0, egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]));
        }
        resp.on_hover_cursor(CursorIcon::Crosshair);
    });
}
