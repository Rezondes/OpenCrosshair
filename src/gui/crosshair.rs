//! Crosshair editor and its preview.

use super::{App, card_full, card_title, reset_button, slider, title_row};
use crate::config::{self, Bind, Config, Crosshair, DotShape, Hotkeys, ImageLayer, KeyMode, Outline, Rgba};
use crate::i18n::t;
use crate::{input, render};
use crate::theme::{self, icon};
use eframe::egui::{self, Color32, Rect, RichText, Sense, TextureOptions, Ui, vec2};
use std::time::{Duration, Instant};

/// Largest preview magnification; smaller boxes step down so the whole crosshair fits.
const PREVIEW_ZOOM_MAX: f32 = 4.0;
/// Editor column bounds on the crosshair page.
const EDITOR_MIN: f32 = 340.0;
const EDITOR_MAX: f32 = 420.0;
/// Preview box bounds; it takes the room the editor leaves.
const PREVIEW_MIN: f32 = 200.0;
const PREVIEW_MAX: f32 = 640.0;

impl App {
    fn preview(&mut self, ui: &mut Ui, c: &Crosshair, box_side: f32) {
        // Layer animations play here as on the overlay, at the pace of `animation_gap`;
        // an edit shows at once.
        let at_ms = if c.animated() { self.anim_ms() } else { 0 };
        if c.animated() && self.anim_since.is_some() {
            ui.ctx().request_repaint_after(render::ANIMATION_FRAME);
        }
        let due_in = self.preview_due.map_or(Duration::ZERO, |d| d.saturating_duration_since(Instant::now()));
        let (same, same_time) = self.preview.as_ref().map_or((false, false), |(p, at, _)| (p == c, *at == at_ms));
        if same && !same_time && !due_in.is_zero() {
            // Paced: this time shows once it is due, also when paused after a scrub.
            ui.ctx().request_repaint_after(due_in);
        } else if !(same && same_time) {
            let started = Instant::now();
            let pm = render::crosshair_at(&Crosshair { offset_x: 0, offset_y: 0, ..c.clone() }, at_ms);
            self.preview_due = Some(Instant::now() + render::animation_gap(started.elapsed()));
            let side = pm.width() as usize;
            // Real alpha, so the backdrop and centre guides show through; nearest keeps pixels sharp.
            let img = egui::ColorImage::from_rgba_premultiplied([side, side], pm.data());
            let tex = ui.ctx().load_texture("preview", img, TextureOptions::NEAREST);
            self.preview = Some((c.clone(), at_ms, tex));
        }
        let (_, _, tex) = self.preview.as_ref().unwrap();
        theme::card().show(ui, |ui| {
            title_row(ui, |ui| ui.label(theme::section_title(t("Preview", "Vorschau"))));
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
        // add_space comes on top of the item spacing; the widths above count SP_4 per gap.
        let gap = theme::SP_4 - ui.spacing().item_spacing.x;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(editor_total);
                egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                    // Leave a lane for the scroll bar so it never sits on a card edge.
                    let lane = ui.available_width() - theme::SP_3;
                    let keys = cfg.hotkeys;
                    let c = &mut cfg.profiles[active];
                    if two_columns {
                        let col = (lane - theme::SP_4) / 2.0;
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(col);
                                self.profile_editor(ui, c, &keys, active);
                                size_and_position_editor(ui, c);
                                lines_editor(ui, c, &keys);
                            });
                            ui.add_space(gap);
                            ui.vertical(|ui| {
                                ui.set_width(col);
                                dot_and_ring_editor(ui, c);
                                self.image_editor(ui, c);
                                self.layers_editor(ui, c);
                            });
                        });
                    } else {
                        ui.set_max_width(lane);
                        self.profile_editor(ui, c, &keys, active);
                        size_and_position_editor(ui, c);
                        lines_editor(ui, c, &keys);
                        dot_and_ring_editor(ui, c);
                        self.image_editor(ui, c);
                        self.layers_editor(ui, c);
                    }
                    ui.add_space(theme::SP_4);
                });
            });
            ui.add_space(gap);
            ui.vertical(|ui| self.preview(ui, &cfg.profiles[active], preview));
        });
    }

    fn image_editor(&mut self, ui: &mut Ui, c: &mut Crosshair) {
        card_full(ui, |ui| {
        title_row(ui, |ui| ui.label(theme::section_title(t("Image", "Bild"))));
        ui.add_space(theme::SP_1);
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
            form_grid("image").show(ui, |ui| {
                ui.label(t("Size", "Größe"));
                ui.label(RichText::new(format!("{} x {} px", c.image.size.0, c.image.size.1)).color(theme::TEXT_MUTED));
                ui.end_row();
                ui.label(t("Scale", "Skalierung"));
                c.image.scale.edit(|v| ui.add(egui::Slider::new(v, config::IMAGE_SCALE).suffix("x").step_by(0.05)));
                ui.end_row();
            });
        }
        });
    }
}

