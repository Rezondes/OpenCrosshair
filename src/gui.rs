//! Settings window. Closing it only hides it; the overlay and tray icon keep running.

use crate::config::{self, Config, Crosshair, DotShape, Hotkey, ImageLayer, KeyMode, Language, Lens, Outline};
use crate::i18n::{self, t};
use crate::input::{self, Capture, Captured};
use crate::overlay::Shared;
use crate::{render, system, tray};
use eframe::egui::{self, Color32, RichText, TextureHandle, TextureOptions, Ui};
use std::sync::Arc;
use std::sync::atomic::Ordering;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Crosshair,
    Lenses,
    Hotkeys,
    Share,
    General,
}

#[derive(Clone, Copy, PartialEq)]
enum Bind {
    ToggleCrosshair,
    NextProfile,
    PrevProfile,
    OpenSettings,
    Zoom,
    Invert,
}

pub struct App {
    shared: Arc<Shared>,
    tab: Tab,
    preview: Option<(Crosshair, usize, TextureHandle)>,
    preview_bg: usize,
    import_text: String,
    message: Option<(String, bool)>,
    binding: Option<(Bind, Capture)>,
    confirm_delete: bool,
    autostart: Option<bool>,
    /// Started from autostart: hide once eframe has shown the window.
    start_hidden: bool,
}

const PREVIEW_BGS: [Color32; 3] = [Color32::from_rgb(30, 32, 36), Color32::from_rgb(128, 128, 128), Color32::from_rgb(225, 225, 220)];
const PREVIEW_ZOOM: usize = 4;
const OK: Color32 = Color32::from_rgb(110, 200, 120);
const BAD: Color32 = Color32::from_rgb(230, 100, 100);

