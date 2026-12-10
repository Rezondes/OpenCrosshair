//! Crosshair page: the parts panel, the preview stage and the setup cards.

use super::{App, card_full, fold_card, reset_button, slider, title_row};
use crate::config::{self, Bind, Config, Crosshair, DotShape, Hotkeys, ImageLayer, KeyMode, Outline, Rgba};
use crate::i18n::t;
use crate::{input, render};
use crate::theme::{self, icon};
use eframe::egui::{self, Color32, CursorIcon, Id, Rect, RichText, Sense, TextureOptions, Ui, vec2};
use std::time::{Duration, Instant};

/// Largest preview magnification; smaller boxes step down so the whole crosshair fits.
const PREVIEW_ZOOM_MAX: u32 = 8;
/// Width bounds of the parts panel and of the setup column.
const PANEL_MIN: f32 = 340.0;
const PANEL_MAX: f32 = 400.0;
/// The stage's least width once the setup cards get a column of their own.
const STAGE_MIN: f32 = 360.0;
/// Preview box bounds.
const PREVIEW_MIN: f32 = 200.0;
const PREVIEW_MAX: f32 = 720.0;

/// A part of the crosshair, as the segments of the parts panel name them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Part {
    Lines,
    Dot,
    Circle,
    Image,
    Layers,
}

/// Column widths of the page. `setup` is 0 when the setup cards sit on top of the parts
/// panel instead of in a column of their own.
#[derive(Debug, PartialEq)]
struct Zones {
    parts: f32,
    stage: f32,
    setup: f32,
}

/// The columns for a content width `w`: from two panels and the least stage on, three
/// columns, the panels growing once the stage holds the largest box; below that two.
fn zones(w: f32, h: f32) -> Zones {
    let gaps = 2.0 * theme::SP_4;
    let two = Zones { parts: PANEL_MIN, stage: w - PANEL_MIN - theme::SP_4, setup: 0.0 };
    if w < 2.0 * PANEL_MIN + STAGE_MIN + gaps {
        return two;
    }
    let side = ((w - gaps - PREVIEW_MAX - 2.0 * theme::SP_3) / 2.0).clamp(PANEL_MIN, PANEL_MAX);
    let three = Zones { parts: side, stage: w - 2.0 * side - gaps, setup: side };
    // The setup column only gets its own room when the preview does not shrink for it.
    let below = TOOLBAR_GUESS;
    if box_side(three.stage, h, below) < box_side(two.stage, h, below) { two } else { three }
}

/// Toolbar row plus its gap, for comparing layouts before the toolbar was measured.
const TOOLBAR_GUESS: f32 = 36.0;

/// The preview box's side in a stage card of `width` x `height`, with `below` the room
/// under the box (toolbar and the gap to it).
fn box_side(width: f32, height: f32, below: f32) -> f32 {
    let pad = 2.0 * theme::SP_3;
    (width - pad).min(height - below - pad).clamp(PREVIEW_MIN, PREVIEW_MAX)
}

/// The preview's magnification in a box `box_px` screen pixels wide, for a texture `side`
/// pixels wide: `manual` when set, else the largest whole step at which all of it fits;
/// and whether it is cut off.
fn preview_zoom(box_px: f32, side: u32, manual: Option<u32>) -> (u32, bool) {
    let fit = (box_px / side as f32).floor() as u32;
    let zoom = manual.unwrap_or(fit).clamp(1, PREVIEW_ZOOM_MAX);
    (zoom, zoom > fit)
}