fn lines_editor(ui: &mut Ui, c: &mut Crosshair, keys: &Hotkeys) {
    let d = Crosshair::default();
    let changed = c.lines != d.lines || c.spread != d.spread;
    let l = &mut c.lines;
    let s = &mut c.spread;
    let reset = section(ui, "lines", t("Lines", "Linien"), &mut l.enabled, changed, |ui| {
        l.length.edit(|v| slider(ui, t("Length", "Länge"), v, config::LINE_LENGTH));
        l.thickness.edit(|v| slider(ui, t("Thickness", "Dicke"), v, config::LINE_THICKNESS));
        l.gap.edit(|v| slider(ui, t("Gap", "Abstand"), v, config::LINE_GAP));
        ui.label(t("T-style", "T-Form"));
        ui.checkbox(&mut l.t_style, t("no top line", "ohne obere Linie"));
        ui.end_row();
        part_color(ui, &mut l.color, &mut l.adaptive);
        outline(ui, &mut l.outline);
        ui.label(t("Spread", "Spreizung")).on_hover_text(t(
            "The lines move apart by this many pixels while a movement key (moving) or the fire key (firing) is held, and ease back when released. The keys are set on the Hotkeys tab. Only shown on the overlay.",
            "Die Linien gehen um so viele Pixel auseinander, solange eine Bewegungstaste (Bewegen) oder die Schusstaste (Schießen) gedrückt ist, und gleiten beim Loslassen zurück. Die Tasten stehen im Tab Hotkeys. Nur im Overlay zu sehen.",
        ));
        ui.checkbox(&mut s.enabled, t("On", "An"));
        ui.end_row();
        if s.enabled {
            sub_label(ui, t("Amount", "Weite"));
            ui.add(egui::Slider::new(&mut s.amount, config::SPREAD).suffix(" px"));
            ui.end_row();
            let tip = t("Keys set on the Hotkeys tab", "Tasten im Tab Hotkeys");
            sub_label(ui, t("When", "Wann"));
            ui.checkbox(&mut s.on_move, format!("{} ({})", t("moving", "Bewegen"), input::hotkey_names(&keys.movement))).on_hover_text(tip);
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut s.on_fire, format!("{} ({})", t("firing", "Schießen"), input::hotkey_names(&[keys.fire]))).on_hover_text(tip);
            ui.end_row();
        }
    });
    if reset {
        (c.lines, c.spread) = (d.lines, d.spread);
    }
}

fn dot_and_ring_editor(ui: &mut Ui, c: &mut Crosshair) {
    // Lines and dot share one center; mixed odd/even sizes cannot be both centered and sharp.
    let parity_clash = c.lines.visible() && c.dot.shape == DotShape::Square && c.lines.thickness.get() % 2 != c.dot.size.get() % 2;
    let default = Crosshair::default();
    let changed = c.dot != default.dot;
    let d = &mut c.dot;
    let reset = section(ui, "dot", t("Center dot", "Mittelpunkt"), &mut d.enabled, changed, |ui| {
        d.size.edit(|v| slider(ui, t("Size", "Größe"), v, config::DOT_SIZE));
        if parity_clash {
            ui.label("");
            ui.label(RichText::new(t(
                "Tip: pick an even size with even line thickness (odd with odd), or the dot gets soft edges.",
                "Tipp: Bei gerader Liniendicke eine gerade Größe wählen (ungerade bei ungerader), sonst wird der Punkt an den Rändern weich.",
            )).small().color(theme::TEXT_MUTED));
            ui.end_row();
        }
        ui.label(t("Shape", "Form"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut d.shape, DotShape::Square, t("Square", "Eckig"));
            ui.selectable_value(&mut d.shape, DotShape::Circle, t("Circle", "Rund"));
        });
        ui.end_row();
        part_color(ui, &mut d.color, &mut d.adaptive);
        outline(ui, &mut d.outline);
    });
    if reset {
        *d = default.dot;
    }
    let changed = c.ring != default.ring;
    let r = &mut c.ring;
    let reset = section(ui, "ring", t("Circle", "Kreis"), &mut r.enabled, changed, |ui| {
        r.radius.edit(|v| slider(ui, t("Radius", "Radius"), v, config::RING_RADIUS));
        r.thickness.edit(|v| slider(ui, t("Thickness", "Dicke"), v, config::RING_THICKNESS));
        part_color(ui, &mut r.color, &mut r.adaptive);
        outline(ui, &mut r.outline);
    });
    if reset {
        *r = default.ring;
    }
}

