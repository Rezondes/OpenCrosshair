//! The lenses page: the zoom, inversion, filter and motion lens cards, the filter look,
//! the zoom steps and when the motion marks pause.

use super::{App, card_full, card_title, color, reset_button, slider};
use super::pages::hint;
use crate::config::{self, Bind, ColorGrade, ColorVision, Config, Hotkey, KeyMode, Lens, LensLook, LensPosition, LensRadius, LensShape, MotionPause, Smoothing, ZoomSteps};
use crate::i18n::t;
use crate::input;
use crate::render;
use crate::theme::{self, icon};
use eframe::egui::{self, Color32, RichText, Sense, Ui, vec2};

impl App {
    pub(super) fn lenses_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        hint(ui, t(
            "All lenses sit on the screen center; the zoom can also show the magnified center in a corner. While this tab is open, their shapes are outlined on the screen in the colors next to the titles. The screen is filtered first, then inverted, then marked where it moved, then zoomed, so the zoom magnifies the other three.",
            "Alle Lupen sitzen in der Bildschirmmitte; der Zoom kann die vergrößerte Mitte auch in einer Ecke zeigen. Solange dieser Tab offen ist, sind ihre Formen auf dem Bildschirm in den Farben neben den Titeln eingezeichnet. Der Bildschirm wird erst gefiltert, dann invertiert, dann bei Bewegung markiert, dann gezoomt, der Zoom vergrößert also die drei anderen mit.",
        ));
        ui.add_space(theme::SP_2);
        let mut own = cfg.crosshair().lenses.is_some();
        let label = format!("{} {}", t("Own lenses for the profile", "Eigene Lupen für das Profil"), cfg.crosshair().name);
        if ui.checkbox(&mut own, label).on_hover_text(t(
            "This profile keeps its own lens shapes, sizes, magnification, filter look and motion marks. Keys and when the marks hide stay the same for all profiles.",
            "Dieses Profil behält eigene Lupenformen, Größen, Vergrößerung, Filter-Look und Bewegungsmarkierung. Die Tasten und wann die Markierung pausiert bleiben für alle Profile gleich.",
        )).changed() {
            let look = cfg.lenses();
            let active = cfg.active;
            cfg.profiles[active].lenses = own.then_some(look);
        }
        theme::form_grid("fade").show(ui, |ui| {
            ui.label(t("Fade in and out", "Ein- und Ausblenden"));
            ui.add(egui::Slider::new(&mut cfg.lens_fade_ms, config::LENS_FADE_MS).suffix(" ms"));
            ui.end_row();
            ui.label(t("Zoom changes", "Zoomwechsel"));
            ui.checkbox(&mut cfg.smooth_zoom, t("glide to the new magnification", "zur neuen Vergrößerung gleiten"));
            ui.end_row();
        });
        let status = self.shared.lock().status.clone();
        match status.lens_gpu {
            Some(true) => hint(ui, t("Lenses run on the GPU.", "Die Lupen laufen auf der GPU.")),
            Some(false) => {
                ui.colored_label(theme::DANGER, t(
                    "Lenses run on the CPU fallback: sharpness, outlines, motion marks and smoothing are off.",
                    "Die Lupen laufen im CPU-Rückfall: Schärfe, Konturen, Bewegungsmarkierung und Glättung sind aus.",
                ));
            }
            None => {}
        }
        if status.mouse_hook_refused {
            ui.colored_label(theme::DANGER, t(
                "Windows refused the mouse hook: the wheel does not zoom and the motion marks do not hide while the mouse moves.",
                "Windows hat den Maus-Hook abgelehnt: Das Mausrad zoomt nicht und die Bewegungsmarkierung pausiert nicht, solange sich die Maus bewegt.",
            ));
        }
        ui.add_space(theme::SP_2);
        // Side by side when both cards get their full width, stacked otherwise.
        const LENS_CARD: f32 = 420.0;
        let side_by_side = ui.available_width() >= 2.0 * LENS_CARD + theme::SP_4;
        let width = if side_by_side { (ui.available_width() - theme::SP_4) / 2.0 } else { ui.available_width() }.min(520.0);
        // Edited as one copy, stored back where each part belongs (see Config::set_lenses).
        let mut look = cfg.lenses();
        if side_by_side {
            ui.horizontal_top(|ui| {
                self.lens_card(ui, &mut look, cfg, Bind::Zoom, width);
                ui.add_space(theme::SP_4);
                self.lens_card(ui, &mut look, cfg, Bind::Invert, width);
            });
            ui.horizontal_top(|ui| {
                self.lens_card(ui, &mut look, cfg, Bind::Filter, width);
                ui.add_space(theme::SP_4);
                look_card(ui, &mut look.grade, width);
            });
        } else {
            self.lens_card(ui, &mut look, cfg, Bind::Zoom, width);
            self.lens_card(ui, &mut look, cfg, Bind::Invert, width);
            self.lens_card(ui, &mut look, cfg, Bind::Filter, width);
            look_card(ui, &mut look.grade, width);
        }
        self.lens_card(ui, &mut look, cfg, Bind::Motion, width);
        cfg.set_lenses(look);
    }

    /// The lens of `bind` in `look`. `cfg` holds what only one card shows and is not part of
    /// a look: the zoom's wheel switch and step key, the motion lens's pauses.
    fn lens_card(&mut self, ui: &mut Ui, look: &mut LensLook, cfg: &mut Config, bind: Bind, width: f32) {
        ui.vertical(|ui| {
            ui.set_width(width);
            card_full(ui, |ui| {
                let (lens, ic, title, color, id, i) = match bind {
                    Bind::Zoom => (&mut look.zoom, icon::ZOOM, t("Zoom", "Zoom"), render::ZOOM_PREVIEW, "zoom", 0),
                    Bind::Invert => (&mut look.invert, icon::INVERT, t("Color inversion", "Farbinvertierung"), render::INVERT_PREVIEW, "invert", 1),
                    Bind::Filter => (&mut look.filter, icon::FILTER, t("Visibility filter", "Sichtfilter"), render::FILTER_PREVIEW, "filter", 2),
                    _ => (&mut look.motion, icon::MOTION, t("Motion", "Bewegung"), render::MOTION_PREVIEW, "motion", 3),
                };
                let on = self.shared.lock().lens_on[i];
                // Back to the look of a fresh config; the key stays, it belongs to the Hotkeys tab.
                let d = Config::default();
                let default = Lens { key: lens.key, ..[d.zoom, d.invert, d.filter, d.motion][i] };
                let pause = MotionPause { keys: cfg.motion_pause.keys, ..d.motion_pause };
                let changed = *lens != default || (bind == Bind::Zoom && cfg.zoom_wheel != d.zoom_wheel) || (bind == Bind::Motion && cfg.motion_pause != pause);
                let (flip, reset) = lens_title(ui, ic, title, color, on, changed);
                if flip {
                    self.shared.lock().flip_lens(i);
                }
                if reset {
                    *lens = default;
                    match bind {
                        Bind::Zoom => cfg.zoom_wheel = d.zoom_wheel,
                        Bind::Motion => cfg.motion_pause = pause,
                        _ => {}
                    }
                }
                if bind == Bind::Motion {
                    hint(ui, t(
                        "Marks in the tint what changed since the last frame, over the live screen. Needs the GPU path; on the CPU fallback (Remote Desktop) only the border shows.",
                        "Markiert in der Farbe, was sich seit dem letzten Bild geändert hat, über dem laufenden Bild. Braucht den GPU-Weg; im CPU-Rückfall (Remote Desktop) erscheint nur der Rand.",
                    ));
                    ui.colored_label(theme::DANGER, t(
                        "Only works while the view stands still: any camera movement changes the whole screen. Some games and anti-cheat systems may treat such aids as unfair; check their rules first.",
                        "Wirkt nur, solange die Ansicht stillsteht: jede Kamerabewegung ändert den ganzen Bildschirm. Manche Spiele und Anti-Cheat-Systeme können solche Hilfen als unfair werten; prüfe vorher ihre Regeln.",
                    ));
                    ui.add_space(theme::SP_1);
                }
                lens_editor(ui, id, lens, bind);
                if bind == Bind::Zoom {
                    ui.checkbox(&mut cfg.zoom_wheel, t("Mouse wheel zooms while the lens is on", "Mausrad zoomt, solange die Lupe an ist"));
                }
                egui::Grid::new((id, "key")).num_columns(3).show(ui, |ui| {
                    if bind == Bind::Zoom && cfg.zoom_wheel {
                        self.key_button(ui, t("Wheel only while held", "Mausrad nur solange gedrückt"), Bind::ZoomWheelHold, &mut cfg.hotkeys.zoom_wheel_hold);
                    }
                    self.key_button(ui, t("Key", "Taste"), bind, &mut lens.key);
                    if bind == Bind::Zoom {
                        let steps: Vec<String> = lens.steps.sorted().iter().map(|v| format!("{v}x").replace('.', t(".", ","))).collect();
                        let label = format!("{} {}", t("Key for", "Taste für"), steps.join(" / "));
                        self.key_button(ui, &label, Bind::ZoomStep, &mut cfg.hotkeys.zoom_step);
                    }
                });
                if bind == Bind::Zoom {
                    egui::CollapsingHeader::new(t("Customize steps", "Stufen anpassen")).id_salt("zoom_steps").show(ui, |ui| zoom_steps_editor(ui, &mut lens.steps));
                }
                if bind == Bind::Motion {
                    self.motion_pause(ui, &mut cfg.motion_pause, &cfg.hotkeys.movement);
                }
            });
        });
    }

    /// When the motion marks hide: the camera moves, so the whole view would be marked.
    fn motion_pause(&mut self, ui: &mut Ui, p: &mut MotionPause, movement: &[Hotkey]) {
        ui.add_space(theme::SP_2);
        ui.label(theme::section_title(t("Hide the marks while the view moves", "Markierung ausblenden, solange sich die Ansicht bewegt")));
        egui::Grid::new("motion_pause").num_columns(3).show(ui, |ui| {
            ui.label(t("Automatic", "Automatisch"));
            ui.checkbox(&mut p.auto, t("when much of the lens changes at once", "wenn sich ein großer Teil der Lupe auf einmal ändert"));
            ui.end_row();
            if p.auto {
                ui.label(t("More than", "Mehr als"));
                ui.add(egui::Slider::new(&mut p.share, config::MOTION_SHARE).suffix(" %"));
                ui.end_row();
            }
            ui.label(t("Movement keys", "Bewegungstasten"));
            let held = format!("{} ({})", t("while one is held", "solange eine gedrückt ist"), input::hotkey_names(movement));
            ui.checkbox(&mut p.move_keys, held).on_hover_text(t("The movement keys are set on the Hotkeys tab.", "Die Bewegungstasten stehen im Tab Hotkeys."));
            ui.end_row();
            for (i, key) in p.keys.iter_mut().enumerate() {
                self.key_button(ui, &format!("{} {}", t("Also while held", "Auch solange gedrückt"), i + 1), Bind::MotionPause(i as u8), key);
            }
            ui.label(t("Mouse", "Maus"));
            ui.checkbox(&mut p.mouse, t("while the mouse moves", "solange sich die Maus bewegt")).on_hover_text(t(
                "Watches the mouse with a low-level mouse hook, the same as wheel zooming uses. Some anti-cheat systems dislike such hooks.",
                "Beobachtet die Maus mit einem Low-Level-Maus-Hook, wie ihn auch das Zoomen per Mausrad nutzt. Manche Anti-Cheat-Systeme mögen solche Hooks nicht.",
            ));
            ui.end_row();
            ui.label(t("Keep hidden for", "Danach noch ausblenden"));
            ui.add(egui::Slider::new(&mut p.hold_ms, config::MOTION_HOLD_MS).suffix(" ms"));
            ui.end_row();
        });
    }
}

