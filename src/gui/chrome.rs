//! Window chrome: own title bar, resize edges, tab bar and toast.

use super::{App, Tab, set_key};
use crate::config::{Config, Crosshair};
use crate::input;
use crate::i18n::t;
use crate::theme::{self, icon};
use crate::tray;
use eframe::egui::{self, Align2, Color32, CursorIcon, Id, Rect, ResizeDirection, RichText, Sense, TextureOptions, Ui, ViewportCommand, vec2};
use std::time::Duration;

const TOAST_DURATION: Duration = Duration::from_secs(4);
/// Unanswered this long, the clash notice keeps both, its default, and goes.
const CLASH_DURATION: Duration = Duration::from_secs(12);
pub(super) const TITLE_BAR_HEIGHT: f32 = 40.0;
const RESIZE_EDGE: f32 = 5.0;
const LOGO_SIZE: f32 = 20.0;

impl App {
    /// Own window bar: drag to move, double-click to maximize, undo and redo after the
    /// profile chip, window buttons at the right.
    pub(super) fn title_bar(&mut self, ui: &mut Ui, cfg: &mut Config) {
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
        if self.logo.as_ref().is_none_or(|(s, _)| *s != side) {
            let img = egui::ColorImage::from_rgba_unmultiplied([side as usize, side as usize], &crate::icon::mark_rgba(side));
            self.logo = Some((side, ctx.load_texture("app_icon", img, TextureOptions::NEAREST)));
        }
        let logo = self.logo.as_ref().unwrap().1.id();
        ui.horizontal_centered(|ui| {
            ui.add(egui::Image::new((logo, vec2(LOGO_SIZE, LOGO_SIZE))));
            ui.label(RichText::new("OpenCrosshair").family(theme::display_family()).size(theme::SIZE_APP_NAME));
            ui.add_space(theme::SP_2);
            // Active profile chip: which crosshair is on screen right now, gray with the reason
            // while it is hidden by its key or waits for a game.
            let note = self.shared.lock().hidden_note();
            egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::R_PILL).inner_margin(egui::Margin::symmetric(10, 3)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.0, if note.is_some() { theme::TEXT_MUTED } else { theme::ACCENT });
                    match &note {
                        Some(note) => ui.label(RichText::new(format!("{}, {note}", cfg.crosshair().name)).small().color(theme::TEXT_MUTED)),
                        None => ui.label(RichText::new(&cfg.crosshair().name).small()),
                    };
                });
            });
            ui.add_space(theme::SP_2);
            let undo = ui.add_enabled_ui(self.history.can_undo(), |ui| theme::icon_only_button(ui, icon::UNDO, t("Undo (Ctrl+Z)", "Rückgängig (Strg+Z)"))).inner;
            if undo.clicked() {
                self.undo(cfg);
            }
            let redo_tip = t("Redo (Ctrl+Y or Ctrl+Shift+Z)", "Wiederholen (Strg+Y oder Strg+Umschalt+Z)");
            let redo = ui.add_enabled_ui(self.history.can_redo(), |ui| theme::icon_only_button(ui, icon::REDO, redo_tip)).inner;
            if redo.clicked() {
                self.redo(cfg);
            }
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
    pub(super) fn resize_edges(&self, ctx: &egui::Context) {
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
    pub(super) fn tab_bar(&mut self, ui: &mut Ui) {
        let tabs = [
            (Tab::Crosshair, icon::CROSSHAIR, t("Crosshair", "Crosshair")),
            (Tab::Lenses, icon::ZOOM, t("Lenses", "Lupen")),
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
                let (fill, _) = theme::interaction_fill(ui, &resp, theme::BG, theme::RAISED, !on);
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

    /// Bottom-right message that fades in, stays TOAST_DURATION and fades out.
    pub(super) fn toast(&mut self, ctx: &egui::Context) {
        let Some((msg, ok, raised)) = &self.toast else { return };
        let visible = raised.elapsed() < TOAST_DURATION;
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

    /// Above the tabs after a start on the defaults because the config could not be read:
    /// names the copy kept of it, with "Open folder", "Restore" (read it again, as one
    /// undoable edit) and a close button. A failed restore says why here.
    pub(super) fn broken_banner(&mut self, ui: &mut Ui, cfg: &mut Config) {
        let Some((copy, error)) = &self.broken else { return };
        let (copy, error) = (copy.clone(), error.clone());
        let (mut open, mut restore) = (false, false);
        let close = banner(ui, t("The settings could not be read", "Die Einstellungen ließen sich nicht lesen"), |ui| {
            let name = copy.file_name().unwrap_or_default().to_string_lossy();
            ui.label(format!(
                "{} {name}.",
                t("OpenCrosshair started from the defaults. A copy of the old file is kept as", "OpenCrosshair hat mit dem Standard begonnen. Eine Kopie der alten Datei ist gespeichert als"),
            ));
            if let Some(e) = &error {
                ui.colored_label(theme::DANGER, format!("{} {e}", t("It still cannot be read:", "Sie lässt sich weiterhin nicht lesen:")));
            }
            ui.horizontal(|ui| {
                restore = theme::primary_button(ui, icon::UNDO, t("Restore", "Wiederherstellen")).on_hover_text(t("Replaces the current settings with the copy. Ctrl+Z goes back.", "Ersetzt die aktuellen Einstellungen durch die Kopie. Strg+Z geht zurück.")).clicked();
                open = theme::icon_button(ui, icon::FOLDER, t("Open folder", "Ordner öffnen")).clicked();
            });
        });
        if open {
            let _ = std::process::Command::new("explorer").arg("/select,").arg(&copy).spawn();
        }
        if restore {
            match Config::read_file(&copy) {
                Ok(c) => {
                    *cfg = c;
                    self.broken = None;
                    self.ok(t("Settings restored from the copy.", "Einstellungen aus der Kopie wiederhergestellt."));
                }
                Err(e) => self.broken = Some((copy, Some(e))),
            }
        } else if close {
            self.broken = None;
        }
    }

    /// Above the tabs once a program was found the overlay may fail over (see
    /// `system::Trouble`), until closed. Told once per program, also in the tray.
    pub(super) fn hint_banner(&mut self, ui: &mut Ui) {
        let Some((exe, trouble)) = &self.hint else { return };
        let advice = trouble.advice(exe);
        if banner(ui, t("The crosshair may not work over a program", "Das Crosshair wirkt womöglich nicht über einem Programm"), |ui| {
            ui.label(advice);
        }) {
            self.hint = None;
        }
    }

    /// Right after binding a key another action uses too: a note where the toast shows,
    /// with "Keep both" (the default, as if never answered), "Swap" (the others get this
    /// action's previous key) and "Clear other". Goes once the key is no longer shared,
    /// unanswered after CLASH_DURATION, or when profiles were added, removed or moved since
    /// the last frame: its profile indices could name other profiles then.
    pub(super) fn clash_notice(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let Some((bind, previous, raised)) = self.clash else { return };
        let others = bind.sharing(&cfg.binds());
        if others.is_empty() || self.binding.is_some() || raised.elapsed() >= CLASH_DURATION || profiles_rearranged(&self.seen.profiles, &cfg.profiles) {
            self.clash = None;
            return;
        }
        let key = input::hotkey_name(cfg.hotkey_mut(bind));
        let (mut keep, mut swap, mut clear) = (false, false, false);
        egui::Area::new(Id::unique("clash_area")).anchor(Align2::RIGHT_BOTTOM, vec2(-theme::SP_4, -theme::SP_4)).show(ctx, |ui| {
            egui::Frame::new().fill(theme::RAISED).corner_radius(theme::R_CARD).shadow(theme::SHADOW_POPUP).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_max_width(420.0);
                ui.horizontal(|ui| {
                    ui.label(theme::icon_text(icon::KEYBOARD, 15.0).color(theme::WARNING));
                    ui.label(format!("{key} {} {}.", t("also does:", "macht auch:"), self.bind_names(&others)));
                });
                ui.add_space(theme::SP_1);
                ui.horizontal(|ui| {
                    keep = theme::primary_button(ui, icon::CHECK, t("Keep both", "Beide behalten")).clicked();
                    let to = input::hotkey_name(&previous);
                    // With no previous key a swap would only clear the others.
                    swap = ui.add_enabled_ui(previous.key != 0, |ui| theme::icon_button(ui, icon::REDO, t("Swap", "Tauschen")))
                        .inner
                        .on_hover_text(format!("{} {to}", t("The others get the previous key:", "Die anderen bekommen die vorige Taste:")))
                        .clicked();
                    clear = theme::icon_button(ui, icon::DELETE, t("Clear other", "Andere entfernen")).clicked();
                });
            });
        });
        for b in others {
            if swap {
                set_key(cfg, b, previous);
            } else if clear {
                set_key(cfg, b, Default::default());
            }
        }
        if keep || swap || clear {
            self.clash = None;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

/// A `RAISED` notice above the tabs: a `WARNING` icon, `title` and a close button, then
/// `body`. True when closed.
fn banner(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) -> bool {
    let mut close = false;
    egui::Frame::new().fill(theme::RAISED).corner_radius(theme::R_CARD).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(theme::icon_text(icon::ERROR, 15.0).color(theme::WARNING));
            ui.label(theme::section_title(title));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = theme::icon_only_button(ui, icon::CLOSE, t("Dismiss", "Ausblenden")).clicked();
            });
        });
        body(ui);
    });
    ui.add_space(theme::SP_2);
    close
}