/// The outline switch, and while it is on its width and color in rows below it.
pub(super) fn outline(ui: &mut Ui, o: &mut Outline) {
    ui.label(t("Outline", "Umrandung"));
    ui.checkbox(&mut o.enabled, t("Show", "Anzeigen"));
    ui.end_row();
    if o.enabled {
        sub_label(ui, t("Width", "Breite"));
        o.thickness.edit(|v| ui.add(egui::Slider::new(v, config::OUTLINE)));
        ui.end_row();
        sub_label(ui, t("Color", "Farbe"));
        ui.horizontal(|ui| {
            ui.color_edit_button_srgba_unmultiplied(&mut o.color);
            adaptive_toggle(ui, &mut o.adaptive);
        });
        ui.end_row();
    }
}

/// The label of a row that belongs to the switch above it: indented and muted.
fn sub_label(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(theme::SP_3);
        ui.label(RichText::new(text).color(theme::TEXT_MUTED));
    });
}

/// A part's color picker, with the toggle that makes it follow the background.
pub(super) fn part_color(ui: &mut Ui, c: &mut Rgba, adaptive: &mut bool) {
    ui.label(t("Color", "Farbe"));
    ui.horizontal(|ui| {
        ui.color_edit_button_srgba_unmultiplied(c);
        adaptive_toggle(ui, adaptive);
    });
    ui.end_row();
}

fn adaptive_toggle(ui: &mut Ui, adaptive: &mut bool) {
    ui.checkbox(adaptive, t("Adaptive", "Adaptiv")).on_hover_text(t(
        "The color follows the background behind the crosshair, measured about ten times a second: its opposite hue, light over dark and dark over light, so it always stands out. The transparency picked here stays. An adaptive outline takes the opposite lightness, so it still frames its part. The crosshair is then hidden from OBS and screenshots, because it has to measure what is behind it.",
        "Die Farbe folgt dem Hintergrund hinter dem Crosshair, etwa zehnmal pro Sekunde gemessen: sein Gegenfarbton, hell vor dunklem und dunkel vor hellem Hintergrund, damit sie sich immer abhebt. Die hier gewählte Transparenz bleibt. Eine adaptive Umrandung bekommt die umgekehrte Helligkeit, damit sie ihren Teil weiter einrahmt. Das Crosshair ist dann für OBS und Screenshots unsichtbar, weil es messen muss, was dahinter liegt.",
    ));
}

/// A card switched by the checkbox in its title, with a reset button (see [`reset_button`]);
/// true when that was clicked, `changed` enables it.
fn section(ui: &mut Ui, id: &str, title: &str, enabled: &mut bool, changed: bool, body: impl FnOnce(&mut Ui)) -> bool {
    let mut reset = false;
    card_full(ui, |ui| {
        title_row(ui, |ui| {
            ui.checkbox(enabled, theme::section_title(title));
            reset = reset_button(ui, changed);
        });
        if *enabled {
            ui.add_space(theme::SP_1);
            form_grid(id).show(ui, body);
        }
    });
    reset
}

/// A form grid whose label column is at least FORM_LABEL_W wide, so the controls of
/// the cards stacked on this page start at one x, and whose text wraps at FIELD_W, so
/// a long checkbox label stays in its card. Only for two-column grids: both bounds
/// hold for every column.
pub(super) fn form_grid(id: &str) -> egui::Grid {
    theme::form_grid(id).min_col_width(theme::FORM_LABEL_W).max_col_width(theme::FIELD_W)
}

