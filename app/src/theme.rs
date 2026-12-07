//! Breeze-style theming (original `ui_qt/app.py` BREEZE_LIGHT / BREEZE_DARK).

use eframe::egui::{Color32, Vec2};

#[derive(Clone, Copy)]
pub struct Theme {
    pub window: Color32,
    pub base: Color32,
    pub text: Color32,
    pub border: Color32,
    pub placeholder: Color32,
    pub accent: Color32,
    pub highlighted_text: Color32,
    pub border_soft: Color32,
    pub content: Color32,
    pub card: Color32,
    pub is_dark: bool,
}

pub const BREEZE_LIGHT: Theme = Theme {
    window: Color32::from_rgb(0xef, 0xf0, 0xf1),
    base: Color32::from_rgb(0xfc, 0xfc, 0xfc),
    text: Color32::from_rgb(0x31, 0x36, 0x3b),
    border: Color32::from_rgb(0xc4, 0xc8, 0xcb),
    placeholder: Color32::from_rgb(0x62, 0x6d, 0x73),
    accent: Color32::from_rgb(0x3d, 0xae, 0xe9),
    highlighted_text: Color32::from_rgb(0xfc, 0xfc, 0xfc),
    border_soft: Color32::from_rgb(0xc4, 0xc8, 0xcb),
    content: Color32::from_rgb(0xe7, 0xea, 0xec),
    card: Color32::from_rgb(0xec, 0xec, 0xec),
    is_dark: false,
};

pub const BREEZE_DARK: Theme = Theme {
    window: Color32::from_rgb(0x31, 0x36, 0x3b),
    base: Color32::from_rgb(0x1d, 0x20, 0x23),
    text: Color32::from_rgb(0xef, 0xf0, 0xf1),
    border: Color32::from_rgb(0x54, 0x58, 0x5b),
    placeholder: Color32::from_rgb(0x8a, 0x90, 0x95),
    accent: Color32::from_rgb(0x3d, 0xae, 0xe9),
    highlighted_text: Color32::from_rgb(0xfc, 0xfc, 0xfc),
    border_soft: Color32::from_rgb(0x76, 0x79, 0x7c),
    content: Color32::from_rgb(0x23, 0x26, 0x29),
    card: Color32::from_rgb(0x27, 0x2b, 0x2f),
    is_dark: true,
};

pub const ACCENT_DOWNLOADED: Color32 = Color32::from_rgb(0x2e, 0xcc, 0x71); // downloaded check #2ecc71
pub const FULL_VIEW_DARK: Color32 = Color32::from_rgb(0x11, 0x11, 0x11); // FullImageView #111

pub fn theme_for(ctx: &eframe::egui::Context) -> Theme {
    let dark = match ctx.theme() {
        eframe::egui::Theme::Dark => true,
        eframe::egui::Theme::Light => false,
    };
    if dark { BREEZE_DARK } else { BREEZE_LIGHT }
}

pub fn apply_theme(ctx: &eframe::egui::Context, t: &Theme) {
    let mut v = if t.is_dark { eframe::egui::Visuals::dark() } else { eframe::egui::Visuals::light() };
    v.window_fill = t.window;
    v.panel_fill = t.window;
    v.extreme_bg_color = t.base;
    v.faint_bg_color = t.card;
    v.override_text_color = Some(t.text);
    v.hyperlink_color = t.accent;
    v.selection.bg_fill = t.accent;
    v.selection.stroke.color = t.highlighted_text;
    v.widgets.noninteractive.bg_fill = t.window;
    v.widgets.noninteractive.fg_stroke.color = t.text;
    v.widgets.inactive.bg_fill = t.base;
    v.widgets.inactive.weak_bg_fill = t.base;
    v.widgets.inactive.fg_stroke.color = t.text;
    v.widgets.inactive.bg_stroke.color = t.border_soft;
    v.widgets.hovered.bg_fill = hover_fill(t.base, t.is_dark);
    v.widgets.hovered.weak_bg_fill = hover_fill(t.base, t.is_dark);
    v.widgets.hovered.fg_stroke.color = t.text;
    v.widgets.hovered.bg_stroke.color = t.accent;
    v.widgets.active.bg_fill = t.base;
    v.widgets.active.weak_bg_fill = t.base;
    v.widgets.active.fg_stroke.color = t.text;
    v.widgets.active.bg_stroke.color = t.accent;
    v.widgets.open.bg_fill = t.base;
    v.widgets.open.fg_stroke.color = t.text;
    v.window_stroke.color = t.border_soft;
    v.window_corner_radius = eframe::egui::CornerRadius::same(4);
    v.menu_corner_radius = eframe::egui::CornerRadius::same(4);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.button_padding = Vec2::new(14.0, 8.0);
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.text_styles.insert(eframe::egui::TextStyle::Button, eframe::egui::FontId::proportional(13.0));
    });
}

pub fn hover_fill(base: Color32, dark: bool) -> Color32 {
    if dark { lighten(base, 1.06) } else { darken(base, 1.04) }
}

pub fn darken(c: Color32, f: f32) -> Color32 {
    let conv = |v: u8| ((v as f32 / f).round().clamp(0.0, 255.0)) as u8;
    Color32::from_rgba_unmultiplied(conv(c.r()), conv(c.g()), conv(c.b()), c.a())
}

pub fn lighten(c: Color32, f: f32) -> Color32 {
    let conv = |v: u8| ((v as f32 * f).round().clamp(0.0, 255.0)) as u8;
    Color32::from_rgba_unmultiplied(conv(c.r()), conv(c.g()), conv(c.b()), c.a())
}