/// The topmost part `c` draws `dx`, `dy` pixels from its middle pixel `t_ms` into its
/// animations, and for a layer its index. Each part is drawn alone, in the order they lie
/// (layers from the last, dot, lines, circle, image); a 3 x 3 neighbourhood counts, so a
/// thin line is easy to hit. Offsets do not count, as in the preview.
fn part_at(c: &Crosshair, t_ms: u64, dx: i32, dy: i32) -> Option<(Part, usize)> {
    let mut none = Crosshair { offset_x: 0, offset_y: 0, opacity: 1.0, image: ImageLayer::default(), layers: Default::default(), ..c.clone() };
    (none.lines.enabled, none.dot.enabled, none.ring.enabled) = (false, false, false);
    let hit = |alone: Crosshair| {
        let pm = render::crosshair_at(&alone, t_ms);
        let m = (pm.width() / 2) as i32;
        (-1..=1).any(|j| (-1..=1).any(|i| u32::try_from(m + dx + i).ok().zip(u32::try_from(m + dy + j).ok()).and_then(|(x, y)| pm.pixel(x, y)).is_some_and(|p| p.alpha() > 0)))
    };
    let layer = (0..c.layers.len()).rev().filter(|&i| c.layers[i].visible).find(|&i| hit(Crosshair { layers: vec![c.layers[i].clone()].into(), ..none.clone() }));
    if let Some(i) = layer {
        return Some((Part::Layers, i));
    }
    let parts = [
        (Part::Dot, c.dot.enabled, Crosshair { dot: c.dot, ..none.clone() }),
        (Part::Lines, c.lines.enabled, Crosshair { lines: c.lines, ..none.clone() }),
        (Part::Circle, c.ring.enabled, Crosshair { ring: c.ring, ..none.clone() }),
        (Part::Image, !c.image.png.is_empty(), Crosshair { image: c.image.clone(), ..none.clone() }),
    ];
    parts.into_iter().find(|(_, on, alone)| *on && hit(alone.clone())).map(|(part, ..)| (part, 0))
}

impl App {
    /// Renders the preview texture of `c` anew when it or its animation time changed.
    fn update_preview(&mut self, ctx: &egui::Context, c: &Crosshair) {
        // Layer animations play here as on the overlay, at the pace of `animation_gap`;
        // an edit shows at once.
        let at_ms = if c.animated() { self.anim_ms() } else { 0 };
        if c.animated() && self.anim_since.is_some() {
            ctx.request_repaint_after(render::ANIMATION_FRAME);
        }
        let due_in = self.preview_due.map_or(Duration::ZERO, |d| d.saturating_duration_since(Instant::now()));
        let (same, same_time) = self.preview.as_ref().map_or((false, false), |(p, at, _)| (p == c, *at == at_ms));
        if same && !same_time && !due_in.is_zero() {
            // Paced: this time shows once it is due, also when paused after a scrub.
            ctx.request_repaint_after(due_in);
        } else if !(same && same_time) {
            let started = Instant::now();
            let pm = render::crosshair_at(&Crosshair { offset_x: 0, offset_y: 0, ..c.clone() }, at_ms);
            self.preview_due = Some(Instant::now() + render::animation_gap(started.elapsed()));
            let side = pm.width() as usize;
            // Real alpha, so the backdrop and centre guides show through; nearest keeps pixels sharp.
            let img = egui::ColorImage::from_rgba_premultiplied([side, side], pm.data());
            let tex = ctx.load_texture("preview", img, TextureOptions::NEAREST);
            self.preview = Some((c.clone(), at_ms, tex));
        }
    }