impl App {
    fn profile_editor(&mut self, ui: &mut Ui, c: &mut Crosshair, keys: &Hotkeys, i: usize) {
        card_full(ui, |ui| {
        title_row(ui, |ui| ui.label(theme::section_title(t("Profile", "Profil"))));
        ui.add_space(theme::SP_1);
        form_grid("profile").show(ui, |ui| {
            ui.label(t("Name", "Name"));
            ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(theme::FIELD_W));
            ui.end_row();
            games_rows(ui, &mut c.games);
            ui.label(t("Monitor", "Monitor")).on_hover_text(t(
                "The monitor this profile shows on. \"Following the game\" on the General tab still wins while a game is in front.",
                "Der Monitor, auf dem dieses Profil erscheint. \"Dem Monitor des Spiels folgen\" im Tab Allgemein gewinnt trotzdem, solange ein Spiel im Vordergrund ist.",
            ));
            let monitors = crate::system::monitors();
            let same = t("Same as on the General tab", "Wie im Tab Allgemein");
            let shown = monitors.iter().position(|m| m.name == c.monitor).map_or_else(
                || if c.monitor.is_empty() { same.to_string() } else { t("Not connected", "Nicht angeschlossen").to_string() },
                |i| super::pages::monitor_label(i, &monitors[i]),
            );
            egui::ComboBox::from_id_salt("profile_monitor").selected_text(shown).width(theme::FIELD_W).truncate().show_ui(ui, |ui| {
                ui.selectable_value(&mut c.monitor, String::new(), same);
                for (i, m) in monitors.iter().enumerate() {
                    let resp = ui.selectable_value(&mut c.monitor, m.name.clone(), super::pages::monitor_label(i, m));
                    self.identify_on_hover(&resp, m, i);
                }
            });
            ui.end_row();
            ui.label(t("Key", "Taste"));
            ui.horizontal(|ui| self.key_field(ui, Bind::Profile(i), &mut c.hotkey, Some(theme::FIELD_W)));
            ui.end_row();
            ui.label(t("Cycling", "Durchschalten"));
            let keys_named = format!("{} / {}", input::hotkey_name(&keys.next_profile), input::hotkey_name(&keys.prev_profile));
            ui.checkbox(&mut c.skip_cycle, format!("{} ({keys_named})", t("skip", "überspringen"))).on_hover_text(t(
                "The next and previous profile keys pass this profile by. A game, the tray and this window still switch to it.",
                "Die Tasten für nächstes und vorheriges Profil lassen dieses Profil aus. Ein Spiel, das Tray und dieses Fenster wechseln trotzdem dorthin.",
            ));
            ui.end_row();
            ui.label(t("Opacity", "Deckkraft"));
            ui.add(egui::Slider::new(&mut c.opacity, 0.0..=1.0));
            ui.end_row();
            ui.label(t("While aiming", "Beim Zielen")).on_hover_text(t(
                "Hides the crosshair while aiming, e.g. when the game shows its own scope. Lenses stay on. The aim key and whether it is held or toggled are set on the Hotkeys tab, the same for all profiles.",
                "Blendet das Crosshair beim Zielen aus, z. B. wenn das Spiel ein eigenes Visier zeigt. Lupen bleiben an. Die Zielen-Taste und ob sie gehalten oder umgeschaltet wird, stehen im Tab Hotkeys, für alle Profile gleich.",
            ));
            let how = match keys.aim_mode {
                KeyMode::Hold => t("held", "gehalten"),
                KeyMode::Toggle => t("toggles", "umgeschaltet"),
            };
            let label = format!("{} ({} {how})", t("hide", "ausblenden"), input::hotkey_name(&keys.aim));
            ui.checkbox(&mut c.hide_while_aiming, label);
            ui.end_row();
        });
        });
    }
}

