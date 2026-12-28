//! Small reusable widgets.

use eframe::egui;
use eframe::egui::{Color32, CornerRadius, Stroke, Vec2};

use crate::icons::{paint_icon, Icon};
use crate::layout::{CARD_MARGIN, CARD_RADIUS};
use crate::theme::{darken, hover_fill, lighten, Theme, ACCENT_DOWNLOADED};

/// Toolbar icon button size (original ToolButton implicitWidth=40 height=34).
pub const TOOL_BUTTON_SIZE: f32 = 34.0;
/// Icon glyph size inside buttons (original icon 16-18px).
pub const ICON_SIZE: f32 = 18.0;
/// Segmented chip height (original Chip implicitHeight=34).
pub const CHIP_HEIGHT: f32 = 34.0;

pub fn accent_button(ui: &mut egui::Ui, label: &str, enabled: bool, theme: Theme) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(label).color(theme.highlighted_text))
            .fill(theme.accent)
            .stroke(Stroke::new(1.0, darken(theme.accent, 1.2)))
            .corner_radius(CornerRadius::same(4)),
    )
}

/// Square toolbar button carrying a single original-style SVG icon (no font glyphs).
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, tip: &str, checked: bool, theme: Theme) -> egui::Response {
    let fill = if checked { theme.accent } else { theme.base };
    let icon_color = if checked { theme.highlighted_text } else { theme.text };
    let resp = ui.add(
        egui::Button::new("")
            .fill(fill)
            .stroke(Stroke::new(1.0, if checked { darken(theme.accent, 1.2) } else { theme.border_soft }))
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::splat(TOOL_BUTTON_SIZE)),
    );
    paint_icon(ui, resp.rect, icon, ICON_SIZE, icon_color);
    resp.on_hover_text(tip)
}

/// Borderless inline icon button inside a field/row (e.g. search, clear).
pub fn inline_icon_button(ui: &mut egui::Ui, icon: Icon, tip: &str, theme: Theme) -> egui::Response {
    let resp = ui
        .add(egui::Button::new("").frame(false).min_size(Vec2::splat(22.0)))
        .on_hover_text(tip);
    paint_icon(ui, resp.rect, icon, 16.0, theme.placeholder);
    resp
}

/// Burger-menu row: icon + label, like the original AppButton (icons/settings.svg, icons/about.svg).
pub fn menu_item(ui: &mut egui::Ui, icon: Icon, label: &str, theme: Theme) -> egui::Response {
    let resp = ui.add(
        egui::Button::new("")
            .fill(egui::Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(190.0, 34.0)),
    );
    // icon on the left
    let icon_rect = egui::Rect::from_min_size(resp.rect.min + Vec2::new(12.0, 7.0), Vec2::splat(20.0));
    let tex = crate::icons::icon_texture(ui.ctx(), icon, 18.0);
    ui.painter().image(tex.id(), icon_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), theme.text);
    // label
    ui.painter().text(
        egui::pos2(resp.rect.left() + 40.0, resp.rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        theme.text,
    );
    resp
}

pub fn segmented(ui: &mut egui::Ui, theme: Theme, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(theme.base)
        .stroke(Stroke::new(1.0, theme.border_soft))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::same(0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(0.0);
            ui.set_height(CHIP_HEIGHT);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| add(ui));
        });
}

pub fn chip(
    ui: &mut egui::Ui,
    label: &str,
    checked: bool,
    show_right_divider: bool,
    left_rounded: bool,
    theme: Theme,
) -> egui::Response {
    // Fixed-height chip, vertically centered in its row: SFW/Sketchy/NSFW sit on the
    // same level as General/Anime/People — never dropped below the row.
    let width = label.chars().count() as f32 * 8.0 + 28.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, CHIP_HEIGHT), egui::Sense::click());

    let fill = if checked {
        theme.accent
    } else if resp.hovered() {
        hover_fill(theme.base, theme.is_dark)
    } else {
        Color32::TRANSPARENT
    };
    let text_color = if checked { theme.highlighted_text } else { theme.text };

    // Chip.qml: only the outer segments of a segmented group are rounded.
    let r = 4u8;
    let right_rounded = !show_right_divider;
    let radius = CornerRadius {
        nw: if left_rounded { r } else { 0 },
        sw: if left_rounded { r } else { 0 },
        ne: if right_rounded { r } else { 0 },
        se: if right_rounded { r } else { 0 },
    };
    let p = ui.painter_at(rect);
    p.rect_filled(rect, radius, fill);
    // Chip.qml: thin vertical divider between segments (right edge, except last).
    if show_right_divider {
        p.vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, theme.border_soft));
    }
    p.text(rect.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(12.0), text_color);
    resp
}