impl App {
    pub fn new(shared: Arc<Shared>, start_hidden: bool) -> Self {
        Self {
            shared,
            tab: Tab::Crosshair,
            preview: None,
            preview_bg: 0,
            import_text: String::new(),
            message: None,
            binding: None,
            confirm_delete: false,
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
        self.message = Some((msg.into(), true));
    }

    fn fail(&mut self, msg: impl Into<String>) {
        self.message = Some((msg.into(), false));
    }

    fn poll_binding(&mut self, cfg: &mut Config) {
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
        let h = &mut cfg.hotkeys;
        *match target {
            Bind::ToggleCrosshair => &mut h.toggle_crosshair,
            Bind::NextProfile => &mut h.next_profile,
            Bind::PrevProfile => &mut h.prev_profile,
            Bind::OpenSettings => &mut h.open_settings,
            Bind::Zoom => &mut cfg.zoom.key,
            Bind::Invert => &mut cfg.invert.key,
        } = key;
    }

    fn key_button(&mut self, ui: &mut Ui, label: &str, target: Bind, key: &mut Hotkey) {
        ui.label(label);
        let listening = self.binding.as_ref().is_some_and(|(b, _)| *b == target);
        let text = if listening { t("Press keys... (Esc or click cancels)", "Tasten drücken... (Esc oder Klick bricht ab)").to_string() } else { input::hotkey_name(key) };
        if ui.add(egui::Button::new(text).selected(listening).min_size(egui::vec2(200.0, 0.0))).clicked() {
            self.binding = Some((target, Capture::new()));
        }
        if ui.add_enabled(key.key != 0, egui::Button::new(t("Clear", "Entfernen"))).clicked() {
            *key = Hotkey::default();
        }
        ui.end_row();
    }

    fn profiles(&mut self, ui: &mut Ui, cfg: &mut Config) {
        ui.heading(t("Profiles", "Profile"));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("New", "Neu")).clicked() {
                cfg.profiles.push(Crosshair { name: format!("Crosshair {}", cfg.profiles.len() + 1), ..Crosshair::default() });
                cfg.active = cfg.profiles.len() - 1;
            }
            if ui.button(t("Duplicate", "Duplizieren")).clicked() {
                let mut c = cfg.crosshair().clone();
                c.name.push_str(t(" copy", " Kopie"));
                c.game.clear();
                cfg.profiles.insert(cfg.active + 1, c);
                cfg.active += 1;
            }
            ui.menu_button(t("Template", "Vorlage"), |ui| {
                for p in config::presets() {
                    if ui.button(&p.name).clicked() {
                        cfg.profiles.push(p);
                        cfg.active = cfg.profiles.len() - 1;
                        ui.close();
                    }
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink(false).max_height(ui.available_height() - 40.0).show(ui, |ui| {
            for i in 0..cfg.profiles.len() {
                let p = &cfg.profiles[i];
                let name = if p.name.trim().is_empty() { t("(unnamed)", "(ohne Namen)").to_string() } else { p.name.clone() };
                let label = if p.game.is_empty() { RichText::new(name) } else { RichText::new(format!("{name}  [{}]", p.game)) };
                if ui.selectable_label(i == cfg.active, label).clicked() {
                    cfg.active = i;
                    self.confirm_delete = false;
                }
            }
        });
        ui.separator();
        // Two clicks to delete: a misclick must not cost a crosshair someone tuned for hours.
        if self.confirm_delete {
            ui.horizontal(|ui| {
                if ui.button(RichText::new(t("Delete for good", "Endgültig löschen")).color(BAD)).clicked() {
                    cfg.profiles.remove(cfg.active);
                    cfg.active = cfg.active.min(cfg.profiles.len() - 1);
                    self.confirm_delete = false;
                }
                if ui.button(t("Keep", "Behalten")).clicked() {
                    self.confirm_delete = false;
                }
            });
        } else if ui.add_enabled(cfg.profiles.len() > 1, egui::Button::new(t("Delete profile...", "Profil löschen..."))).clicked() {
            self.confirm_delete = true;
        }
    }

    fn preview(&mut self, ui: &mut Ui, c: &Crosshair) {
        let fresh = matches!(&self.preview, Some((p, bg, _)) if p == c && *bg == self.preview_bg);
        if !fresh {
            let pm = render::crosshair(&Crosshair { offset_x: 0, offset_y: 0, ..c.clone() });
            let side = pm.width() as usize;
            // Bake the background in, then scale up with nearest so every pixel stays visible.
            let bg = PREVIEW_BGS[self.preview_bg];
            let pixels = pm
                .data()
                .chunks_exact(4)
                .map(|s| {
                    let a = s[3] as u32;
                    let mix = |src: u8, b: u8| (src as u32 + b as u32 * (255 - a) / 255) as u8;
                    Color32::from_rgb(mix(s[0], bg.r()), mix(s[1], bg.g()), mix(s[2], bg.b()))
                })
                .collect();
            let tex = ui.ctx().load_texture("preview", egui::ColorImage::new([side, side], pixels), TextureOptions::NEAREST);
            self.preview = Some((c.clone(), self.preview_bg, tex));
        }
        let (_, _, tex) = self.preview.as_ref().unwrap();
        let box_side = 280.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(box_side, box_side), egui::Sense::hover());
        ui.painter().rect_filled(rect, 8.0, PREVIEW_BGS[self.preview_bg]);
        let size = (tex.resolution()[0] * PREVIEW_ZOOM) as f32 / ui.ctx().pixels_per_point();
        let img_rect = egui::Rect::from_center_size(rect.center(), egui::vec2(size, size));
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().with_clip_rect(rect).image(tex.id(), img_rect, uv, Color32::WHITE);
        ui.horizontal(|ui| {
            ui.label(format!("{} {PREVIEW_ZOOM}x", t("Preview", "Vorschau")));
            for (i, name) in [t("Dark", "Dunkel"), t("Gray", "Grau"), t("Light", "Hell")].into_iter().enumerate() {
                ui.selectable_value(&mut self.preview_bg, i, name);
            }
        });
    }

    fn crosshair_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        let active = cfg.active;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(360.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.general_editor(ui, &mut cfg.profiles[active]);
                    crosshair_editor(ui, &mut cfg.profiles[active]);
                    self.image_editor(ui, &mut cfg.profiles[active]);
                });
            });
            ui.add_space(12.0);
            ui.vertical(|ui| self.preview(ui, &cfg.profiles[active]));
        });
    }

    fn general_editor(&mut self, ui: &mut Ui, c: &mut Crosshair) {
        egui::Grid::new("general").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label(t("Name", "Name"));
            ui.text_edit_singleline(&mut c.name);
            ui.end_row();
            ui.label(t("Game", "Spiel")).on_hover_text(t(
                "This profile turns on by itself when this program comes to the front.",
                "Dieses Profil wird automatisch aktiv, wenn dieses Programm in den Vordergrund kommt.",
            ));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut c.game).desired_width(150.0).hint_text(t("e.g. cs2.exe", "z. B. cs2.exe")));
                if ui.button(t("Browse...", "Durchsuchen...")).clicked()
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
            ui.add(egui::Slider::new(&mut c.rotation, 0.0..=359.0).suffix("°"));
            ui.end_row();
            ui.label(t("Offset X / Y", "Versatz X / Y")).on_hover_text(t(
                "Moves the crosshair away from the screen center, in pixels.",
                "Verschiebt das Crosshair von der Bildschirmmitte, in Pixeln.",
            ));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut c.offset_x).range(-500..=500));
                ui.add(egui::DragValue::new(&mut c.offset_y).range(-500..=500));
                if ui.add_enabled(c.offset_x != 0 || c.offset_y != 0, egui::Button::new(t("Center", "Zentrieren"))).clicked() {
                    (c.offset_x, c.offset_y) = (0, 0);
                }
            });
            ui.end_row();
        });
    }

    fn image_editor(&mut self, ui: &mut Ui, c: &mut Crosshair) {
        ui.add_space(6.0);
        ui.strong(t("Image", "Bild"));
        ui.label(t(
            "A PNG drawn under the shapes above (max 256x256 px). Turn off lines, dot and circle to use only the image.",
            "Ein PNG unter den Formen oben (max. 256x256 px). Linien, Punkt und Kreis ausschalten, um nur das Bild zu nutzen.",
        ));
        ui.horizontal(|ui| {
            if ui.button(t("Load PNG...", "PNG laden...")).clicked()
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
            if ui.add_enabled(!c.image.png.is_empty(), egui::Button::new(t("Remove", "Entfernen"))).clicked() {
                c.image = ImageLayer::default();
            }
        });
        if !c.image.png.is_empty() {
            ui.horizontal(|ui| {
                ui.label(format!("{}x{} px, {}", c.image.size.0, c.image.size.1, t("scale", "Skalierung")));
                ui.add(egui::Slider::new(&mut c.image.scale, 0.1..=4.0).suffix("x").step_by(0.05));
            });
        }
    }

    fn lenses_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        ui.label(t(
            "Both lenses sit on the screen center. While this tab is open, their radii are outlined on the screen in the colors of the headings below.",
            "Beide Lupen sitzen in der Bildschirmmitte. Solange dieser Tab offen ist, sind ihre Radien auf dem Bildschirm in den Farben der Überschriften unten eingezeichnet.",
        ));
        ui.label(t(
            "With both on, the screen is inverted first and then zoomed, so the inverted area grows by the zoom factor.",
            "Sind beide an, wird erst invertiert und dann gezoomt, die invertierte Fläche wächst also um den Zoomfaktor.",
        ));
        ui.add_space(8.0);
        ui.label(RichText::new(t("Zoom", "Zoom")).strong().color(rgba32(render::ZOOM_PREVIEW)));
        lens_editor(ui, "zoom", &mut cfg.zoom, true);
        let mut key = cfg.zoom.key;
        egui::Grid::new("zoom_key").num_columns(3).show(ui, |ui| self.key_button(ui, t("Key", "Taste"), Bind::Zoom, &mut key));
        cfg.zoom.key = key;
        ui.add_space(12.0);
        ui.label(RichText::new(t("Color inversion", "Farbinvertierung")).strong().color(rgba32(render::INVERT_PREVIEW)));
        lens_editor(ui, "invert", &mut cfg.invert, false);
        let mut key = cfg.invert.key;
        egui::Grid::new("invert_key").num_columns(3).show(ui, |ui| self.key_button(ui, t("Key", "Taste"), Bind::Invert, &mut key));
        cfg.invert.key = key;
    }

    fn hotkeys_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        ui.label(t(
            "Hotkeys work everywhere, in games and in this window, and are passed on to the program in front. Combos with Ctrl, Shift and Alt are possible. They pause while you type in a text field here.",
            "Hotkeys wirken überall, in Spielen und in diesem Fenster, und kommen beim Programm im Vordergrund trotzdem an. Kombinationen mit Strg, Shift und Alt sind möglich. Während du hier in ein Textfeld tippst, sind sie aus.",
        ));
        ui.add_space(8.0);
        let mut h = cfg.hotkeys;
        egui::Grid::new("hotkeys").num_columns(3).spacing([12.0, 8.0]).show(ui, |ui| {
            self.key_button(ui, t("Show / hide crosshair", "Crosshair ein / aus"), Bind::ToggleCrosshair, &mut h.toggle_crosshair);
            self.key_button(ui, t("Next profile", "Nächstes Profil"), Bind::NextProfile, &mut h.next_profile);
            self.key_button(ui, t("Previous profile", "Vorheriges Profil"), Bind::PrevProfile, &mut h.prev_profile);
            self.key_button(ui, t("Open this window", "Dieses Fenster öffnen"), Bind::OpenSettings, &mut h.open_settings);
        });
        cfg.hotkeys = h;
    }

    fn share_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        let c = cfg.crosshair().clone();
        ui.strong(format!("{} \"{}\"", t("Share", "Teilen:"), c.name));
        ui.horizontal(|ui| {
            if ui.button(t("Copy share code", "Share-Code kopieren")).clicked() {
                ui.ctx().copy_text(c.to_share_code());
                self.ok(t("Share code copied to the clipboard.", "Share-Code in die Zwischenablage kopiert."));
            }
            if ui.button(t("Export to file...", "Als Datei exportieren...")).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("Crosshair", &["json"]).set_file_name(format!("{}.json", c.name)).save_file()
            {
                let json = serde_json::to_string_pretty(&Crosshair { game: String::new(), ..c.clone() }).expect("crosshair serializes");
                match std::fs::write(&path, json) {
                    Ok(()) => self.ok(format!("{} {}", t("Saved", "Gespeichert:"), path.display())),
                    Err(e) => self.fail(format!("{} {e}", t("Could not save:", "Speichern fehlgeschlagen:"))),
                }
            }
        });
        if !c.image.png.is_empty() {
            ui.small(t("The image is part of the code, so the code is long.", "Das Bild steckt im Code, deshalb ist er lang."));
        }
        ui.add_space(16.0);
        ui.strong(t("Import", "Importieren"));
        ui.label(t("Paste a share code (OCH1:...) or crosshair JSON. It is added as a new profile.", "Share-Code (OCH1:...) oder Crosshair-JSON einfügen. Er wird als neues Profil angelegt."));
        ui.add(egui::TextEdit::multiline(&mut self.import_text).desired_rows(3).desired_width(f32::INFINITY).hint_text("OCH1:..."));
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.import_text.trim().is_empty(), egui::Button::new(t("Import code", "Code importieren"))).clicked() {
                let r = Crosshair::from_share_code(&self.import_text);
                if r.is_ok() {
                    self.import_text.clear();
                }
                self.add_imported(cfg, r);
            }
            if ui.button(t("Import from file...", "Aus Datei importieren...")).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("Crosshair", &["json"]).pick_file()
            {
                // The size cap keeps a wrong file pick from loading something huge.
                let r = match std::fs::metadata(&path) {
                    Ok(m) if m.len() > 1024 * 1024 => Err(t("File is too large for a crosshair.", "Datei ist zu groß für ein Crosshair.").to_string()),
                    _ => std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| Crosshair::from_share_code(&s)),
                };
                self.add_imported(cfg, r);
            }
        });
    }

    fn add_imported(&mut self, cfg: &mut Config, r: Result<Crosshair, String>) {
        match r {
            Ok(c) => {
                self.ok(format!("{} \"{}\".", t("Imported", "Importiert:"), c.name));
                cfg.profiles.push(c);
                cfg.active = cfg.profiles.len() - 1;
            }
            Err(e) => self.fail(format!("{} {e}", t("Import failed:", "Import fehlgeschlagen:"))),
        }
    }

    fn general_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        egui::Grid::new("general_settings").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
            ui.label(t("Language", "Sprache"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut cfg.language, Language::System, t("System", "System"));
                ui.selectable_value(&mut cfg.language, Language::German, "Deutsch");
                ui.selectable_value(&mut cfg.language, Language::English, "English");
            });
            ui.end_row();

            ui.label(t("Monitor", "Monitor"));
            ui.vertical(|ui| {
                for (i, m) in system::monitors().iter().enumerate() {
                    let (w, h) = m.size();
                    let primary = if m.primary { t(", primary", ", Hauptmonitor") } else { "" };
                    let selected = cfg.monitor == m.name || (cfg.monitor.is_empty() && m.primary);
                    if ui.radio(selected, format!("{} {}: {w}x{h}{primary}", t("Monitor", "Monitor"), i + 1)).clicked() {
                        cfg.monitor = if m.primary { String::new() } else { m.name.clone() };
                    }
                }
            });
            ui.end_row();

            ui.label(t("Startup", "Start"));
            let mut on = *self.autostart.get_or_insert_with(system::autostart_enabled);
            if ui.checkbox(&mut on, t("Start with Windows (in the tray)", "Mit Windows starten (im Tray)")).changed() {
                match system::set_autostart(on) {
                    Ok(()) => self.autostart = Some(on),
                    Err(e) => self.fail(e),
                }
            }
            ui.end_row();

            ui.label(t("Visibility", "Sichtbarkeit"));
            ui.vertical(|ui| {
                ui.checkbox(&mut cfg.only_in_games, t("Only show while a game from a profile is in front", "Nur anzeigen, wenn ein Spiel aus einem Profil im Vordergrund ist"));
                if cfg.only_in_games && cfg.profiles.iter().all(|p| p.game.is_empty()) {
                    ui.colored_label(BAD, t("No profile has a game yet (Crosshair tab, field \"Game\").", "Noch kein Profil hat ein Spiel (Tab Crosshair, Feld \"Spiel\")."));
                }
                ui.checkbox(&mut cfg.hide_from_capture, t("Hide crosshair from recordings and screenshots (OBS, Game Bar)", "Crosshair in Aufnahmen und Screenshots ausblenden (OBS, Game Bar)"));
            });
            ui.end_row();
        });
        ui.add_space(20.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(format!("OpenCrosshair {}", env!("CARGO_PKG_VERSION")));
            if ui.button(t("Open config folder", "Konfig-Ordner öffnen")).clicked()
                && let Some(dir) = Config::path().parent()
            {
                let _ = std::fs::create_dir_all(dir);
                let _ = std::process::Command::new("explorer").arg(dir).spawn();
            }
        });
    }
}