/// The card title with the lens's reset (enabled when `changed`) and on/off buttons at the
/// right; whether each was clicked.
fn lens_title(ui: &mut Ui, ic: char, text: &str, color: [u8; 4], on: bool, changed: bool) -> (bool, bool) {
    let clicked = ui.horizontal(|ui| {
        ui.label(theme::icon_text(ic, 16.0));
        ui.label(theme::section_title(text));
        // Same colour as the ring this lens draws on the screen while the tab is open.
        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        let [r, g, b, a] = color;
        ui.painter().circle_filled(dot.center(), 5.0, Color32::from_rgba_unmultiplied(r, g, b, a));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = (theme::icon_text(icon::POWER, theme::ICON_SIZE), RichText::new(if on { t("On", "An") } else { t("Off", "Aus") }));
            let flip = ui.add(egui::Button::new(label).selected(on).min_size(vec2(64.0, 0.0))).on_hover_text(t(
                "Switches the lens on or off, like its key in toggle mode. Also shows when a key switched it.",
                "Schaltet die Lupe an oder aus, wie ihre Taste im Umschaltmodus. Zeigt auch, wenn eine Taste sie geschaltet hat.",
            )).clicked();
            (flip, reset_button(ui, changed))
        }).inner
    }).inner;
    ui.add_space(theme::SP_1);
    clicked
}