    /// The stage: the crosshair on a backdrop in a square box as large as the column allows,
    /// the backdrop and guide toggles, play or pause and the magnification under it. The
    /// mouse wheel over the box zooms in whole steps; a double-click goes back to auto. It
    /// never scrolls.
    fn stage(&mut self, ui: &mut Ui, c: &Crosshair) {
        self.update_preview(ui.ctx(), c);
        let tex = self.preview.as_ref().expect("just rendered").2.clone();
        // Under the box: the toolbar as tall as it was last frame (it wraps when narrow).
        let toolbar_id = Id::unique("stage_toolbar");
        let toolbar = ui.data(|d| d.get_temp::<f32>(toolbar_id)).unwrap_or(ui.spacing().interact_size.y);
        let below = toolbar + ui.spacing().item_spacing.y;
        // A gap to the window's bottom edge, as between cards.
        let height = ui.available_height() - theme::SP_3;
        let box_side = box_side(ui.available_width(), height, below);
        // Width-bound, the card sits in the middle of the height.
        let card = box_side + below + 2.0 * theme::SP_3;
        if height > card {
            ui.add_space((height - card) / 2.0);
        }
        let inner = ui.available_width() - 2.0 * theme::SP_3;
        theme::card().show(ui, |ui| {
            ui.set_width(inner);
            let (rect, resp) = ui.vertical_centered(|ui| ui.allocate_exact_size(vec2(box_side, box_side), Sense::click())).inner;
            // Texture side in pixels; odd, its middle pixel is the screen centre.
            let side = tex.resolution()[0] as u32;
            let ppp = ui.ctx().pixels_per_point();
            if resp.hovered() {
                let wheel_id = Id::unique("preview_wheel");
                // Touchpads report points: about one notch per 40.
                let notches = ui.data(|d| d.get_temp::<f32>(wheel_id)).unwrap_or(0.0)
                    + ui.input(|i| {
                        i.events
                            .iter()
                            .map(|e| match e {
                                egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } => delta.y / 40.0,
                                egui::Event::MouseWheel { delta, .. } => delta.y,
                                _ => 0.0,
                            })
                            .sum::<f32>()
                    });
                let steps = notches.trunc();
                ui.data_mut(|d| d.insert_temp(wheel_id, notches - steps));
                if steps != 0.0 {
                    let now = preview_zoom(box_side * ppp, side, self.preview_zoom).0;
                    self.preview_zoom = Some((now as i32 + steps as i32).clamp(1, PREVIEW_ZOOM_MAX as i32) as u32);
                }
            }
            if resp.double_clicked() {
                self.preview_zoom = None;
            }
            let (zoom, cropped) = preview_zoom(box_side * ppp, side, self.preview_zoom);
            // A click picks the part under the pointer, mapped to a pixel of the texture.
            if resp.clicked()
                && let Some(pos) = resp.interact_pointer_pos()
                && let Some((shown, at_ms, _)) = &self.preview
            {
                let px = zoom as f32 / ppp;
                let pixel = |p: f32, middle: f32| ((p - middle) / px).floor() as i32;
                if let Some((part, layer)) = part_at(shown, *at_ms, pixel(pos.x, rect.center().x), pixel(pos.y, rect.center().y)) {
                    self.part = part;
                    if part == Part::Layers {
                        self.layer = layer;
                    }
                }
            }
            resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(t("Preview. Click a part to edit it.", "Vorschau. Ein Teil anklicken, um es zu bearbeiten."));
            let bg = theme::PREVIEW_BGS[self.preview_bg];
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(rect, theme::R_CONTROL, bg);
            // Scope glass: faint centre guides through the true centre (a pixel corner).
            let center = rect.center();
            if self.center_guides {
                // Lighter on dark backdrops, darker on the light one.
                let toward = if bg.r() > 128 { Color32::BLACK } else { Color32::WHITE };
                let guide = egui::Stroke::new(1.0, theme::mix(bg, toward, 0.22));
                painter.line_segment([egui::pos2(rect.left(), center.y), egui::pos2(rect.right(), center.y)], guide);
                painter.line_segment([egui::pos2(center.x, rect.top()), egui::pos2(center.x, rect.bottom())], guide);
            }
            // Whole steps keep every screen pixel a sharp block. The middle pixel's top-left
            // corner sits on the box centre.
            let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            let image_at = |center: egui::Pos2, px: f32| {
                let before_middle = (side / 2) as f32 * px;
                Rect::from_min_size(center - vec2(before_middle, before_middle), vec2(side as f32 * px, side as f32 * px))
            };
            painter.image(tex.id(), image_at(center, zoom as f32 / ppp), uv, Color32::WHITE);
            if zoom > 1 {
                // The crosshair at its true size, one pixel on one screen pixel, in a plate
                // at the bottom left; a big one shows its middle.
                let label = painter.layout_no_wrap("1:1".into(), egui::FontId::proportional(theme::SIZE_SMALL), theme::TEXT_MUTED);
                let shown = (side as f32 / ppp).min((box_side / 4.0).floor());
                let size = vec2(3.0 * theme::SP_1 + label.size().x + shown, 2.0 * theme::SP_1 + shown.max(label.size().y));
                let plate = Rect::from_min_size(egui::pos2(rect.left() + theme::SP_2, rect.bottom() - theme::SP_2 - size.y), size);
                painter.rect_filled(plate, theme::R_CONTROL, theme::RAISED);
                painter.galley(egui::pos2(plate.left() + theme::SP_1, plate.center().y - label.size().y / 2.0), label, theme::TEXT_MUTED);
                let area = Rect::from_center_size(egui::pos2(plate.right() - theme::SP_1 - shown / 2.0, plate.center().y), vec2(shown, shown));
                painter.rect_filled(area, 0, bg);
                // On a whole screen pixel, so every pixel stays one.
                let middle = (area.center().to_vec2() * ppp).round() / ppp;
                painter.with_clip_rect(area).image(tex.id(), image_at(middle.to_pos2(), 1.0 / ppp), uv, Color32::WHITE);
                ui.interact(plate, Id::unique("preview_true_size"), Sense::hover()).on_hover_text(t("True size", "Echte Größe"));
            }
            let readout = match (cropped, self.preview_zoom) {
                (true, _) => format!("{zoom}x \u{b7} {}", t("cropped", "beschnitten")),
                (false, None) => format!("{zoom}x \u{b7} auto"),
                (false, Some(_)) => format!("{zoom}x"),
            };
            let (animated, playing) = (c.animated(), self.anim_since.is_some());
            let (bg_choice, guides) = (&mut self.preview_bg, &mut self.center_guides);
            let toolbar_row = ui.scope(|ui| {
                egui::Sides::new()
                    .shrink_left()
                    .show(
                        ui,
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for (i, name) in [t("Dark", "Dunkel"), t("Gray", "Grau"), t("Light", "Hell")].into_iter().enumerate() {
                                    ui.selectable_value(bg_choice, i, name);
                                }
                                ui.add_space(theme::SP_2);
                                ui.checkbox(guides, t("Centre lines", "Mittellinien"));
                            });
                        },
                        |ui| {
                            let tip = t(
                                "The mouse wheel over the preview zooms; a click here or a double-click on the preview goes back to auto.",
                                "Das Mausrad über der Vorschau zoomt; ein Klick hier oder ein Doppelklick auf die Vorschau stellt wieder auf automatisch.",
                            );
                            let auto = ui.add(egui::Label::new(RichText::new(readout).small().color(theme::TEXT_MUTED)).sense(Sense::click())).on_hover_text(tip).clicked();
                            let (glyph, tip) = if playing { (icon::PAUSE, t("Pause", "Anhalten")) } else { (icon::PLAY, t("Play", "Abspielen")) };
                            let play = animated && theme::icon_only_button(ui, glyph, tip).clicked();
                            (auto, play)
                        },
                    )
                    .1
            });
            let (auto, play) = toolbar_row.inner;
            if auto {
                self.preview_zoom = None;
            }
            if play {
                self.play_or_pause();
            }
            let height = toolbar_row.response.rect.height();
            if (height - toolbar).abs() > 0.5 {
                ui.data_mut(|d| d.insert_temp(toolbar_id, height));
                ui.ctx().request_discard("stage toolbar height");
            }
        });
    }

    /// Two columns below three panels' room: the parts panel with the setup cards on top,
    /// and the stage. Wider, the setup cards get their own column right of the stage.
    pub(super) fn crosshair_tab(&mut self, ui: &mut Ui, cfg: &mut Config) {
        let active = cfg.active;
        let keys = cfg.hotkeys;
        let z = zones(ui.available_width(), ui.available_height() - theme::SP_3);
        // add_space comes on top of the item spacing; the zones count SP_4 per gap.
        let gap = theme::SP_4 - ui.spacing().item_spacing.x;
        let c = &mut cfg.profiles[active];
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(z.parts);
                column_scroll(ui, "parts", |ui| {
                    if z.setup == 0.0 {
                        self.setup_cards(ui, c, &keys, active, true);
                    }
                    self.parts_panel(ui, c, &keys);
                });
            });
            ui.add_space(gap);
            ui.vertical(|ui| {
                ui.set_width(z.stage);
                self.stage(ui, c);
            });
            if z.setup > 0.0 {
                ui.add_space(gap);
                ui.vertical(|ui| {
                    ui.set_width(z.setup);
                    column_scroll(ui, "setup", |ui| self.setup_cards(ui, c, &keys, active, false));
                });
            }
        });
    }

    /// The segments, then the selected part's settings in the same card; for layers, the
    /// selected layer's cards follow.
    fn parts_panel(&mut self, ui: &mut Ui, c: &mut Crosshair, keys: &Hotkeys) {
        card_full(ui, |ui| {
            self.part_tabs(ui, c);
            ui.add_space(theme::SP_1);
            match self.part {
                Part::Lines => lines_editor(ui, c, keys),
                Part::Dot => dot_editor(ui, c),
                Part::Circle => ring_editor(ui, c),
                Part::Image => self.image_editor(ui, c),
                Part::Layers => self.layers_list(ui, c),
            }
        });
        if self.part == Part::Layers {
            self.layer_cards(ui, c);
        }
    }

    /// One segment per part, a dot before each lit while the part is drawn; layers show
    /// their count instead.
    fn part_tabs(&mut self, ui: &mut Ui, c: &Crosshair) {
        let on_off = |on: bool| if on { t("on", "an") } else { t("off", "aus") };
        let layers = format!("{} {}", t("Layers", "Ebenen"), c.layers.len());
        let parts = [
            (Part::Lines, t("Lines", "Linien").to_string(), Some(c.lines.visible())),
            (Part::Dot, t("Dot", "Punkt").to_string(), Some(c.dot.enabled)),
            (Part::Circle, t("Circle", "Kreis").to_string(), Some(c.ring.enabled)),
            (Part::Image, t("Image", "Bild").to_string(), Some(!c.image.png.is_empty())),
            (Part::Layers, layers, None),
        ];
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(theme::SP_1, theme::SP_1);
            for (part, name, lit) in parts {
                let tip = match lit {
                    Some(on) => format!("{name}: {}", on_off(on)),
                    None => name.clone(),
                };
                if segment(ui, &name, lit, self.part == part).on_hover_text(tip).clicked() {
                    self.part = part;
                }
            }
        });
    }

    /// "Size and position" and "Profile". `fold`: on top of the parts panel, as cards that
    /// fold, the profile first and folded; otherwise in their own column, open.
    fn setup_cards(&mut self, ui: &mut Ui, c: &mut Crosshair, keys: &Hotkeys, i: usize, fold: bool) {
        if fold {
            self.profile_card(ui, c, keys, i, true);
        }
        size_card(ui, c, fold);
        if !fold {
            self.profile_card(ui, c, keys, i, false);
        }
    }

    fn image_editor(&mut self, ui: &mut Ui, c: &mut Crosshair) {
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
    }
}

