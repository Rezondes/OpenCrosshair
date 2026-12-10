//! The other pages: lenses (zoom, inversion, filter, motion), hotkeys, share, general (with the sonar).

use super::{App, card_full, card_title, color, reset_button, slider};
use crate::config::{self, Bind, ColorGrade, ColorVision, Config, Crosshair, Hotkey, KeyMode, Language, Lens, LensLook, LensPosition, LensShape, MotionPause, Smoothing, Sonar, ZoomSteps};
use crate::i18n::t;
use crate::input::{self, Capture};
use crate::theme::{self, icon};
use crate::sonar::Problem;
use crate::{render, system};
use eframe::egui::{self, Color32, Rect, RichText, Sense, TextureOptions, Ui, pos2, vec2};

impl App {
    pub(super) fn key_button(&mut self, ui: &mut Ui, label: &str, target: Bind, key: &mut Hotkey) {
        ui.label(label);
        let listening = self.binding.as_ref().is_some_and(|(b, _)| *b == target);
        let text = if listening { t("Press keys... (Esc or click cancels)", "Tasten drücken... (Esc oder Klick bricht ab)").to_string() } else { input::hotkey_name(key) };
        // Several actions on one press stay allowed; the key shows in the warning color.
        let others = if listening { vec![] } else { target.sharing(&self.bound) };
        let text = if others.is_empty() { RichText::new(text) } else { RichText::new(text).color(theme::WARNING) };
        let label = (theme::icon_text(icon::KEYBOARD, theme::ICON_SIZE), text);
        let resp = ui.add(egui::Button::new(label).selected(listening).min_size(vec2(220.0, 0.0)));
        let resp = if others.is_empty() { resp } else { resp.on_hover_text(format!("{} {}", t("Also:", "Auch:"), self.bind_names(&others))) };
        if resp.clicked() {
            self.binding = Some((target, Capture::new()));
        }
        if ui.add_enabled_ui(key.key != 0, |ui| theme::icon_only_button(ui, icon::DELETE, t("Clear", "Entfernen"))).inner.clicked() {
            *key = Hotkey::default();
        }
        ui.end_row();
    }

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