/// Slider over a half size that shows and takes the full size (2 x half + 1 pixels).
fn full_size_slider(ui: &mut Ui, label: &str, half: &mut LensRadius) {
    ui.label(label);
    half.edit(|half| {
        let slider = egui::Slider::new(half, config::LENS_RADIUS)
            .suffix(" px")
            .custom_formatter(|v, _| format!("{}", 2.0 * v + 1.0))
            .custom_parser(|s| s.trim().parse::<f64>().ok().map(|v| ((v - 1.0) / 2.0).round()));
        ui.add(slider)
    });
    ui.end_row();
}

fn lens_editor(ui: &mut Ui, id: &str, lens: &mut Lens, bind: Bind) {
    let zoom = bind == Bind::Zoom;
    theme::form_grid(id).show(ui, |ui| {
        ui.label(t("Shape", "Form"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut lens.shape, LensShape::Circle, t("Circle", "Kreis"));
            ui.selectable_value(&mut lens.shape, LensShape::Rect, t("Rectangle", "Rechteck"));
        });
        ui.end_row();
        match lens.shape {
            LensShape::Circle => {
                ui.label(t("Radius", "Radius"));
                lens.radius.edit(|v| ui.add(egui::Slider::new(v, config::LENS_RADIUS).suffix(" px")));
                ui.end_row();
            }
            LensShape::Rect => {
                full_size_slider(ui, t("Width", "Breite"), &mut lens.half_width);
                full_size_slider(ui, t("Height", "Höhe"), &mut lens.half_height);
            }
        }
        if zoom {
            ui.label(t("Magnification", "Vergrößerung"));
            lens.factor.edit(|v| ui.add(egui::Slider::new(v, config::ZOOM_FACTOR).suffix("x").step_by(0.25)));
            ui.end_row();
            ui.label(t("Smoothing", "Glättung"));
            let modes = [
                (Smoothing::Off, t("Off (sharp pixels)", "Aus (scharfe Pixel)")),
                (Smoothing::SharpBilinear, t("Sharp bilinear", "Sharp bilinear")),
                (Smoothing::Bilinear, t("Bilinear", "Bilinear")),
                (Smoothing::Bicubic, t("Bicubic", "Bicubic")),
                (Smoothing::Fxaa, t("FXAA", "FXAA")),
            ];
            let current = modes.iter().find(|(m, _)| *m == lens.smoothing).map_or("", |(_, l)| l);
            egui::ComboBox::from_id_salt((id, "smoothing")).selected_text(current).show_ui(ui, |ui| {
                for (m, label) in modes {
                    ui.selectable_value(&mut lens.smoothing, m, label);
                }
            }).response.on_hover_text(t(
                "Sharp bilinear keeps the pixel blocks and only softens their edges. Bilinear and bicubic blend the pixels smoothly, bicubic stays crisper. FXAA smooths the stair steps of the blocks. The crosshair in the lens stays sharp.",
                "Sharp bilinear behält die Pixelblöcke und glättet nur ihre Kanten. Bilinear und Bicubic verwischen die Pixel weich, Bicubic bleibt schärfer. FXAA glättet die Treppenstufen der Blöcke. Das Crosshair in der Lupe bleibt scharf.",
            ));
            ui.end_row();
            ui.label(t("Position", "Position"));
            let places = [
                (LensPosition::Center, t("Center", "Mitte")),
                (LensPosition::TopLeft, t("Top left", "Oben links")),
                (LensPosition::TopRight, t("Top right", "Oben rechts")),
                (LensPosition::BottomLeft, t("Bottom left", "Unten links")),
                (LensPosition::BottomRight, t("Bottom right", "Unten rechts")),
            ];
            let current = places.iter().find(|(p, _)| *p == lens.position).map_or("", |(_, l)| l);
            egui::ComboBox::from_id_salt((id, "position")).selected_text(current).show_ui(ui, |ui| {
                for (p, label) in places {
                    ui.selectable_value(&mut lens.position, p, label);
                }
            }).response.on_hover_text(t(
                "Where the magnified screen center shows. In a corner, like a picture in picture, the aim area and the crosshair stay in view.",
                "Wo die vergrößerte Bildschirmmitte erscheint. In einer Ecke, wie ein Bild im Bild, bleiben Zielbereich und Crosshair sichtbar.",
            ));
            ui.end_row();
            if lens.position != LensPosition::Center {
                ui.label(t("Distance to the edge", "Abstand zum Rand"));
                lens.margin.edit(|v| ui.add(egui::Slider::new(v, config::LENS_MARGIN).suffix(" px")));
                ui.end_row();
            }
        }
        if bind == Bind::Motion {
            color(ui, t("Tint", "Farbe"), &mut lens.tint);
            ui.label(t("Strength", "Stärke"));
            let strength = egui::Slider::new(&mut lens.tint[3], 0..=255)
                .custom_formatter(|v, _| format!("{:.0} %", v / 2.55))
                .custom_parser(|s| s.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|v| (v * 2.55).round()));
            ui.add(strength);
            ui.end_row();
            ui.label(t("Sensitivity", "Empfindlichkeit"));
            ui.add(egui::Slider::new(&mut lens.sensitivity, config::MOTION_SENSITIVITY).suffix(" %")).on_hover_text(t(
                "Higher marks smaller changes, but also flicker and noise.",
                "Höher markiert kleinere Änderungen, aber auch Flimmern und Rauschen.",
            ));
            ui.end_row();
        }
        slider(ui, t("Border", "Rand"), &mut lens.border, config::LENS_BORDER);
        color(ui, t("Border color", "Randfarbe"), &mut lens.border_color);
        ui.label(t("Key mode", "Tastenmodus"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut lens.mode, KeyMode::Hold, t("Hold", "Halten"));
            ui.selectable_value(&mut lens.mode, KeyMode::Toggle, t("Toggle", "Umschalten"));
        });
        ui.end_row();
    });
}