/// Whether profiles were added, removed or reordered from `was` to `now`. Editing one
/// profile changes one entry; a move changes two.
fn profiles_rearranged(was: &[Crosshair], now: &[Crosshair]) -> bool {
    was.len() != now.len() || was.iter().zip(now).filter(|(a, b)| a != b).count() > 1
}

/// Title bar button: icon only, 46 x 40, hover fades to RAISED (close: DANGER_FILL).
fn window_button(ui: &mut Ui, ic: char, close: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(46.0, TITLE_BAR_HEIGHT), Sense::click());
    let target = if close { theme::DANGER_FILL } else { theme::RAISED };
    let (fill, hover) = theme::interaction_fill(ui, &resp, theme::BG, target, true);
    if fill != theme::BG {
        ui.painter().rect_filled(rect, 0, fill);
    }
    let fg = if close { theme::mix(theme::TEXT_MUTED, Color32::WHITE, hover) } else { theme::mix(theme::TEXT_MUTED, theme::TEXT, hover) };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, ic, egui::FontId::new(10.0, theme::icon_family()), fg);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_adding_or_removing_profiles_counts_as_rearranged_but_one_edit_does_not() {
        let named = |n: &str| Crosshair { name: n.into(), ..Crosshair::default() };
        let was = vec![named("A"), named("B"), named("C")];
        let mut edited = was.clone();
        edited[1].lines.length.edit(|v| *v += 1);
        assert!(!profiles_rearranged(&was, &edited));
        assert!(!profiles_rearranged(&was, &was));
        let mut moved = was.clone();
        moved.swap(0, 1);
        assert!(profiles_rearranged(&was, &moved));
        assert!(profiles_rearranged(&was, &was[..2]));
        let mut added = was.clone();
        added.push(named("D"));
        assert!(profiles_rearranged(&was, &added));
    }
}
