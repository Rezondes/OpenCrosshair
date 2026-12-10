//! Design tokens from DESIGN.md, the egui style built from them, and small
//! widgets that only make sense with these tokens (buttons, cards, section titles).

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Frame, Margin, Response, RichText, Shadow, Stroke, TextStyle, Ui,
};
use std::sync::Arc;

// Color. Hex values and their reasons live in DESIGN.md.
pub const BG: Color32 = Color32::from_rgb(0x0E, 0x11, 0x13);
pub const SURFACE: Color32 = Color32::from_rgb(0x16, 0x1A, 0x1E);
pub const RAISED: Color32 = Color32::from_rgb(0x1E, 0x23, 0x28);
pub const LINE: Color32 = Color32::from_rgb(0x2A, 0x30, 0x37);
pub const CONTROL: Color32 = Color32::from_rgb(0x5E, 0x68, 0x76);
pub const TEXT: Color32 = Color32::from_rgb(0xE6, 0xEA, 0xEE);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x8B, 0x95, 0xA1);
pub const ACCENT: Color32 = Color32::from_rgb(0x4B, 0xE3, 0x8A);
pub const ACCENT_FG: Color32 = Color32::from_rgb(0x06, 0x14, 0x0C);
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x7A, 0x82);
/// A key several actions share: allowed, only pointed out.
pub const WARNING: Color32 = Color32::from_rgb(0xF2, 0xB8, 0x4B);
pub const DANGER_FILL: Color32 = Color32::from_rgb(0xC4, 0x31, 0x3B);
pub const SUCCESS_TINT: Color32 = Color32::from_rgb(0x1C, 0x32, 0x2B);
pub const DANGER_TINT: Color32 = Color32::from_rgb(0x30, 0x21, 0x25);
/// Dims the window behind a modal.
pub const BACKDROP: Color32 = Color32::from_black_alpha(150);
pub const PREVIEW_BGS: [Color32; 3] = [Color32::from_rgb(0x1E, 0x20, 0x24), Color32::from_rgb(0x80, 0x80, 0x80), Color32::from_rgb(0xE1, 0xE1, 0xDC)];

// Spacing: base 4.
pub const SP_1: f32 = 4.0;
pub const SP_2: f32 = 8.0;
pub const SP_3: f32 = 12.0;
pub const SP_4: f32 = 20.0;

// Form widths.
/// Slider rail; label + slider + value box fit the narrowest editor column (340 px).
pub const SLIDER_W: f32 = 150.0;
/// Value boxes next to sliders share one width, so their right edges line up.
pub const VALUE_W: f32 = 52.0;
/// One control in a form grid (slider + value box, text field, drop-down): their right
/// edges line up down a card.
pub const FIELD_W: f32 = SLIDER_W + SP_2 + VALUE_W;
/// Least width of a form grid's label column on the Crosshair page, so the controls of
/// stacked cards start at one x: the longest English label there ("While aiming", 78.2 px)
/// at SIZE_BODY. The narrowest card (304 px inside) holds it plus SP_3 plus FIELD_W, with
/// 3 px to spare for a longer German label.
pub const FORM_LABEL_W: f32 = 79.0;

// Shape.
pub const R_CONTROL: u8 = 6;
pub const R_WINDOW: u8 = 8;
pub const R_CARD: u8 = 10;
/// Fully rounded ends: tab indicator, profile chip.
pub const R_PILL: u8 = 99;
pub const SHADOW_CARD: Shadow = Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(115) };
pub const SHADOW_POPUP: Shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(140) };

// Motion, seconds.
pub const ANIM_FAST: f32 = 0.12;
pub const ANIM_MED: f32 = 0.22;