/// A column's own vertical scroll area, with a lane for the scroll bar so it never sits on
/// a card edge.
fn column_scroll(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, true]).show(ui, |ui| {
        ui.set_max_width(ui.available_width() - theme::SP_3);
        add(ui);
        ui.add_space(theme::SP_4);
    });
}

/// One segment of a segmented control: a `lit` dot (filled ACCENT while on, a CONTROL ring
/// while off; none without), then the name. Space and Enter press it like a click.
fn segment(ui: &mut Ui, name: &str, lit: Option<bool>, selected: bool) -> egui::Response {
    const DOT: f32 = 6.0;
    let color = if selected || lit != Some(false) { theme::TEXT } else { theme::TEXT_MUTED };
    let galley = ui.painter().layout_no_wrap(name.to_string(), egui::FontId::proportional(theme::SIZE_BODY), color);
    let dot = if lit.is_some() { DOT + theme::SP_2 } else { 0.0 };
    let size = vec2(theme::SP_3 + dot + galley.size().x + theme::SP_3, ui.spacing().interact_size.y);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let (fill, _) = if selected {
        let tint = theme::mix(theme::SURFACE, theme::ACCENT, 0.16);
        theme::interaction_fill(ui, &resp, tint, tint, false)
    } else {
        theme::interaction_fill(ui, &resp, theme::RAISED, theme::hover_fill(theme::RAISED), true)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, theme::R_CONTROL, fill);
    if resp.has_focus() {
        painter.rect_stroke(rect, theme::R_CONTROL, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
    }
    let mut x = rect.left() + theme::SP_3;
    if let Some(on) = lit {
        let c = egui::pos2(x + DOT / 2.0, rect.center().y);
        if on {
            painter.circle_filled(c, DOT / 2.0, theme::ACCENT);
        } else {
            painter.circle_stroke(c, DOT / 2.0 - 0.75, egui::Stroke::new(1.5, theme::CONTROL));
        }
        x += dot;
    }
    painter.galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, color);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, name));
    resp.on_hover_cursor(CursorIcon::PointingHand)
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