fn rgba32(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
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
        ui.add_enabled(o.enabled, egui::Slider::new(&mut o.thickness, 1..=5));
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
    ui.add_space(6.0);
    ui.checkbox(enabled, RichText::new(title).strong());
    ui.add_enabled_ui(*enabled, |ui| egui::Grid::new(id).num_columns(2).spacing([12.0, 6.0]).show(ui, body));
}

fn crosshair_editor(ui: &mut Ui, c: &mut Crosshair) {
    let l = &mut c.lines;
    section(ui, "lines", t("Lines", "Linien"), &mut l.enabled, |ui| {
        slider(ui, t("Length", "Länge"), &mut l.length, 0..=100);
        slider(ui, t("Thickness", "Dicke"), &mut l.thickness, 1..=20);
        slider(ui, t("Gap", "Abstand"), &mut l.gap, 0..=50);
        ui.label(t("T-style", "T-Form"));
        ui.checkbox(&mut l.t_style, t("no top line", "ohne obere Linie"));
        ui.end_row();
        color(ui, t("Color", "Farbe"), &mut l.color);
        outline(ui, &mut l.outline);
    });
    // Lines and dot share one center; mixed odd/even sizes cannot be both centered and sharp.
    let parity_clash = c.lines.enabled && c.lines.length > 0 && c.dot.shape == DotShape::Square && c.lines.thickness % 2 != c.dot.size % 2;
    let d = &mut c.dot;
    section(ui, "dot", t("Center dot", "Mittelpunkt"), &mut d.enabled, |ui| {
        slider(ui, t("Size", "Größe"), &mut d.size, 1..=20);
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
        slider(ui, t("Radius", "Radius"), &mut r.radius, 1..=100);
        slider(ui, t("Thickness", "Dicke"), &mut r.thickness, 1..=10);
        color(ui, t("Color", "Farbe"), &mut r.color);
        outline(ui, &mut r.outline);
    });
}