// Type.
pub const SIZE_SMALL: f32 = 11.5;
pub const SIZE_BODY: f32 = 13.5;
pub const SIZE_SECTION: f32 = 15.0;
pub const SIZE_APP_NAME: f32 = 17.0;
pub const SIZE_TITLE: f32 = 22.0;
/// Icons inside buttons and row labels.
pub const ICON_SIZE: f32 = 14.0;
/// Downward glyph shift for Bahnschrift, as a share of the font size.
const BAHNSCHRIFT_Y_OFFSET: f32 = 0.16;

/// Segoe Fluent Icons / Segoe MDL2 Assets code points.
pub mod icon {
    pub const CROSSHAIR: char = '\u{F272}';
    pub const ZOOM: char = '\u{E8A3}';
    pub const INVERT: char = '\u{E7A1}';
    pub const FILTER: char = '\u{E71C}';
    pub const MOTION: char = '\u{E890}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const SHARE: char = '\u{E72D}';
    pub const SETTINGS: char = '\u{E713}';
    pub const ADD: char = '\u{E710}';
    pub const COPY: char = '\u{E8C8}';
    pub const LIBRARY: char = '\u{E8F1}';
    pub const DELETE: char = '\u{E74D}';
    pub const IMAGE: char = '\u{E8B9}';
    pub const GAME: char = '\u{E7FC}';
    pub const OPEN: char = '\u{E8E5}';
    pub const SAVE: char = '\u{E74E}';
    pub const PASTE: char = '\u{E77F}';
    pub const CENTER: char = '\u{E81D}';
    pub const POWER: char = '\u{E7E8}';
    pub const MINIMIZE: char = '\u{E921}';
    pub const MAXIMIZE: char = '\u{E922}';
    pub const RESTORE: char = '\u{E923}';
    pub const CLOSE: char = '\u{E8BB}';
    pub const CHECK: char = '\u{E73E}';
    pub const ERROR: char = '\u{E783}';
    pub const MONITOR: char = '\u{E7F4}';
    pub const LANGUAGE: char = '\u{E774}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const UP: char = '\u{E74A}';
    pub const DOWN: char = '\u{E74B}';
    pub const PLAY: char = '\u{E768}';
    pub const PAUSE: char = '\u{E769}';
    pub const UNDO: char = '\u{E7A7}';
    pub const REDO: char = '\u{E7A6}';
    pub const RESET: char = '\u{E72C}';
    pub const CHEVRON_DOWN: char = '\u{E70D}';
}

pub fn display_family() -> FontFamily {
    FontFamily::Name("display".into())
}

pub fn semibold_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn icon_family() -> FontFamily {
    FontFamily::Name("icons".into())
}

/// Loads the Windows fonts named in DESIGN.md. A missing file keeps egui's
/// built-in font for that role, so the app never fails to start over a font.
pub fn install_fonts(ctx: &egui::Context) {
    let read = |names: &[&str]| names.iter().find_map(|n| std::fs::read(format!("C:\\Windows\\Fonts\\{n}")).ok());
    let mut fonts = FontDefinitions::default();
    let defaults = fonts.families[&FontFamily::Proportional].clone();
    let mut add = |key: &str, data: Option<Vec<u8>>, y_offset_factor: f32| {
        data.map(|d| {
            let font = FontData::from_owned(d).tweak(FontTweak { y_offset_factor, ..Default::default() });
            fonts.font_data.insert(key.into(), Arc::new(font));
            key.to_string()
        })
    };
    let body = add("segoe", read(&["segoeui.ttf"]), 0.0);
    let semibold = add("segoe-semibold", read(&["seguisb.ttf"]), 0.0);
    // egui centres a font's line box; Bahnschrift's box carries extra room below the
    // baseline, so its capitals sat about 3 px above icons on the same row. Measured.
    let display = add("bahnschrift", read(&["bahnschrift.ttf"]), BAHNSCHRIFT_Y_OFFSET);
    let icons = add("icons", read(&["SegoeIcons.ttf", "segmdl2.ttf"]), 0.0);
    let chain = |first: &Option<String>| first.iter().cloned().chain(body.iter().cloned()).chain(defaults.iter().cloned()).collect::<Vec<_>>();
    fonts.families.insert(FontFamily::Proportional, chain(&None)); // Segoe UI first
    fonts.families.insert(semibold_family(), chain(&semibold));
    fonts.families.insert(display_family(), chain(&display));
    fonts.families.insert(icon_family(), chain(&icons));
    ctx.set_fonts(fonts);
}