    pub(super) fn hotkeys_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        hint(ui, t(
            "Hotkeys work everywhere, in games and in this window, and are passed on to the program in front. Combos with Ctrl, Shift and Alt are possible. They pause while you type in a text field here. One key may do several things at once; such keys show in amber, their tooltip names the others.",
            "Hotkeys wirken überall, in Spielen und in diesem Fenster, und kommen beim Programm im Vordergrund trotzdem an. Kombinationen mit Strg, Shift und Alt sind möglich. Während du hier in ein Textfeld tippst, sind sie aus. Eine Taste darf mehreres zugleich tun; solche Tasten sind bernsteinfarben, ihr Tooltip nennt die anderen.",
        ));
        ui.add_space(theme::SP_2);
        card_full(ui, |ui| {
            let binds = [Bind::ToggleCrosshair, Bind::NextProfile, Bind::PrevProfile, Bind::OpenSettings, Bind::ToggleSonar, Bind::ToggleHideFromCapture];
            keys_title(ui, t("Overlay", "Overlay"), cfg, &binds);
            egui::Grid::new("hotkeys").num_columns(3).spacing([theme::SP_3, theme::SP_2]).show(ui, |ui| {
                for b in binds {
                    self.key_button(ui, &bind_name(b), b, cfg.hotkey_mut(b));
                }
            });
            hint(ui, t("Each profile can also have a key of its own that switches straight to it, on its card on the Crosshair tab.", "Jedes Profil kann außerdem eine eigene Taste haben, die direkt dorthin wechselt, auf seiner Karte im Tab Crosshair."));
        });
        card_full(ui, |ui| {
            let binds = [Bind::Zoom, Bind::Invert, Bind::Filter, Bind::Motion, Bind::ZoomStep, Bind::ZoomWheelHold];
            keys_title(ui, t("Lenses", "Lupen"), cfg, &binds);
            hint(ui, t("Also on the lens cards, where each lens's key mode is set.", "Auch auf den Lupenkarten, wo der Tastenmodus jeder Lupe steht."));
            egui::Grid::new("lens_keys").num_columns(3).spacing([theme::SP_3, theme::SP_2]).show(ui, |ui| {
                for b in binds {
                    self.key_button(ui, &bind_name(b), b, cfg.hotkey_mut(b));
                }
            });
        });
        card_full(ui, |ui| {
            let d = Config::default().hotkeys;
            let h = &mut cfg.hotkeys;
            if card_title(ui, t("Aim", "Zielen"), (h.aim, h.aim_mode) != (d.aim, d.aim_mode)) {
                (h.aim, h.aim_mode) = (d.aim, d.aim_mode);
            }
            egui::Grid::new("aim_keys").num_columns(3).spacing([theme::SP_3, theme::SP_2]).show(ui, |ui| {
                self.key_button(ui, &bind_name(Bind::Aim), Bind::Aim, &mut cfg.hotkeys.aim);
                ui.label(t("Aim key mode", "Zielen-Modus"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut cfg.hotkeys.aim_mode, KeyMode::Hold, t("Hold", "Halten"));
                    ui.selectable_value(&mut cfg.hotkeys.aim_mode, KeyMode::Toggle, t("Toggle", "Umschalten"));
                });
                ui.end_row();
            });
            hint(ui, t(
                "Aim hides the crosshair in profiles with \"Hide while aiming\" on. Toggle: each press starts or ends aiming; switching profiles, hiding the crosshair or another program coming to the front ends it.",
                "Zielen blendet das Crosshair in Profilen mit \"Beim Zielen ausblenden\" aus. Umschalten: jeder Druck beginnt oder beendet das Zielen; ein Profilwechsel, das Ausblenden des Crosshairs oder ein anderes Programm im Vordergrund beendet es.",
            ));
        });
        card_full(ui, |ui| {
            let binds = [Bind::Move(0), Bind::Move(1), Bind::Move(2), Bind::Move(3), Bind::Fire];
            keys_title(ui, t("Movement keys", "Bewegungstasten"), cfg, &binds);
            hint(ui, t(
                "The crosshair spread (Crosshair tab, Lines) and the motion lens pause read these, e.g. arrow keys or Z Q S D. Held modifiers do not matter. By default W A S D and the left mouse button.",
                "Die Spreizung (Tab Crosshair, Linien) und die Pause der Bewegungslupe lesen diese, z. B. Pfeiltasten oder Z Q S D. Gehaltene Modifikatoren spielen keine Rolle. Standard sind W A S D und die linke Maustaste.",
            ));
            egui::Grid::new("movement_keys").num_columns(3).spacing([theme::SP_3, theme::SP_2]).show(ui, |ui| {
                for b in binds {
                    self.key_button(ui, &bind_name(b), b, cfg.hotkey_mut(b));
                }
            });
        });
        card_full(ui, |ui| {
            let binds = [Bind::MotionPause(0), Bind::MotionPause(1), Bind::MotionPause(2)];
            keys_title(ui, t("Motion lens pause", "Pause der Bewegungslupe"), cfg, &binds);
            hint(ui, t(
                "The motion marks hide while one of these is held, whatever the modifiers. More reasons to hide them are on the motion lens card.",
                "Die Bewegungsmarkierung pausiert, solange eine davon gedrückt ist, egal welche Modifikatoren. Weitere Gründe stehen auf der Karte der Bewegungslupe.",
            ));
            egui::Grid::new("pause_keys").num_columns(3).spacing([theme::SP_3, theme::SP_2]).show(ui, |ui| {
                for b in binds {
                    self.key_button(ui, &bind_name(b), b, cfg.hotkey_mut(b));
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
            let (paste, added) = (t("Paste a share code", "Share-Code"), t(
                "a Counter-Strike crosshair code (CSGO-... or CS...) or crosshair JSON. It is added as a new profile. A Counter-Strike code is only approximated: static, sizes for a 1080p screen.",
                "einen Counter-Strike-Crosshair-Code (CSGO-... oder CS...) oder Crosshair-JSON einfügen. Er wird als neues Profil angelegt. Ein Counter-Strike-Code wird nur angenähert: statisch, Größen für einen 1080p-Bildschirm.",
            ));
            ui.label(RichText::new(format!("{paste} ({prefix}...), {added}")).color(theme::TEXT_MUTED));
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
                    let selected = in_use.as_deref() == Some(m.name.as_str());
                    let resp = ui.radio(selected, monitor_label(i, m));
                    self.identify_on_hover(&resp, m, i);
                    if resp.clicked() {
                        cfg.monitor = if m.primary { String::new() } else { m.name.clone() };
                    }
                }
                hint(ui, t("Point at one to see its number on it. A profile can pick its own on its card (Crosshair tab).", "Zeige auf einen, um seine Nummer darauf zu sehen. Ein Profil kann auf seiner Karte (Tab Crosshair) einen eigenen wählen."));
                ui.checkbox(&mut cfg.follow_game_monitor, t("Follow the game's monitor while a game from a profile is in front", "Dem Monitor des Spiels folgen, solange ein Spiel aus einem Profil im Vordergrund ist"));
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

            row_label(ui, icon::OPEN, t("Updates", "Updates"));
            ui.vertical(|ui| {
                if ui.checkbox(&mut cfg.check_updates, t("Check GitHub for a new version at startup", "Beim Start auf GitHub nach einer neuen Version suchen")).changed() && cfg.check_updates {
                    crate::update::check(self.shared.clone());
                }
                if let Some(r) = self.shared.update.get() {
                    ui.horizontal(|ui| {
                        ui.colored_label(theme::ACCENT, format!("{} {}", t("New version available:", "Neue Version verfügbar:"), r.version));
                        ui.hyperlink_to(t("Open download page", "Download-Seite öffnen"), &r.url);
                    });
                }
            });
            ui.end_row();

            row_label(ui, icon::CROSSHAIR, t("Visibility", "Sichtbarkeit"));
            ui.vertical(|ui| {
                ui.checkbox(&mut cfg.only_in_games, t("Only show while a game from a profile is in front", "Nur anzeigen, wenn ein Spiel aus einem Profil im Vordergrund ist"));
                if cfg.only_in_games && cfg.profiles.iter().all(|p| p.games.iter().all(String::is_empty)) {
                    ui.colored_label(theme::DANGER, t("No profile has a game yet (Crosshair tab, \"Games\").", "Noch kein Profil hat ein Spiel (Tab Crosshair, \"Spiele\")."));
                }
                ui.checkbox(&mut cfg.profile_toast, t("Show the profile name briefly when the profile changes by hotkey, tray or game", "Profilnamen kurz anzeigen, wenn das Profil per Hotkey, Tray oder Spiel wechselt"));
                if cfg.profile_toast {
                    ui.horizontal(|ui| {
                        ui.add_space(theme::SP_4);
                        ui.label(t("for", "für"));
                        let ms = egui::Slider::new(&mut cfg.profile_toast_ms, config::PROFILE_TOAST_MS)
                            .step_by(100.0)
                            .custom_formatter(|v, _| format!("{:.1} s", v / 1000.0).replace('.', t(".", ",")))
                            .custom_parser(|s| s.trim().trim_end_matches('s').trim().replace(',', ".").parse::<f64>().ok().map(|v| (v * 1000.0).round()));
                        ui.add(ms).on_hover_text(t("Fading out included.", "Ausblenden eingerechnet."));
                    });
                }
                ui.checkbox(&mut cfg.hide_from_capture, t("Hide crosshair from recordings and screenshots (OBS, Game Bar)", "Crosshair in Aufnahmen und Screenshots ausblenden (OBS, Game Bar)"));
                let told = cfg.hinted_exes.len();
                let tip = t(
                    "OpenCrosshair says once per program when a game runs in exclusive fullscreen or as administrator, where the crosshair or the hotkeys may not work.",
                    "OpenCrosshair sagt einmal pro Programm, wenn ein Spiel im exklusiven Vollbild oder als Administrator läuft, wo Crosshair oder Hotkeys womöglich nicht wirken.",
                );
                let label = format!("{} ({told})", t("Show hints again", "Hinweise wieder zeigen"));
                if ui.add_enabled_ui(told > 0, |ui| theme::icon_button(ui, icon::RESET, &label)).inner.on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
                    cfg.hinted_exes.clear();
                }
            });
            ui.end_row();

            row_label(ui, icon::GAME, t("After a game", "Nach einem Spiel"));
            let tip = t(
                "When a game switched profiles and no game from a profile is in front any more, the crosshair goes back to this profile. While this window is in front it waits. Switching profiles by hand while the game is in front keeps that choice instead.",
                "Hat ein Spiel das Profil gewechselt und ist kein Spiel aus einem Profil mehr im Vordergrund, wechselt das Crosshair zu diesem Profil zurück. Solange dieses Fenster im Vordergrund ist, wartet es. Wer im Spiel von Hand das Profil wechselt, behält diese Wahl.",
            );
            let previous = t("previous profile", "vorheriges Profil");
            let profiles = &cfg.profiles;
            let shown = cfg.after_game.and_then(|i| profiles.get(i)).map_or(previous, |p| p.name.as_str());
            egui::ComboBox::from_id_salt("after_game").selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut cfg.after_game, None, previous);
                for (i, p) in profiles.iter().enumerate() {
                    ui.selectable_value(&mut cfg.after_game, Some(i), &p.name);
                }
            }).response.on_hover_text(tip);
            ui.end_row();
        });
        });
        card_full(ui, |ui| {
            let s = &mut cfg.sonar;
            // On or off and the sound source are choices, not looks: a reset keeps them.
            let d = Sonar { enabled: s.enabled, device: s.device.clone(), ..Sonar::default() };
            ui.horizontal(|ui| {
                ui.checkbox(&mut s.enabled, theme::section_title(t("Sonar", "Sonar")));
                if reset_button(ui, *s != d) {
                    *s = d;
                }
            });
            hint(ui, t(
                "Arcs around the crosshair light up toward loud sounds, such as steps and shots.",
                "Bögen um das Crosshair leuchten in Richtung lauter Geräusche auf, etwa Schritte und Schüsse.",
            ));
            if s.enabled {
                ui.colored_label(theme::DANGER, t(
                    "Listens to what this PC plays, only here and only while on. The direction is a guess from the speaker channels (stereo: left or right only), and any loud sound counts. Some games and anti-cheat systems may treat such aids as unfair; check their rules first.",
                    "Hört mit, was dieser PC abspielt, nur hier und nur solange es an ist. Die Richtung ist aus den Lautsprecherkanälen geschätzt (Stereo: nur links oder rechts), und jedes laute Geräusch zählt. Manche Spiele und Anti-Cheat-Systeme können solche Hilfen als unfair werten; prüfe vorher ihre Regeln.",
                ));
                ui.add_space(theme::SP_1);
                theme::form_grid("sonar").show(ui, |ui| {
                    ui.label(t("Sound source", "Soundquelle"));
                    let default = t("Windows default output", "Standardausgabegerät");
                    let shown = if s.device.is_empty() { default } else { s.device.as_str() };
                    egui::ComboBox::from_id_salt("sonar_device").selected_text(shown).width(240.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut s.device, String::new(), default);
                        // Listed only while open; a few milliseconds of COM.
                        for name in crate::sonar::audio_devices() {
                            ui.selectable_value(&mut s.device, name.clone(), name);
                        }
                    }).response.on_hover_text(t(
                        "Pick where your game sound is: an output (heard as it plays) or an input such as a mixer's game mix. The default follows the Windows default output when it switches.",
                        "Wähle, wo dein Spielsound liegt: eine Ausgabe (wird beim Abspielen mitgehört) oder ein Eingang wie der Game-Mix eines Mixers. Der Standard folgt dem Windows-Standardausgabegerät, wenn es wechselt.",
                    ));
                    ui.end_row();
                    ui.label(t("Sensitivity", "Empfindlichkeit"));
                    ui.add(egui::Slider::new(&mut s.sensitivity, config::SONAR_SENSITIVITY).suffix(" %"));
                    ui.end_row();
                    ui.label(t("Distance from the center", "Abstand zur Mitte"));
                    ui.add(egui::Slider::new(&mut s.radius, config::SONAR_RADIUS).suffix(" px"));
                    ui.end_row();
                    ui.label(t("Thickness", "Dicke"));
                    ui.add(egui::Slider::new(&mut s.size, config::SONAR_SIZE).suffix(" px"));
                    ui.end_row();
                    color(ui, t("Color", "Farbe"), &mut s.color);
                });
                match self.shared.lock().status.sonar.clone() {
                    Some(Problem::NoDevice) => {
                        ui.colored_label(theme::DANGER, t("No device: nothing to listen to. Tried again every few seconds.", "Kein Gerät: nichts zum Mithören. Wird alle paar Sekunden erneut versucht."));
                    }
                    Some(Problem::Failed(e)) => {
                        ui.colored_label(theme::DANGER, format!("{} {e}", t("Capture failed, tried again every few seconds:", "Aufnahme fehlgeschlagen, wird alle paar Sekunden erneut versucht:")));
                    }
                    None => {}
                }
                ui.add_space(theme::SP_2);
                let (arcs, level) = {
                    let st = self.shared.lock();
                    (st.sonar_arcs, st.sonar_level)
                };
                ui.horizontal_top(|ui| {
                    self.sonar_preview(ui, &arcs, s);
                    ui.add_space(theme::SP_3);
                    ui.vertical(|ui| {
                        ui.label(t("Sound level", "Pegel"));
                        ui.add(egui::ProgressBar::new(level).desired_width(200.0));
                        hint(ui, t(
                            "Moves with any sound from the source. If it stays empty while the game plays, pick another source. Sounds from the middle and steady sounds light no arc.",
                            "Bewegt sich bei jedem Ton der Quelle. Bleibt er leer, während das Spiel läuft, wähle eine andere Quelle. Töne aus der Mitte und gleichbleibende Töne lassen keinen Bogen leuchten.",
                        ));
                        ui.add_space(theme::SP_1);
                        if theme::icon_button(ui, icon::PLAY, t("Test", "Testen")).on_hover_text(t(
                            "Lights each direction once on the screen, clockwise from ahead.",
                            "Lässt jede Richtung einmal auf dem Bildschirm aufleuchten, im Uhrzeigersinn ab vorne.",
                        )).clicked() {
                            self.shared.lock().sonar_test = true;
                        }
                    });
                });
            }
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
            if theme::icon_button(ui, icon::SAVE, t("Export all settings...", "Alle Einstellungen exportieren...")).on_hover_text(t(
                "Every profile with its games, own lenses and key, and every global setting and key, in one file.",
                "Alle Profile mit ihren Spielen, eigenen Lupen und Tasten, dazu alle globalen Einstellungen und Tasten, in einer Datei.",
            )).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("OpenCrosshair", &["json"]).set_file_name("OpenCrosshair settings.json").save_file()
            {
                let json = serde_json::to_vec_pretty(&*cfg).expect("config serializes");
                match std::fs::write(&path, json) {
                    Ok(()) => self.ok(format!("{} {}", t("Saved", "Gespeichert:"), path.display())),
                    Err(e) => self.fail(format!("{} {e}", t("Could not save:", "Speichern fehlgeschlagen:"))),
                }
            }
            if theme::icon_button(ui, icon::OPEN, t("Import all settings...", "Alle Einstellungen importieren...")).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("OpenCrosshair", &["json"]).pick_file()
            {
                match Config::read_file(&path) {
                    Ok(c) => self.import_all = Some(c),
                    Err(e) => self.fail(format!("{} {e}", t("Import failed:", "Import fehlgeschlagen:"))),
                }
            }
        });
    }

    /// After "Import all settings...": replace everything, or only add the file's profiles.
    /// Either is one edit, undone with Ctrl+Z.
    pub(super) fn import_all_modal(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let Some(imported) = &self.import_all else { return };
        let n = imported.profiles.len();
        let (mut replace, mut add, mut cancel) = (false, false, false);
        let modal = egui::Modal::new(egui::Id::unique("import_all"))
            .backdrop_color(theme::BACKDROP)
            .frame(egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::R_CARD).shadow(theme::SHADOW_POPUP).inner_margin(egui::Margin::same(theme::SP_4 as i8)))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.horizontal(|ui| {
                    ui.label(theme::icon_text(icon::OPEN, 18.0).color(theme::ACCENT));
                    ui.label(theme::section_title(t("Import settings", "Einstellungen importieren")));
                });
                ui.add_space(theme::SP_2);
                ui.label(format!(
                    "{n} {} {}",
                    t("profiles in the file.", "Profile in der Datei."),
                    t("Replace everything with the file, or add its profiles and keep the rest as it is? Ctrl+Z goes back.", "Alles durch die Datei ersetzen, oder ihre Profile hinzufügen und den Rest lassen, wie er ist? Strg+Z geht zurück."),
                ));
                ui.add_space(theme::SP_4);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    add = theme::primary_button(ui, icon::ADD, t("Add its profiles", "Profile hinzufügen")).clicked();
                    replace = theme::icon_button(ui, icon::REDO, t("Replace everything", "Alles ersetzen")).clicked();
                    cancel = ui.button(t("Cancel", "Abbrechen")).clicked();
                });
            });
        if replace {
            *cfg = self.import_all.take().expect("checked above");
            self.ok(t("Settings imported.", "Einstellungen importiert."));
        } else if add {
            let added = cfg.add_profiles_of(self.import_all.take().expect("checked above"));
            if added < n {
                self.fail(format!("{added} {} {n} {}", t("of", "von"), t("profiles added; no room for more.", "Profilen hinzugefügt; mehr passen nicht.")));
            } else {
                self.ok(format!("{added} {}", t("profiles added.", "Profile hinzugefügt.")));
            }
        } else if cancel || modal.should_close() {
            self.import_all = None;
        }
    }
}