pub fn combo(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    options: &[&str],
    selected: usize,
    mut on_change: impl FnMut(usize),
) {
    let current = options.get(selected).copied().unwrap_or("");
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (i, opt) in options.iter().enumerate() {
                if ui.selectable_label(i == selected, *opt).clicked() {
                    on_change(i);
                }
            }
        });
}

/// FullImageView tag button: 30px pill, radius 15, accent text, soft border,
/// accent-tinted fill on hover.
pub fn tag_pill(ui: &mut egui::Ui, label: &str, theme: Theme) -> egui::Response {
    let font = egui::FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), theme.accent);
    let width = galley.size().x + 24.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 30.0), egui::Sense::click());
    let fill = if resp.hovered() {
        lighten(theme.accent, 1.4)
    } else {
        lighten(theme.window, 1.06)
    };
    let p = ui.painter_at(rect);
    p.rect(
        rect,
        CornerRadius::same(15),
        fill,
        Stroke::new(1.0, theme.border_soft),
        egui::StrokeKind::Inside,
    );
    let pos = rect.center() - galley.size() / 2.0;
    p.galley(pos, galley, theme.accent);
    resp
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CardState {
    Loading,
    Ready,
    Error,
}

pub fn draw_card(
    ui: &egui::Ui,
    rect: egui::Rect,
    id: &str,
    tex: Option<&egui::TextureHandle>,
    state: CardState,
    downloaded: bool,
    hovered: bool,
    theme: Theme,
) {
    let p = ui.painter_at(rect);
    let inner = rect.shrink(CARD_MARGIN);
    // shadow (MultiEffect: vertical offset 3, opacity 0.55 dark / 0.18 light)
    p.rect_filled(inner.translate(Vec2::new(0.0, 3.0)), CornerRadius::same(CARD_RADIUS as u8), Color32::from_black_alpha(if theme.is_dark { 140 } else { 46 }));
    // card bg
    p.rect_filled(inner, CornerRadius::same(CARD_RADIUS as u8), theme.card);
    // image (preserve aspect crop): clip to card
    let img_clip = egui::Rect::from_min_max(inner.min, inner.max);
    if let Some(tex) = tex {
        let tex_size = tex.size_vec2();
        if tex_size.x > 0.0 && tex_size.y > 0.0 {
            let scale = (inner.width() / tex_size.x).max(inner.height() / tex_size.y);
            let size = tex_size * scale;
            let center = inner.center();
            let img_rect = egui::Rect::from_center_size(center, size);
            let painter = ui.painter_at(img_clip);
            painter.image(tex.id(), img_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
    } else {
        match state {
            CardState::Loading => {
                // WallpaperCard loader: 28px translucent disc + BusyIndicator.
                p.circle_filled(inner.center(), 14.0, Color32::from_black_alpha(51)); // #33000000
                let t = ui.input(|i| i.time);
                paint_spinner(&p, inner.center(), 10.0, t, theme.placeholder);
            }
            CardState::Error => {
                // WallpaperCard errorLabel: "Нет превью", opacity 0.7.
                p.text(
                    inner.center(),
                    egui::Align2::CENTER_CENTER,
                    "Нет превью",
                    egui::FontId::proportional(12.0),
                    theme.text.gamma_multiply(0.7),
                );
            }
            CardState::Ready => {}
        }
    }
    // hover darkening + id label (overlay opacity 0.3, id #ffffff 0.85, 11px)
    if hovered {
        p.rect_filled(inner, CornerRadius::same(CARD_RADIUS as u8), Color32::from_black_alpha(77));
        p.text(
            egui::pos2(inner.left() + 10.0, inner.bottom() - 10.0),
            egui::Align2::LEFT_BOTTOM,
            id,
            egui::FontId::proportional(11.0),
            Color32::from_white_alpha(217),
        );
    }
    // downloaded check (18px #2ecc71 disc, margin 10, white ✓ 11px)
    if downloaded {
        let c = egui::pos2(inner.right() - 10.0 - 9.0, inner.bottom() - 10.0 - 9.0);
        p.circle_filled(c, 9.0, ACCENT_DOWNLOADED);
        p.text(c, egui::Align2::CENTER_CENTER, "✓", egui::FontId::proportional(11.0), Color32::WHITE);
    }
}

/// Static stand-in for Qt's BusyIndicator: dots around a circle with a moving
/// bright head (the UI repaints every frame, so it animates).
pub fn paint_spinner(p: &egui::Painter, center: egui::Pos2, radius: f32, time: f64, color: Color32) {
    const DOTS: usize = 8;
    let phase = (time * 1.6).rem_euclid(1.0);
    for k in 0..DOTS {
        let t = ((k as f64 / DOTS as f64) + phase).fract();
        let angle = t * std::f64::consts::TAU;
        let pos = center + Vec2::new(angle.cos() as f32, angle.sin() as f32) * radius;
        let alpha = (0.25 + 0.75 * t) as f32;
        p.circle_filled(pos, 1.8, color.gamma_multiply(alpha));
    }
}