/// The whole egui style from the tokens.
pub fn apply(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::new(SIZE_SMALL, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(SIZE_BODY, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(SIZE_BODY, FontFamily::Proportional)),
            (TextStyle::Heading, FontId::new(SIZE_TITLE, display_family())),
            (TextStyle::Monospace, FontId::new(SIZE_BODY - 1.0, FontFamily::Monospace)),
        ]
        .into();
        let s = &mut style.spacing;
        s.item_spacing = egui::vec2(SP_2, SP_2);
        s.button_padding = egui::vec2(SP_3 - 2.0, 5.0);
        // 28 = text button height, so icon-only and text buttons line up.
        s.interact_size.y = 28.0;
        s.interact_size.x = VALUE_W;
        s.slider_width = SLIDER_W;
        s.menu_margin = Margin::same(SP_2 as i8);
        style.visuals = visuals();
    });
}

fn visuals() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.weak_text_color = Some(TEXT_MUTED);
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.window_stroke = Stroke::NONE;
    v.window_corner_radius = CornerRadius::same(R_WINDOW);
    v.menu_corner_radius = CornerRadius::same(R_WINDOW);
    v.window_shadow = SHADOW_POPUP;
    v.popup_shadow = SHADOW_POPUP;
    v.extreme_bg_color = BG; // text fields, slider rails
    v.faint_bg_color = SURFACE;
    v.hyperlink_color = ACCENT;
    v.error_fg_color = DANGER;
    v.warn_fg_color = DANGER;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.5, ACCENT);
    v.slider_trailing_fill = true;
    v.disabled_alpha = 0.4;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    let w = &mut v.widgets;
    let radius = CornerRadius::same(R_CONTROL);
    for (state, fill) in [
        (&mut w.noninteractive, SURFACE),
        (&mut w.inactive, RAISED),
        (&mut w.hovered, hover_fill(RAISED)),
        (&mut w.active, press_fill(RAISED)),
        (&mut w.open, RAISED),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.corner_radius = radius;
        state.bg_stroke = Stroke::NONE;
        state.expansion = 0.0;
    }
    // Checkbox and radio boxes and slider rails use `bg_fill`; buttons keep `weak_bg_fill`.
    // CONTROL clears 3:1 on SURFACE, so an empty box is still visible on a card.
    w.inactive.bg_fill = CONTROL;
    w.hovered.bg_fill = hover_fill(CONTROL);
    w.active.bg_fill = press_fill(CONTROL);
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE); // separators inside cards
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_MUTED);
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    w.hovered.fg_stroke = Stroke::new(1.5, TEXT);
    w.active.fg_stroke = Stroke::new(1.5, TEXT);
    v
}

/// Hover: 10 % toward white. Smaller steps vanish on the dark planes.
pub fn hover_fill(c: Color32) -> Color32 {
    mix(c, Color32::WHITE, 0.10)
}

/// Pressed: 10 % toward black, so a click reads against both rest and hover.
fn press_fill(c: Color32) -> Color32 {
    mix(c, Color32::BLACK, 0.10)
}