impl App {
    /// The arcs `alphas` as `render::sonar` draws them on the screen, shrunk to fit the box
    /// (never enlarged), around a small cross for the crosshair. Unlit arcs show faintly, so
    /// the eight places are clear.
    fn sonar_preview(&mut self, ui: &mut Ui, alphas: &[f32; 8], s: &Sonar) {
        const SIDE: f32 = 160.0;
        let ppp = ui.ctx().pixels_per_point();
        let k = ((SIDE * ppp / 2.0 - 3.0) / (s.radius + s.size + 2) as f32).min(1.0);
        let shown = Sonar { radius: (s.radius as f32 * k).round() as u32, size: ((s.size as f32 * k).round() as u32).max(1), ..s.clone() };
        let key = (alphas.map(|a| a.max(0.15)), shown);
        if self.sonar_preview.as_ref().is_none_or(|(k, _)| *k != key) {
            let pm = render::sonar(&key.0, &key.1);
            let img = egui::ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
            self.sonar_preview = Some((key, ui.ctx().load_texture("sonar_preview", img, TextureOptions::LINEAR)));
        }
        let tex = &self.sonar_preview.as_ref().unwrap().1;
        let (rect, _) = ui.allocate_exact_size(vec2(SIDE, SIDE), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, theme::R_CONTROL, theme::PREVIEW_BGS[0]);
        let size = vec2(tex.resolution()[0] as f32, tex.resolution()[1] as f32) / ppp;
        painter.image(tex.id(), Rect::from_center_size(rect.center(), size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        let (c, cross) = (rect.center(), egui::Stroke::new(1.5, theme::TEXT));
        painter.line_segment([c - vec2(6.0, 0.0), c + vec2(6.0, 0.0)], cross);
        painter.line_segment([c - vec2(0.0, 6.0), c + vec2(0.0, 6.0)], cross);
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
fn full_size_slider(ui: &mut Ui, label: &str, half: &mut u32) {
    ui.label(label);
    let slider = egui::Slider::new(half, config::LENS_RADIUS)
        .suffix(" px")
        .custom_formatter(|v, _| format!("{}", 2.0 * v + 1.0))
        .custom_parser(|s| s.trim().parse::<f64>().ok().map(|v| ((v - 1.0) / 2.0).round()));
    ui.add(slider);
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
                ui.add(egui::Slider::new(&mut lens.radius, config::LENS_RADIUS).suffix(" px"));
                ui.end_row();
            }
            LensShape::Rect => {
                full_size_slider(ui, t("Width", "Breite"), &mut lens.half_width);
                full_size_slider(ui, t("Height", "Höhe"), &mut lens.half_height);
            }
        }
        if zoom {
            ui.label(t("Magnification", "Vergrößerung"));
            ui.add(egui::Slider::new(&mut lens.factor, config::ZOOM_FACTOR).suffix("x").step_by(0.25));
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
                ui.add(egui::Slider::new(&mut lens.margin, config::LENS_MARGIN).suffix(" px"));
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

/// A monitor entry: "Monitor 2: 2560x1440 at 1920, 0, primary".
pub(super) fn monitor_label(i: usize, m: &system::Monitor) -> String {
    let ((w, h), (x, y)) = (m.size(), m.position());
    let primary = if m.primary { t(", primary", ", Hauptmonitor") } else { "" };
    format!("{} {}: {w}x{h} {} {x}, {y}{primary}", t("Monitor", "Monitor"), i + 1, t("at", "bei"))
}

impl App {
    /// While `resp` (an entry for monitor `m`, number `i + 1`) is hovered, the overlay shows
    /// that number big on that monitor.
    pub(super) fn identify_on_hover(&mut self, resp: &egui::Response, m: &system::Monitor, i: usize) {
        if resp.hovered() {
            self.identify = Some((m.name.clone(), i + 1));
        }
    }
}

/// What a binding does, as its row on the Hotkeys tab names it.
pub(super) fn bind_name(b: Bind) -> String {
    match b {
        Bind::ToggleCrosshair => t("Show / hide crosshair", "Crosshair ein / aus").into(),
        Bind::NextProfile => t("Next profile", "Nächstes Profil").into(),
        Bind::PrevProfile => t("Previous profile", "Vorheriges Profil").into(),
        Bind::OpenSettings => t("Open this window", "Dieses Fenster öffnen").into(),
        Bind::Zoom => t("Zoom", "Zoom").into(),
        Bind::Invert => t("Color inversion", "Farbinvertierung").into(),
        Bind::Filter => t("Visibility filter", "Sichtfilter").into(),
        Bind::Motion => t("Motion", "Bewegung").into(),
        Bind::ZoomStep => t("Zoom steps", "Zoomstufen").into(),
        Bind::ZoomWheelHold => t("Wheel zooms only while held", "Mausrad zoomt nur solange gedrückt").into(),
        Bind::MotionPause(i) => format!("{} {}", t("Pause while held", "Pause solange gedrückt"), i + 1),
        Bind::Aim => t("Aim", "Zielen").into(),
        Bind::Move(i) => [t("Forward", "Vorwärts"), t("Left", "Links"), t("Back", "Rückwärts"), t("Right", "Rechts")][i as usize & 3].into(),
        Bind::Fire => t("Fire", "Schießen").into(),
        Bind::ToggleSonar => t("Sonar on / off", "Sonar ein / aus").into(),
        Bind::ToggleHideFromCapture => t("Hide from recordings on / off", "In Aufnahmen ausblenden ein / aus").into(),
        Bind::Profile(i) => format!("{} {}", t("Profile", "Profil"), i + 1),
    }
}

impl App {
    /// The names of `binds`, profile keys by their profile's name.
    pub(super) fn bind_names(&self, binds: &[Bind]) -> String {
        let name = |b: Bind| match b {
            Bind::Profile(i) if i < self.profile_names.len() => format!("{} \"{}\"", t("Profile", "Profil"), self.profile_names[i]),
            b => bind_name(b),
        };
        binds.iter().map(|&b| name(b)).collect::<Vec<_>>().join(", ")
    }
}

/// A hotkey card's title whose reset gives `binds` their keys of a fresh config.
fn keys_title(ui: &mut Ui, title: &str, cfg: &mut Config, binds: &[Bind]) {
    let mut d = Config::default();
    let changed = binds.iter().any(|&b| cfg.hotkey_mut(b) != d.hotkey_mut(b));
    if card_title(ui, title, changed) {
        for &b in binds {
            *cfg.hotkey_mut(b) = *d.hotkey_mut(b);
        }
    }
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
