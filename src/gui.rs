//! Settings window. Closing it only hides it; the overlay and tray icon keep running.

use crate::config::{self, Config, Crosshair, DotShape, Hotkey, ImageLayer, KeyMode, Language, Lens, Outline};
use crate::i18n::{self, t};
use crate::input::{self, Capture, Captured};
use crate::overlay::Shared;
use crate::theme::{self, icon};
use crate::{render, system, tray};
use eframe::egui::{self, Align2, Color32, CursorIcon, Id, Rect, ResizeDirection, RichText, Sense, TextureHandle, TextureOptions, Ui, ViewportCommand, vec2};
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
    preview: Option<(Crosshair, TextureHandle)>,
    preview_bg: usize,
    import_text: String,
    /// Text, success, time shown (seconds of egui time).
    toast: Option<(String, bool, f64)>,
    /// Title bar mark and the pixel side it was rendered at.
    icon: Option<(u32, TextureHandle)>,
    center_guides: bool,
    binding: Option<(Bind, Capture)>,
    confirm_delete: bool,
    autostart: Option<bool>,
    /// Started from autostart: hide once eframe has shown the window.
    start_hidden: bool,
}

/// Largest preview magnification; smaller boxes step down so the whole crosshair fits.
const PREVIEW_ZOOM_MAX: f32 = 4.0;
const TOAST_SECONDS: f64 = 4.0;
const TITLE_BAR_HEIGHT: f32 = 40.0;
const RESIZE_EDGE: f32 = 5.0;
const LOGO_SIZE: f32 = 20.0;
/// Text-heavy pages stop growing here; wider lines are harder to scan.
const PAGE_MAX_WIDTH: f32 = 760.0;
/// Editor column bounds on the crosshair page.
const EDITOR_MIN: f32 = 340.0;
const EDITOR_MAX: f32 = 420.0;
/// Preview box bounds; it takes the room the editor leaves.
const PREVIEW_MIN: f32 = 200.0;
const PREVIEW_MAX: f32 = 640.0;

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
        self.toast = Some((msg.into(), true, f64::NAN));
    }

    fn fail(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), false, f64::NAN));
    }

    fn close_to_tray(&mut self) {
        self.binding = None;
        self.shared.lock().save_if_changed();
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
        let label = (theme::icon_text(icon::KEYBOARD, 14.0), RichText::new(text));
        if ui.add(egui::Button::new(label).selected(listening).min_size(vec2(220.0, 0.0))).clicked() {
            self.binding = Some((target, Capture::new()));
        }
        if ui.add_enabled(key.key != 0, egui::Button::new(theme::icon_text(icon::DELETE, 14.0))).on_hover_text(t("Clear", "Entfernen")).clicked() {
            *key = Hotkey::default();
        }
        ui.end_row();
    }

    fn profiles(&mut self, ui: &mut Ui, cfg: &mut Config) {
        ui.label(RichText::new(t("PROFILES", "PROFILE")).family(theme::display_family()).size(theme::SIZE_SECTION).color(theme::TEXT_MUTED));
        ui.add_space(theme::SP_1);
        ui.horizontal(|ui| {
            if theme::icon_button(ui, icon::ADD, t("New", "Neu")).clicked() {
                cfg.profiles.push(Crosshair { name: format!("Crosshair {}", cfg.profiles.len() + 1), ..Crosshair::default() });
                cfg.active = cfg.profiles.len() - 1;
            }
            if ui.add(egui::Button::new(theme::icon_text(icon::COPY, 14.0))).on_hover_text(t("Duplicate", "Duplizieren")).clicked() {
                let mut c = cfg.crosshair().clone();
                c.name.push_str(t(" copy", " Kopie"));
                c.game.clear();
                cfg.profiles.insert(cfg.active + 1, c);
                cfg.active += 1;
            }
            ui.menu_button((theme::icon_text(icon::LIBRARY, 14.0), RichText::new(t("Template", "Vorlage"))), |ui| {
                for p in config::presets() {
                    if ui.button(&p.name).clicked() {
                        cfg.profiles.push(p);
                        cfg.active = cfg.profiles.len() - 1;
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
                    self.confirm_delete = false;
                }
            }
        });
        ui.add_space(theme::SP_1);
        let can = cfg.profiles.len() > 1;
        let tip = if can { t("Asks before deleting.", "Fragt vor dem Löschen nach.") } else { t("The last profile cannot be deleted.", "Das letzte Profil kann nicht gelöscht werden.") };
        if ui.add_enabled_ui(can, |ui| theme::quiet_button(ui, icon::DELETE, theme::DANGER, t("Delete profile...", "Profil löschen..."))).inner.on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
            self.confirm_delete = true;
        }
    }

    /// One profile row: hover fades in, the active one gets an accent tint and bar.
    fn profile_row(&mut self, ui: &mut Ui, cfg: &Config, i: usize) -> bool {
        let p = &cfg.profiles[i];
        let active = i == cfg.active;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if p.game.is_empty() { 30.0 } else { 42.0 }), Sense::click());
        let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), theme::ANIM_FAST);
        let mut fill = if active { theme::mix(theme::BG, theme::ACCENT, 0.16) } else { theme::mix(theme::BG, theme::RAISED, hover) };
        if resp.is_pointer_button_down_on() {
            fill = theme::press_fill(fill);
        }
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
            // Whole steps keep every screen pixel a sharp block.
            let ppp = ui.ctx().pixels_per_point();
            let zoom = ((box_side * ppp) / tex.resolution()[0] as f32).floor().clamp(1.0, PREVIEW_ZOOM_MAX);
            let px = zoom / ppp;
            let center = rect.center();
            if self.center_guides {
                // Lighter on dark backdrops, darker on the light one.
                let toward = if bg.r() > 128 { Color32::BLACK } else { Color32::WHITE };
                let guide = egui::Stroke::new(1.0, theme::mix(bg, toward, 0.22));
                painter.line_segment([egui::pos2(rect.left(), center.y), egui::pos2(rect.right(), center.y)], guide);
                painter.line_segment([egui::pos2(center.x, rect.top()), egui::pos2(center.x, rect.bottom())], guide);
            }
            // Texture middle pixel's corner sits on the box centre.
            let size = tex.resolution()[0] as f32 * px;
            let img_rect = Rect::from_min_size(center - vec2((tex.resolution()[0] / 2) as f32 * px, (tex.resolution()[0] / 2) as f32 * px), vec2(size, size));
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
    fn crosshair_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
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
                if ui.add(egui::Button::new(theme::icon_text(icon::OPEN, 14.0))).on_hover_text(t("Pick the game's exe", "Exe des Spiels wählen")).clicked()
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
                if ui.add_enabled(c.offset_x != 0 || c.offset_y != 0, egui::Button::new((theme::icon_text(icon::CENTER, 14.0), RichText::new(t("Center", "Zentrieren"))))).clicked() {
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
        ui.label(RichText::new(t(
            "A PNG drawn under the shapes above (max 256x256 px). Turn off lines, dot and circle to use only the image.",
            "Ein PNG unter den Formen oben (max. 256x256 px). Linien, Punkt und Kreis ausschalten, um nur das Bild zu nutzen.",
        )).small().color(theme::TEXT_MUTED));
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
            if ui.add_enabled(!c.image.png.is_empty(), egui::Button::new(theme::icon_text(icon::DELETE, 14.0))).on_hover_text(t("Remove", "Entfernen")).clicked() {
                c.image = ImageLayer::default();
            }
        });
        if !c.image.png.is_empty() {
            ui.horizontal(|ui| {
                ui.label(format!("{}x{} px, {}", c.image.size.0, c.image.size.1, t("scale", "Skalierung")));
                ui.add(egui::Slider::new(&mut c.image.scale, 0.1..=4.0).suffix("x").step_by(0.05));
            });
        }
        });
    }

    fn lenses_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        hint(ui, t(
            "Both lenses sit on the screen center. While this tab is open, their radii are outlined on the screen in the colors next to the titles. With both on, the screen is inverted first and then zoomed, so the inverted area grows by the zoom factor.",
            "Beide Lupen sitzen in der Bildschirmmitte. Solange dieser Tab offen ist, sind ihre Radien auf dem Bildschirm in den Farben neben den Titeln eingezeichnet. Sind beide an, wird erst invertiert und dann gezoomt, die invertierte Fläche wächst also um den Zoomfaktor.",
        ));
        ui.add_space(theme::SP_2);
        // Side by side when both cards get their full width, stacked otherwise.
        const LENS_CARD: f32 = 420.0;
        let side_by_side = ui.available_width() >= 2.0 * LENS_CARD + theme::SP_4;
        let width = if side_by_side { ((ui.available_width() - theme::SP_4) / 2.0).min(520.0) } else { ui.available_width().min(520.0) };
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
                let mut key = lens.key;
                egui::Grid::new((id, "key")).num_columns(3).show(ui, |ui| self.key_button(ui, t("Key", "Taste"), bind, &mut key));
                lens.key = key;
            });
        });
    }

    fn hotkeys_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        hint(ui, t(
            "Hotkeys work everywhere, in games and in this window, and are passed on to the program in front. Combos with Ctrl, Shift and Alt are possible. They pause while you type in a text field here.",
            "Hotkeys wirken überall, in Spielen und in diesem Fenster, und kommen beim Programm im Vordergrund trotzdem an. Kombinationen mit Strg, Shift und Alt sind möglich. Während du hier in ein Textfeld tippst, sind sie aus.",
        ));
        ui.add_space(theme::SP_2);
        let mut h = cfg.hotkeys;
        card_full(ui, |ui| {
            egui::Grid::new("hotkeys").num_columns(3).spacing([theme::SP_3, theme::SP_2]).show(ui, |ui| {
                self.key_button(ui, t("Show / hide crosshair", "Crosshair ein / aus"), Bind::ToggleCrosshair, &mut h.toggle_crosshair);
                self.key_button(ui, t("Next profile", "Nächstes Profil"), Bind::NextProfile, &mut h.next_profile);
                self.key_button(ui, t("Previous profile", "Vorheriges Profil"), Bind::PrevProfile, &mut h.prev_profile);
                self.key_button(ui, t("Open this window", "Dieses Fenster öffnen"), Bind::OpenSettings, &mut h.open_settings);
            });
        });
        cfg.hotkeys = h;
    }

    fn share_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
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
                    let json = serde_json::to_string_pretty(&Crosshair { game: String::new(), ..c.clone() }).expect("crosshair serializes");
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
            ui.label(RichText::new(t("Paste a share code (OCH1:...) or crosshair JSON. It is added as a new profile.", "Share-Code (OCH1:...) oder Crosshair-JSON einfügen. Er wird als neues Profil angelegt.")).color(theme::TEXT_MUTED));
            ui.add(egui::TextEdit::multiline(&mut self.import_text).desired_rows(3).desired_width(f32::INFINITY).hint_text("OCH1:..."));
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
                        Ok(m) if m.len() > 1024 * 1024 => Err(t("File is too large for a crosshair.", "Datei ist zu groß für ein Crosshair.").to_string()),
                        _ => std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| Crosshair::from_share_code(&s)),
                    };
                    self.add_imported(cfg, r);
                }
            });
        });
    }

    /// Delete confirmation: the screen dims and the choice sits in the middle, so a
    /// misclick in the sidebar cannot cost a crosshair someone tuned for hours.
    fn delete_modal(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        if !self.confirm_delete {
            return;
        }
        let name = cfg.crosshair().name.clone();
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
            self.confirm_delete = false;
        }
        if delete && cfg.profiles.len() > 1 {
            cfg.profiles.remove(cfg.active);
            cfg.active = cfg.active.min(cfg.profiles.len() - 1);
            self.confirm_delete = false;
            self.ok(format!("\"{name}\" {}", t("deleted.", "gelöscht.")));
        }
    }

    /// Own window bar: drag to move, double-click to maximize, window buttons at the right.
    fn title_bar(&mut self, ui: &mut Ui, cfg: &Config) {
        let ctx = ui.ctx().clone();
        let bar = ui.interact(ui.max_rect(), Id::unique("titlebar_drag"), Sense::click_and_drag());
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if bar.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if bar.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }
        // Rendered at the exact pixel size it is shown at: scaling a small mark blurs it.
        let side = (LOGO_SIZE * ctx.pixels_per_point()).round() as u32;
        if self.icon.as_ref().is_none_or(|(s, _)| *s != side) {
            let img = egui::ColorImage::from_rgba_unmultiplied([side as usize, side as usize], &crate::icon::mark_rgba(side));
            self.icon = Some((side, ctx.load_texture("app_icon", img, TextureOptions::NEAREST)));
        }
        let icon_tex = self.icon.as_ref().unwrap().1.id();
        ui.horizontal_centered(|ui| {
            ui.add(egui::Image::new((icon_tex, vec2(LOGO_SIZE, LOGO_SIZE))));
            ui.label(RichText::new("OpenCrosshair").family(theme::display_family()).size(theme::SIZE_APP_NAME));
            ui.add_space(theme::SP_2);
            // Active profile chip: which crosshair is on screen right now.
            egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::R_PILL).inner_margin(egui::Margin::symmetric(10, 3)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.0, theme::ACCENT);
                    ui.label(RichText::new(&cfg.crosshair().name).small());
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if window_button(ui, icon::CLOSE, true).on_hover_text(t("Close to tray", "In den Tray schließen")).clicked() {
                    self.close_to_tray();
                }
                let (ic, tip) = if maximized { (icon::RESTORE, t("Restore", "Wiederherstellen")) } else { (icon::MAXIMIZE, t("Maximize", "Maximieren")) };
                if window_button(ui, ic, false).on_hover_text(tip).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
                if window_button(ui, icon::MINIMIZE, false).on_hover_text(t("Minimize", "Minimieren")).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                ui.add_space(theme::SP_2);
                if theme::quiet_button(ui, icon::POWER, theme::TEXT_MUTED, t("Quit", "Beenden"))
                    .on_hover_text(t("Ends OpenCrosshair, overlay included.", "Beendet OpenCrosshair samt Overlay."))
                    .clicked()
                {
                    tray::quit(&self.shared);
                }
            });
        });
    }

    /// Without a native frame the window resizes from a thin band at its edges.
    fn resize_edges(&self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        let r = ctx.content_rect();
        let (w, e, n, s) = (pos.x - r.left() < RESIZE_EDGE, r.right() - pos.x < RESIZE_EDGE, pos.y - r.top() < RESIZE_EDGE, r.bottom() - pos.y < RESIZE_EDGE);
        let (dir, cursor) = match (n, s, w, e) {
            (true, _, true, _) => (ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
            (true, _, _, true) => (ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
            (_, true, true, _) => (ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
            (_, true, _, true) => (ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
            (true, ..) => (ResizeDirection::North, CursorIcon::ResizeNorth),
            (_, true, ..) => (ResizeDirection::South, CursorIcon::ResizeSouth),
            (_, _, true, _) => (ResizeDirection::West, CursorIcon::ResizeWest),
            (_, _, _, true) => (ResizeDirection::East, CursorIcon::ResizeEast),
            _ => return,
        };
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }

    /// Icon + label per page, with an accent pill that slides to the active tab.
    fn tab_bar(&mut self, ui: &mut Ui) {
        let tabs = [
            (Tab::Crosshair, icon::CROSSHAIR, t("Crosshair", "Crosshair")),
            (Tab::Lenses, icon::ZOOM, t("Zoom & Invert", "Zoom & Invertierung")),
            (Tab::Hotkeys, icon::KEYBOARD, t("Hotkeys", "Hotkeys")),
            (Tab::Share, icon::SHARE, t("Share", "Teilen")),
            (Tab::General, icon::SETTINGS, t("General", "Allgemein")),
        ];
        let mut active_rect = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::SP_2;
            for (tab, ic, name) in tabs {
                let on = self.tab == tab;
                // Reserve the plate's slot first, so it paints behind the label.
                let plate = ui.painter().add(egui::Shape::Noop);
                let resp = ui
                    .scope(|ui| {
                        // Inactive tabs muted, hovered and active ones full text colour.
                        let w = &mut ui.visuals_mut().widgets;
                        w.inactive.fg_stroke.color = if on { theme::TEXT } else { theme::TEXT_MUTED };
                        let label = (theme::icon_text(ic, 15.0), RichText::new(name).family(theme::display_family()).size(16.0));
                        ui.add(egui::Button::new(label).frame(false).min_size(vec2(0.0, 32.0)))
                    })
                    .inner;
                let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && !on, theme::ANIM_FAST);
                let mut fill = theme::mix(theme::BG, theme::RAISED, hover);
                if resp.is_pointer_button_down_on() {
                    fill = theme::press_fill(theme::RAISED);
                }
                ui.painter().set(plate, egui::Shape::rect_filled(resp.rect, theme::R_CONTROL, fill));
                if resp.clicked() {
                    self.tab = tab;
                }
                if self.tab == tab {
                    active_rect = Some(resp.rect);
                }
            }
        });
        if let Some(r) = active_rect {
            let ctx = ui.ctx();
            let x = ctx.animate_value_with_time(Id::unique("tab_indicator_x"), r.left(), theme::ANIM_MED);
            let w = ctx.animate_value_with_time(Id::unique("tab_indicator_w"), r.width(), theme::ANIM_MED);
            let pill = Rect::from_min_size(egui::pos2(x, r.bottom() + 3.0), vec2(w, 3.0));
            ui.painter().rect_filled(pill, theme::R_PILL, theme::ACCENT);
        }
    }

    /// Bottom-right message that fades in, stays TOAST_SECONDS and fades out.
    fn toast(&mut self, ctx: &egui::Context) {
        let Some((msg, ok, shown)) = &mut self.toast else { return };
        let now = ctx.input(|i| i.time);
        if shown.is_nan() {
            *shown = now;
        }
        let visible = now - *shown < TOAST_SECONDS;
        let alpha = ctx.animate_bool_with_time_and_easing(Id::unique("toast"), visible, theme::ANIM_MED, egui::emath::easing::cubic_out);
        if !visible && alpha == 0.0 {
            self.toast = None;
            return;
        }
        let (ic, fg, tint) = if *ok { (icon::CHECK, theme::ACCENT, theme::SUCCESS_TINT) } else { (icon::ERROR, theme::DANGER, theme::DANGER_TINT) };
        let msg = msg.clone();
        egui::Area::new(Id::unique("toast_area"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-theme::SP_4, -theme::SP_4 + (1.0 - alpha) * 12.0))
            .interactable(false)
            .show(ctx, |ui| {
                ui.multiply_opacity(alpha);
                egui::Frame::new().fill(tint).corner_radius(theme::R_CARD).shadow(theme::SHADOW_POPUP).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(theme::icon_text(ic, 15.0).color(fg));
                        ui.label(RichText::new(msg).color(fg));
                    });
                });
            });
        ctx.request_repaint();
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