/// Presets and fine-tuning of the visibility filter's color grade.
/// The zoom step key's magnifications, in the order typed; the key goes through them rising.
fn zoom_steps_editor(ui: &mut Ui, steps: &mut ZoomSteps) {
    let (mut remove, n) = (None, steps.values().len());
    theme::form_grid("zoom_steps").show(ui, |ui| {
        for (i, v) in steps.values_mut().iter_mut().enumerate() {
            ui.label(format!("{} {}", t("Step", "Stufe"), i + 1));
            ui.horizontal(|ui| {
                ui.add(egui::Slider::new(v, config::ZOOM_FACTOR).suffix("x").step_by(0.25));
                if ui.add_enabled_ui(n > 1, |ui| theme::icon_only_button(ui, icon::DELETE, t("Remove step", "Stufe entfernen"))).inner.clicked() {
                    remove = Some(i);
                }
            });
            ui.end_row();
        }
    });
    if let Some(i) = remove {
        steps.remove(i);
    }
    let room = n < config::MAX_ZOOM_STEPS;
    if ui.add_enabled_ui(room, |ui| theme::icon_button(ui, icon::ADD, t("Add step", "Stufe hinzufügen"))).inner.clicked() {
        // Twice the largest, as far as it goes.
        let top = steps.sorted().last().copied().unwrap_or(1.0);
        steps.push((top * 2.0).min(*config::ZOOM_FACTOR.end()));
    }
}