/// Fill of a hand-drawn control: fades from `rest` to `hover` over ANIM_FAST while
/// hovered (and `hoverable`), and shows `press_fill(hover)` while pressed.
/// Returns the fill and the hover amount (0..1) for tinting the content.
pub fn interaction_fill(ui: &Ui, resp: &Response, rest: Color32, hover: Color32, hoverable: bool) -> (Color32, f32) {
    let t = ui.ctx().animate_bool_with_time(resp.id, hoverable && resp.hovered(), ANIM_FAST);
    if resp.is_pointer_button_down_on() {
        return (press_fill(hover), t);
    }
    (mix(rest, hover, t), t)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

pub fn icon_text(c: char, size: f32) -> RichText {
    RichText::new(c.to_string()).family(icon_family()).size(size)
}

/// Icon without a label; the tooltip names the action.
pub fn icon_only_button(ui: &mut Ui, icon: char, tip: &str) -> Response {
    ui.add(egui::Button::new(icon_text(icon, ICON_SIZE))).on_hover_text(tip).on_disabled_hover_text(tip)
}

/// Width of an [`icon_only_button`], for fields that share FIELD_W with one.
pub fn icon_only_width(ui: &Ui) -> f32 {
    ICON_SIZE + 2.0 * ui.spacing().button_padding.x
}

/// Icon + label in the default (RAISED) style.
pub fn icon_button(ui: &mut Ui, icon: char, label: &str) -> Response {
    ui.add(egui::Button::new((icon_text(icon, ICON_SIZE), RichText::new(label))))
}

/// The page's one main action: ACCENT fill, ACCENT_FG label, with hover and press states.
pub fn primary_button(ui: &mut Ui, icon: char, label: &str) -> Response {
    filled_button(ui, icon, label, ACCENT, ACCENT_FG)
}

/// The only destructive button style: DANGER_FILL with a white label.
pub fn danger_button(ui: &mut Ui, icon: char, label: &str) -> Response {
    filled_button(ui, icon, label, DANGER_FILL, Color32::WHITE)
}

/// A filled button whose hover and press derive from `fill`, like every other control.
/// (`Button::fill` would freeze one colour for all states.) Disabled, it turns into a
/// plain RAISED plate with a TEXT_MUTED label instead of a faded fill.
fn filled_button(ui: &mut Ui, icon: char, label: &str, fill: Color32, fg: Color32) -> Response {
    ui.scope(|ui| {
        let (fill, fg) = if ui.is_enabled() { (fill, fg) } else { (RAISED, TEXT_MUTED) };
        if !ui.is_enabled() {
            ui.set_opacity(1.0);
        }
        // The global override_text_color would win over fg_stroke.
        ui.visuals_mut().override_text_color = Some(fg);
        let w = &mut ui.visuals_mut().widgets;
        // Light fills need bigger steps than the dark planes to show a change.
        for (state, f) in [(&mut w.noninteractive, fill), (&mut w.inactive, fill), (&mut w.hovered, mix(fill, Color32::WHITE, 0.14)), (&mut w.active, mix(fill, Color32::BLACK, 0.16))] {
            state.weak_bg_fill = f;
            state.bg_fill = f;
            state.fg_stroke = Stroke::new(1.5, fg);
        }
        ui.add(egui::Button::new((icon_text(icon, ICON_SIZE), RichText::new(label).family(semibold_family()))))
    })
    .inner
}

/// Text-like button (no plate until hovered), for low-weight actions.
pub fn quiet_button(ui: &mut Ui, icon: char, icon_color: Color32, label: &str) -> Response {
    ui.add(egui::Button::new((icon_text(icon, ICON_SIZE).color(icon_color), RichText::new(label))).frame_when_inactive(false))
}

/// SURFACE plane lifted by SHADOW_CARD.
pub fn card() -> Frame {
    Frame::new().fill(SURFACE).corner_radius(R_CARD).shadow(SHADOW_CARD).inner_margin(Margin::same(SP_3 as i8))
}

/// Label column plus control column: tight rows inside a card (SP_2 between
/// rows, SP_3 between label and control).
pub fn form_grid(id: impl egui::AsIdSalt) -> egui::Grid {
    egui::Grid::new(id).num_columns(2).spacing([SP_3, SP_2])
}

pub fn section_title(text: &str) -> RichText {
    RichText::new(text).family(semibold_family()).size(SIZE_SECTION)
}