/// The profile's games as rows of a form grid: one per exe to edit or remove, then a menu
/// of ways to add one. "Games" labels the first row.
fn games_rows(ui: &mut Ui, games: &mut Vec<String>) {
    let label = |ui: &mut Ui, first: bool| {
        if first {
            ui.label(t("Games", "Spiele")).on_hover_text(t(
                "This profile turns on by itself when one of these programs comes to the front.",
                "Dieses Profil wird automatisch aktiv, wenn eines dieser Programme in den Vordergrund kommt.",
            ));
        } else {
            ui.label("");
        }
    };
    let mut remove = None;
    for (i, g) in games.iter_mut().enumerate() {
        label(ui, i == 0);
        ui.horizontal(|ui| {
            // With the remove button, as wide as one form control.
            let w = theme::FIELD_W - theme::icon_only_width(ui) - ui.spacing().item_spacing.x;
            ui.add(egui::TextEdit::singleline(g).desired_width(w).hint_text(t("e.g. cs2.exe", "z. B. cs2.exe")));
            if theme::icon_only_button(ui, icon::DELETE, t("Remove", "Entfernen")).clicked() {
                remove = Some(i);
            }
        });
        ui.end_row();
    }
    if let Some(i) = remove {
        games.remove(i);
    }
    label(ui, games.is_empty());
    let room = games.len() < config::MAX_GAMES;
    let full = format!("{} {}.", t("At most", "Höchstens"), config::MAX_GAMES);
    let button = egui::Button::new((theme::icon_text(icon::ADD, theme::ICON_SIZE), RichText::new(t("Add game", "Spiel hinzufügen"))))
        .right_text(theme::icon_text(icon::CHEVRON_DOWN, 10.0))
        .min_size(vec2(theme::FIELD_W, 0.0));
    ui.add_enabled_ui(room, |ui| {
        egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
            if theme::icon_button(ui, icon::ADD, t("Type a name", "Namen eintippen")).clicked() {
                games.push(String::new());
                ui.close();
            }
            if theme::icon_button(ui, icon::OPEN, t("From file...", "Aus Datei...")).clicked() {
                ui.close();
                if let Some(path) = rfd::FileDialog::new().add_filter(t("Program", "Programm"), &["exe"]).pick_file()
                    && let Some(name) = path.file_name()
                {
                    add_game(games, name.to_string_lossy().to_lowercase());
                }
            }
            ui.menu_button((theme::icon_text(icon::GAME, theme::ICON_SIZE), RichText::new(t("Running program", "Laufendes Programm"))), |ui| {
                let running = running_programs(ui);
                if running.is_empty() {
                    ui.label(RichText::new(t("No program with a window found.", "Kein Programm mit Fenster gefunden.")).color(theme::TEXT_MUTED));
                }
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for name in running {
                        if ui.button(&name).clicked() {
                            add_game(games, name);
                            ui.close();
                        }
                    }
                });
            });
        })
    })
    .response
    .on_disabled_hover_text(full);
    ui.end_row();
}

fn add_game(games: &mut Vec<String>, name: String) {
    if !games.iter().any(|g| g.eq_ignore_ascii_case(&name)) {
        games.push(name);
    }
}

/// The programs with a window, asked anew at most every two seconds while the menu is open.
fn running_programs(ui: &Ui) -> Vec<String> {
    let id = egui::Id::unique("running_programs");
    let fresh = ui.data(|d| d.get_temp::<(Instant, Vec<String>)>(id)).filter(|(at, _)| at.elapsed() < Duration::from_secs(2));
    fresh.map(|(_, v)| v).unwrap_or_else(|| {
        let v = crate::system::window_programs();
        ui.data_mut(|d| d.insert_temp(id, (Instant::now(), v.clone())));
        v
    })
}

fn size_and_position_editor(ui: &mut Ui, c: &mut Crosshair) {
    card_full(ui, |ui| {
    let d = Crosshair::default();
    if card_title(ui, t("Size and position", "Größe und Position"), (c.scale, c.rotation, c.offset_x, c.offset_y) != (d.scale, d.rotation, d.offset_x, d.offset_y)) {
        (c.scale, c.rotation, c.offset_x, c.offset_y) = (d.scale, d.rotation, d.offset_x, d.offset_y);
    }
    form_grid("size_and_position").show(ui, |ui| {
        ui.label(t("Scale", "Skalierung")).on_hover_text(t(
            "Scales the whole crosshair: lines, dot, circle, outlines and image.",
            "Skaliert das ganze Crosshair: Linien, Punkt, Kreis, Umrandungen und Bild.",
        ));
        c.scale.edit(|v| ui.add(egui::Slider::new(v, config::SCALE).suffix("x").step_by(0.05)));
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