fn look_card(ui: &mut Ui, g: &mut ColorGrade, width: f32) {
    ui.vertical(|ui| {
        ui.set_width(width);
        card_full(ui, |ui| {
            let d = Config::default().grade;
            if card_title(ui, t("Filter look", "Filter-Look"), *g != d) {
                *g = d;
            }
            ui.add_space(theme::SP_1);
            ui.horizontal_wrapped(|ui| {
                for (en, de, preset) in ColorGrade::presets() {
                    if ui.selectable_label(*g == preset, t(en, de)).clicked() {
                        *g = preset;
                    }
                }
            });
            ui.add_space(theme::SP_2);
            theme::form_grid("vision").show(ui, |ui| {
                ui.label(t("Color vision aid", "Farbsehhilfe"));
                ui.horizontal(|ui| {
                    for (v, en, de) in [
                        (ColorVision::Normal, "Off", "Aus"),
                        (ColorVision::Protan, "Protan", "Protan"),
                        (ColorVision::Deutan, "Deutan", "Deutan"),
                        (ColorVision::Tritan, "Tritan", "Tritan"),
                    ] {
                        ui.selectable_value(&mut g.color_vision, v, t(en, de));
                    }
                });
                ui.end_row();
                ui.label(t("Highlight a hue", "Farbton hervorheben"));
                ui.checkbox(&mut g.highlight, t("the rest turns gray", "der Rest wird grau"));
                ui.end_row();
                if g.highlight {
                    ui.label(t("Hue", "Farbton"));
                    ui.horizontal(|ui| {
                        ui.add(egui::Slider::new(&mut g.highlight_hue, 0.0..=359.0).suffix("°").step_by(1.0));
                        let (dot, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 7.0, egui::ecolor::Hsva::new(g.highlight_hue / 360.0, 1.0, 1.0, 1.0));
                    });
                    ui.end_row();
                    ui.label(t("Range", "Bereich"));
                    ui.add(egui::Slider::new(&mut g.highlight_width, config::HIGHLIGHT_WIDTH).suffix("°").step_by(1.0));
                    ui.end_row();
                }
            });
            egui::CollapsingHeader::new(t("Fine tuning", "Feinabstimmung")).id_salt("grade_fine").show(ui, |ui| {
                theme::form_grid("grade").show(ui, |ui| {
                    ui.label(t("Auto contrast", "Auto-Kontrast"));
                    ui.checkbox(&mut g.auto_levels, t("stretch to full range", "auf vollen Umfang strecken"));
                    ui.end_row();
                    let mut fine = |label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>| {
                        ui.label(label);
                        ui.add(egui::Slider::new(v, range).step_by(0.05));
                        ui.end_row();
                    };
                    fine(t("Contrast", "Kontrast"), &mut g.contrast, config::CONTRAST);
                    fine(t("Brightness", "Helligkeit"), &mut g.brightness, config::BRIGHTNESS);
                    fine(t("Mid tones (gamma)", "Mitten (Gamma)"), &mut g.gamma, config::GAMMA);
                    fine(t("Saturation", "Sättigung"), &mut g.saturation, config::SATURATION);
                    fine(t("Sharpness", "Schärfe"), &mut g.sharpness, config::SHARPNESS);
                    fine(t("Outlines", "Konturen"), &mut g.edges, config::EDGES);
                });
            });
            hint(ui, t(
                "Sharpness and outlines need the GPU path; on the CPU fallback (Remote Desktop) they have no effect. Some games and leagues forbid such filters.",
                "Schärfe und Konturen brauchen den GPU-Weg; im CPU-Rückfall (Remote Desktop) wirken sie nicht. Manche Spiele und Ligen verbieten solche Filter.",
            ));
        });
    });
}