/// Title bar button: icon only, 46 x 40, hover fades to RAISED (close: DANGER_FILL).
fn window_button(ui: &mut Ui, ic: char, close: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(46.0, TITLE_BAR_HEIGHT), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), theme::ANIM_FAST);
    let target = if close { theme::DANGER_FILL } else { theme::RAISED };
    let mut fill = theme::mix(theme::BG, target, hover);
    if resp.is_pointer_button_down_on() {
        fill = theme::press_fill(target);
    }
    if hover > 0.0 {
        ui.painter().rect_filled(rect, 0, fill);
    }
    let fg = if close { theme::mix(theme::TEXT_MUTED, Color32::WHITE, hover) } else { theme::mix(theme::TEXT_MUTED, theme::TEXT, hover) };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, ic, egui::FontId::new(10.0, theme::icon_family()), fg);
    resp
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
        ui.spacing_mut().slider_width = 70.0;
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
        ui.label(theme::icon_text(ic, 14.0).color(theme::TEXT_MUTED));
        ui.label(text);
    });
}

fn lens_title(ui: &mut Ui, ic: char, text: &str, color: [u8; 4]) {
    ui.horizontal(|ui| {
        ui.label(theme::icon_text(ic, 16.0));
        ui.label(theme::section_title(text));
        // Same colour as the ring this lens draws on the screen while the tab is open.
        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 5.0, rgba32(color));
    });
    ui.add_space(theme::SP_1);
}

fn lines_editor(ui: &mut Ui, c: &mut Crosshair) {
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
}

fn dot_and_ring_editor(ui: &mut Ui, c: &mut Crosshair) {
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
    egui::Grid::new(id).num_columns(2).spacing([theme::SP_3, theme::SP_2]).show(ui, |ui| {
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
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.close_to_tray();
        }

        let before = self.shared.lock().cfg.clone();
        let mut cfg = before.clone();
        self.poll_binding(&mut cfg, ctx.input(|i| i.viewport().focused.unwrap_or(true)));

        self.resize_edges(&ctx);
        egui::Panel::top("titlebar")
            .exact_size(TITLE_BAR_HEIGHT)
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
        self.shared.lock().save_if_changed();
    }
}
