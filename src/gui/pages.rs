//! The other pages: zoom and inversion, hotkeys, share, general.

use super::{App, card_full, color, slider};
use crate::config::{self, Bind, Config, Crosshair, Hotkey, KeyMode, Language, Lens};
use crate::i18n::t;
use crate::input::{self, Capture};
use crate::theme::{self, icon};
use crate::{render, system};
use eframe::egui::{self, Color32, RichText, Sense, Ui, vec2};

impl App {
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

    pub(super) fn lenses_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        hint(ui, t(
            "Both lenses sit on the screen center. While this tab is open, their radii are outlined on the screen in the colors next to the titles. With both on, the screen is inverted first and then zoomed, so the inverted area grows by the zoom factor.",
            "Beide Lupen sitzen in der Bildschirmmitte. Solange dieser Tab offen ist, sind ihre Radien auf dem Bildschirm in den Farben neben den Titeln eingezeichnet. Sind beide an, wird erst invertiert und dann gezoomt, die invertierte Fläche wächst also um den Zoomfaktor.",
        ));
        ui.add_space(theme::SP_2);
        // Side by side when both cards get their full width, stacked otherwise.
        const LENS_CARD: f32 = 420.0;
        let side_by_side = ui.available_width() >= 2.0 * LENS_CARD + theme::SP_4;
        let width = if side_by_side { (ui.available_width() - theme::SP_4) / 2.0 } else { ui.available_width() }.min(520.0);
        if side_by_side {
            ui.horizontal_top(|ui| {
                self.lens_card(ui, cfg, true, width);
                ui.add_space(theme::SP_4);
                self.lens_card(ui, cfg, false, width);
            });
        } else {
            self.lens_card(ui, cfg, true, width);
            self.lens_card(ui, cfg, false, width);
        }
    }

    fn lens_card(&mut self, ui: &mut Ui, cfg: &mut Config, zoom: bool, width: f32) {
        ui.vertical(|ui| {
            ui.set_width(width);
            card_full(ui, |ui| {
                let (lens, ic, title, color, bind, id) = if zoom {
                    (&mut cfg.zoom, icon::ZOOM, t("Zoom", "Zoom"), render::ZOOM_PREVIEW, Bind::Zoom, "zoom")
                } else {
                    (&mut cfg.invert, icon::INVERT, t("Color inversion", "Farbinvertierung"), render::INVERT_PREVIEW, Bind::Invert, "invert")
                };
                lens_title(ui, ic, title, color);
                lens_editor(ui, id, lens, zoom);
                egui::Grid::new((id, "key")).num_columns(3).show(ui, |ui| self.key_button(ui, t("Key", "Taste"), bind, &mut lens.key));
            });
        });
    }

    pub(super) fn hotkeys_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        hint(ui, t(
            "Hotkeys work everywhere, in games and in this window, and are passed on to the program in front. Combos with Ctrl, Shift and Alt are possible. They pause while you type in a text field here.",
            "Hotkeys wirken überall, in Spielen und in diesem Fenster, und kommen beim Programm im Vordergrund trotzdem an. Kombinationen mit Strg, Shift und Alt sind möglich. Während du hier in ein Textfeld tippst, sind sie aus.",
        ));
        ui.add_space(theme::SP_2);
        card_full(ui, |ui| {
            egui::Grid::new("hotkeys").num_columns(3).spacing([theme::SP_3, theme::SP_2]).show(ui, |ui| {
                for (b, label) in [
                    (Bind::ToggleCrosshair, t("Show / hide crosshair", "Crosshair ein / aus")),
                    (Bind::NextProfile, t("Next profile", "Nächstes Profil")),
                    (Bind::PrevProfile, t("Previous profile", "Vorheriges Profil")),
                    (Bind::OpenSettings, t("Open this window", "Dieses Fenster öffnen")),
                ] {
                    self.key_button(ui, label, b, cfg.hotkey_mut(b));
                }
            });
        });
    }

    pub(super) fn share_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        let c = cfg.crosshair().clone();
        card_full(ui, |ui| {
            ui.label(theme::section_title(&format!("{} \"{}\"", t("Share", "Teilen:"), c.name)));
            ui.horizontal(|ui| {
                if theme::primary_button(ui, icon::COPY, t("Copy share code", "Share-Code kopieren")).clicked() {
                    ui.ctx().copy_text(c.to_share_code());
                    self.ok(t("Share code copied to the clipboard.", "Share-Code in die Zwischenablage kopiert."));
                }
                if theme::icon_button(ui, icon::SAVE, t("Export to file...", "Als Datei exportieren...")).clicked()
                    && let Some(path) = rfd::FileDialog::new().add_filter("Crosshair", &["json"]).set_file_name(format!("{}.json", c.name)).save_file()
                {
                    let json = serde_json::to_string_pretty(&c.shareable()).expect("crosshair serializes");
                    match std::fs::write(&path, json) {
                        Ok(()) => self.ok(format!("{} {}", t("Saved", "Gespeichert:"), path.display())),
                        Err(e) => self.fail(format!("{} {e}", t("Could not save:", "Speichern fehlgeschlagen:"))),
                    }
                }
            });
            if !c.image.png.is_empty() {
                ui.label(RichText::new(t("The image is part of the code, so the code is long.", "Das Bild steckt im Code, deshalb ist er lang.")).small().color(theme::TEXT_MUTED));
            }
        });
        card_full(ui, |ui| {
            ui.label(theme::section_title(t("Import", "Importieren")));
            let prefix = config::SHARE_PREFIX;
            let (paste, added) = (t("Paste a share code", "Share-Code"), t("or crosshair JSON. It is added as a new profile.", "oder Crosshair-JSON einfügen. Er wird als neues Profil angelegt."));
            ui.label(RichText::new(format!("{paste} ({prefix}...) {added}")).color(theme::TEXT_MUTED));
            ui.add(egui::TextEdit::multiline(&mut self.import_text).desired_rows(3).desired_width(f32::INFINITY).hint_text(format!("{prefix}...")));
            ui.horizontal(|ui| {
                let ready = !self.import_text.trim().is_empty();
                let clicked = ui.add_enabled_ui(ready, |ui| theme::primary_button(ui, icon::PASTE, t("Import code", "Code importieren"))).inner.clicked();
                if clicked {
                    let r = Crosshair::from_share_code(&self.import_text);
                    if r.is_ok() {
                        self.import_text.clear();
                    }
                    self.add_imported(cfg, r);
                }
                if theme::icon_button(ui, icon::OPEN, t("Import from file...", "Aus Datei importieren...")).clicked()
                    && let Some(path) = rfd::FileDialog::new().add_filter("Crosshair", &["json"]).pick_file()
                {
                    // The size cap keeps a wrong file pick from loading something huge.
                    let r = match std::fs::metadata(&path) {
                        Ok(m) if m.len() > config::MAX_IMPORT_BYTES as u64 => Err(t("File is too large for a crosshair.", "Datei ist zu groß für ein Crosshair.").to_string()),
                        _ => std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| Crosshair::from_share_code(&s)),
                    };
                    self.add_imported(cfg, r);
                }
            });
        });
    }

    fn add_imported(&mut self, cfg: &mut Config, r: Result<Crosshair, String>) {
        match r {
            Ok(c) => {
                self.ok(format!("{} \"{}\".", t("Imported", "Importiert:"), c.name));
                cfg.add_profile(c);
            }
            Err(e) => self.fail(format!("{} {e}", t("Import failed:", "Import fehlgeschlagen:"))),
        }
    }

    pub(super) fn general_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        card_full(ui, |ui| {
        egui::Grid::new("general_settings").num_columns(2).spacing([theme::SP_4, theme::SP_3]).show(ui, |ui| {
            row_label(ui, icon::LANGUAGE, t("Language", "Sprache"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut cfg.language, Language::System, t("System", "System"));
                ui.selectable_value(&mut cfg.language, Language::German, "Deutsch");
                ui.selectable_value(&mut cfg.language, Language::English, "English");
            });
            ui.end_row();

            row_label(ui, icon::MONITOR, t("Monitor", "Monitor"));
            ui.vertical(|ui| {
                let monitors = system::monitors();
                let in_use = system::resolve_monitor(&monitors, &cfg.monitor).map(|m| m.name.clone());
                for (i, m) in monitors.iter().enumerate() {
                    let (w, h) = m.size();
                    let primary = if m.primary { t(", primary", ", Hauptmonitor") } else { "" };
                    let selected = in_use.as_deref() == Some(m.name.as_str());
                    if ui.radio(selected, format!("{} {}: {w}x{h}{primary}", t("Monitor", "Monitor"), i + 1)).clicked() {
                        cfg.monitor = if m.primary { String::new() } else { m.name.clone() };
                    }
                }
            });
            ui.end_row();

            row_label(ui, icon::POWER, t("Startup", "Start"));
            let mut on = *self.autostart.get_or_insert_with(system::autostart_enabled);
            if ui.checkbox(&mut on, t("Start with Windows (in the tray)", "Mit Windows starten (im Tray)")).changed() {
                match system::set_autostart(on) {
                    Ok(()) => self.autostart = Some(on),
                    Err(e) => self.fail(e),
                }
            }
            ui.end_row();

            row_label(ui, icon::CROSSHAIR, t("Visibility", "Sichtbarkeit"));
            ui.vertical(|ui| {
                ui.checkbox(&mut cfg.only_in_games, t("Only show while a game from a profile is in front", "Nur anzeigen, wenn ein Spiel aus einem Profil im Vordergrund ist"));
                if cfg.only_in_games && cfg.profiles.iter().all(|p| p.game.is_empty()) {
                    ui.colored_label(theme::DANGER, t("No profile has a game yet (Crosshair tab, field \"Game\").", "Noch kein Profil hat ein Spiel (Tab Crosshair, Feld \"Spiel\")."));
                }
                ui.checkbox(&mut cfg.hide_from_capture, t("Hide crosshair from recordings and screenshots (OBS, Game Bar)", "Crosshair in Aufnahmen und Screenshots ausblenden (OBS, Game Bar)"));
            });
            ui.end_row();
        });
        });
        ui.add_space(theme::SP_4);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("OpenCrosshair {}", env!("CARGO_PKG_VERSION"))).color(theme::TEXT_MUTED));
            if theme::icon_button(ui, icon::FOLDER, t("Open config folder", "Konfig-Ordner öffnen")).clicked()
                && let Some(dir) = Config::path().parent()
            {
                let _ = std::fs::create_dir_all(dir);
                let _ = std::process::Command::new("explorer").arg(dir).spawn();
            }
        });
    }
}