fn lens_editor(ui: &mut Ui, id: &str, lens: &mut Lens, zoom: bool) {
    egui::Grid::new(id).num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(t("Radius", "Radius"));
        ui.add(egui::Slider::new(&mut lens.radius, 10..=400).suffix(" px"));
        ui.end_row();
        if zoom {
            ui.label(t("Magnification", "Vergrößerung"));
            ui.add(egui::Slider::new(&mut lens.factor, 1.0..=10.0).suffix("x").step_by(0.25));
            ui.end_row();
        }
        slider(ui, t("Border", "Rand"), &mut lens.border, 0..=10);
        color(ui, t("Border color", "Randfarbe"), &mut lens.border_color);
        ui.label(t("Key mode", "Tastenmodus"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut lens.mode, KeyMode::Hold, t("Hold", "Halten"));
            ui.selectable_value(&mut lens.mode, KeyMode::Toggle, t("Toggle", "Umschalten"));
        });
        ui.end_row();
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
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.binding = None;
            self.shared.lock().save_if_changed();
            self.hide_window();
        }

        let before = self.shared.lock().cfg.clone();
        let mut cfg = before.clone();
        self.poll_binding(&mut cfg);

        egui::Panel::left("profiles").resizable(false).exact_size(210.0).show(ui, |ui| {
            ui.add_space(8.0);
            self.profiles(ui, &mut cfg);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let tabs = [
                    (Tab::Crosshair, t("Crosshair", "Crosshair")),
                    (Tab::Lenses, t("Zoom & Invert", "Zoom & Invertierung")),
                    (Tab::Hotkeys, t("Hotkeys", "Hotkeys")),
                    (Tab::Share, t("Share", "Teilen")),
                    (Tab::General, t("General", "Allgemein")),
                ];
                for (tab, name) in tabs {
                    if ui.selectable_value(&mut self.tab, tab, RichText::new(name).size(15.0)).clicked() {
                        self.message = None;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t("Quit", "Beenden")).on_hover_text(t("Ends OpenCrosshair, overlay included.", "Beendet OpenCrosshair samt Overlay.")).clicked() {
                        tray::quit(&self.shared);
                    }
                });
            });
            ui.separator();
            if let Some((msg, ok)) = &self.message {
                ui.colored_label(if *ok { OK } else { BAD }, msg);
                ui.separator();
            }
            match self.tab {
                Tab::Crosshair => self.crosshair_tab(ui, &mut cfg),
                Tab::Lenses => self.lenses_tab(ui, &mut cfg),
                Tab::Hotkeys => self.hotkeys_tab(ui, &mut cfg),
                Tab::Share => self.share_tab(ui, &mut cfg),
                Tab::General => self.general_tab(ui, &mut cfg),
            }
        });

        let mut st = self.shared.lock();
        st.binding = self.binding.is_some();
        st.typing = ctx.egui_wants_keyboard_input();
        st.lens_preview = self.tab == Tab::Lenses;
        if cfg != before {
            cfg.sanitize();
            if cfg.language != before.language {
                i18n::set(cfg.language);
            }
            st.cfg = cfg;
            st.mark_changed();
        }
        drop(st);
        if self.binding.is_some() {
            ctx.request_repaint();
        } else {
            // Pick up profile switches made by hotkeys, tray or game detection.
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    fn on_exit(&mut self) {
        self.shared.lock().save_if_changed();
    }
}