fn dot_editor(ui: &mut Ui, c: &mut Crosshair) {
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
}

fn ring_editor(ui: &mut Ui, c: &mut Crosshair) {
    let default = Crosshair::default();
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

/// A part's settings, switched by the checkbox in their title, with a reset button (see
/// [`reset_button`]); true when that was clicked, `changed` enables it. While off, one
/// line says how to edit them.
fn section(ui: &mut Ui, id: &str, title: &str, enabled: &mut bool, changed: bool, body: impl FnOnce(&mut Ui)) -> bool {
    let reset = title_row(ui, |ui| {
        ui.checkbox(enabled, theme::section_title(title));
        reset_button(ui, changed)
    });
    ui.add_space(theme::SP_1);
    if *enabled {
        form_grid(id).show(ui, body);
    } else {
        ui.label(RichText::new(t("Off. Turn on to edit.", "Aus. Zum Bearbeiten einschalten.")).color(theme::TEXT_MUTED));
    }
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
    /// The profile card; folded, its title row sums it up: name, games and key.
    fn profile_card(&mut self, ui: &mut Ui, c: &mut Crosshair, keys: &Hotkeys, i: usize, fold: bool) {
        let name = if c.name.trim().is_empty() { t("(unnamed)", "(ohne Namen)").to_string() } else { c.name.clone() };
        let key = (c.hotkey.key != 0).then(|| input::hotkey_name(&c.hotkey));
        let summary = [Some(name), super::profiles::games_summary(&c.games), key].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
        let header = |ui: &mut Ui, open: bool| {
            if !open {
                ui.add(egui::Label::new(RichText::new(summary).color(theme::TEXT_MUTED)).truncate());
            }
        };
        fold_card(ui, Id::unique("setup_profile"), t("Profile", "Profil"), fold.then_some(false), header, |ui| self.profile_form(ui, c, keys, i));
    }

    fn profile_form(&mut self, ui: &mut Ui, c: &mut Crosshair, keys: &Hotkeys, i: usize) {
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
            ui.label(t("Cycling", "Durchlauf"));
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

/// Scale, rotation and offset, with a reset in the title row; `fold`: a card that folds.
fn size_card(ui: &mut Ui, c: &mut Crosshair, fold: bool) {
    let d = Crosshair::default();
    let changed = (c.scale, c.rotation, c.offset_x, c.offset_y) != (d.scale, d.rotation, d.offset_x, d.offset_y);
    let header = |ui: &mut Ui, _| reset_button(ui, changed);
    if fold_card(ui, Id::unique("setup_size"), t("Size and position", "Größe und Position"), fold.then_some(true), header, |ui| size_form(ui, c)) {
        (c.scale, c.rotation, c.offset_x, c.offset_y) = (d.scale, d.rotation, d.offset_x, d.offset_y);
    }
}

fn size_form(ui: &mut Ui, c: &mut Crosshair) {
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
            if ui.add_enabled_ui(c.offset_x != 0 || c.offset_y != 0, |ui| theme::icon_only_button(ui, icon::CENTER, t("Center", "Zentrieren"))).inner.clicked() {
                (c.offset_x, c.offset_y) = (0, 0);
            }
        });
        ui.end_row();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_pages_put_the_setup_on_the_parts_and_wide_ones_give_it_a_column() {
        // An 860 px window: two columns, the stage takes what the parts panel leaves.
        assert_eq!(zones(602.0, 2000.0), Zones { parts: 340.0, stage: 242.0, setup: 0.0 });
        assert_eq!(zones(1079.0, 300.0).setup, 0.0);
        // From two panels and the least stage on, three columns, if the box keeps its size:
        // a short page binds the box by its height either way.
        assert_eq!(zones(1080.0, 300.0), Zones { parts: 340.0, stage: 360.0, setup: 340.0 });
        // A tall page would shrink the box for the setup column: two columns stay.
        assert_eq!(zones(1080.0, 800.0).setup, 0.0);
        assert_eq!(zones(1400.0, 584.0).setup, 340.0, "1660 x 700 window: box 500 either way");
        // The panels grow once the stage holds the largest box, up to PANEL_MAX.
        assert_eq!(zones(2.0 * 370.0 + 2.0 * theme::SP_4 + PREVIEW_MAX + 2.0 * theme::SP_3, 300.0).parts, 370.0);
        let wide = zones(3000.0, 2000.0);
        assert_eq!((wide.parts, wide.setup), (PANEL_MAX, PANEL_MAX));
        // The box: bound by the width or by the height, never past its bounds.
        assert_eq!(box_side(242.0, 1000.0, 36.0), 218.0);
        assert_eq!(box_side(1000.0, 400.0, 36.0), 340.0);
        assert_eq!(box_side(100.0, 100.0, 36.0), PREVIEW_MIN);
        assert_eq!(box_side(5000.0, 5000.0, 36.0), PREVIEW_MAX);
    }

    #[test]
    fn the_preview_zooms_as_far_as_the_crosshair_fits_unless_set_by_hand() {
        assert_eq!(preview_zoom(400.0, 41, None), (8, false), "at most 8x");
        assert_eq!(preview_zoom(400.0, 101, None), (3, false));
        assert_eq!(preview_zoom(400.0, 401, None), (1, true), "too big even at 1x");
        assert_eq!(preview_zoom(400.0, 101, Some(5)), (5, true), "set by hand past the fit");
        assert_eq!(preview_zoom(400.0, 101, Some(2)), (2, false));
    }

    #[test]
    fn a_click_picks_the_topmost_part_under_it() {
        use crate::config::{Layer, Shape};
        let mut c = Crosshair::default();
        c.dot.enabled = true;
        c.ring.enabled = true;
        c.layers = vec![Layer { shape: Shape::Dot { size: 4.into() }, offset_x: 30, ..Layer::default() }].into();
        assert_eq!(part_at(&c, 0, 0, 0), Some((Part::Dot, 0)));
        assert_eq!(part_at(&c, 0, 8, 0), Some((Part::Lines, 0)), "an arm");
        assert_eq!(part_at(&c, 0, 8, 8), Some((Part::Circle, 0)), "the ring, between the arms");
        assert_eq!(part_at(&c, 0, 30, 0), Some((Part::Layers, 0)));
        assert_eq!(part_at(&c, 0, 20, 20), None, "empty");
        // A layer lies on top of the dot, a hidden one does not count.
        c.layers = vec![Layer { shape: Shape::Dot { size: 4.into() }, ..Layer::default() }, Layer { visible: false, ..Layer::default() }].into();
        assert_eq!(part_at(&c, 0, 0, 0), Some((Part::Layers, 0)));
        c.dot.enabled = false;
        c.layers = Default::default();
        assert_eq!(part_at(&c, 0, 0, 0), None, "the gap");
    }
}