fn lens_title(ui: &mut Ui, ic: char, text: &str, color: [u8; 4]) {
    ui.horizontal(|ui| {
        ui.label(theme::icon_text(ic, 16.0));
        ui.label(theme::section_title(text));
        // Same colour as the ring this lens draws on the screen while the tab is open.
        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        let [r, g, b, a] = color;
        ui.painter().circle_filled(dot.center(), 5.0, Color32::from_rgba_unmultiplied(r, g, b, a));
    });
    ui.add_space(theme::SP_1);
}

fn lens_editor(ui: &mut Ui, id: &str, lens: &mut Lens, zoom: bool) {
    egui::Grid::new(id).num_columns(2).spacing([theme::SP_3, theme::SP_2]).show(ui, |ui| {
        ui.label(t("Radius", "Radius"));
        ui.add(egui::Slider::new(&mut lens.radius, config::LENS_RADIUS).suffix(" px"));
        ui.end_row();
        if zoom {
            ui.label(t("Magnification", "Vergrößerung"));
            ui.add(egui::Slider::new(&mut lens.factor, config::ZOOM_FACTOR).suffix("x").step_by(0.25));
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

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(theme::TEXT_MUTED));
}

fn row_label(ui: &mut Ui, ic: char, text: &str) {
    ui.horizontal(|ui| {
        ui.label(theme::icon_text(ic, theme::ICON_SIZE).color(theme::TEXT_MUTED));
        ui.label(text);
    });
}
