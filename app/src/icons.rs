//! Original-style SVG button icons rendered to egui textures.
//!
//! Icons are vector art (no font glyphs, no missing-glyph "tofu" squares).
//! Shapes match the original app's button icons; no logo/app-icon is copied.

use eframe::egui;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    About,
    Clear,
    Download,
    Menu,
    Refresh,
    Search,
    Settings,
}

impl Icon {
    pub fn id(self) -> &'static str {
        match self {
            Icon::About => "about",
            Icon::Clear => "clear",
            Icon::Download => "download",
            Icon::Menu => "menu",
            Icon::Refresh => "refresh",
            Icon::Search => "search",
            Icon::Settings => "settings",
        }
    }

    pub fn svg(self) -> &'static str {
        match self {
            Icon::About => include_str!("../assets/icons/about.svg"),
            Icon::Clear => include_str!("../assets/icons/clear.svg"),
            Icon::Download => include_str!("../assets/icons/download.svg"),
            Icon::Menu => include_str!("../assets/icons/menu.svg"),
            Icon::Refresh => include_str!("../assets/icons/refresh.svg"),
            Icon::Search => include_str!("../assets/icons/search.svg"),
            Icon::Settings => include_str!("../assets/icons/settings.svg"),
        }
    }
}

/// Render an icon to a cached texture (transparent background, white shape tinted by caller).
pub fn icon_texture(ctx: &egui::Context, icon: Icon, size: f32) -> egui::TextureHandle {
    let px = size.ceil().max(1.0) as u32;
    let id = egui::Id::new(("wallhaven_icon", icon.id(), px));
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return tex;
    }
    let key = format!("wallhaven_icon_{}_{px}", icon.id());
    let image = render_svg(icon.svg(), px);
    let tex = ctx.load_texture(key, image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// Paint a centered icon inside `rect`, tinted `tint`.
pub fn paint_icon(ui: &egui::Ui, rect: egui::Rect, icon: Icon, size: f32, tint: egui::Color32) {
    let tex = icon_texture(ui.ctx(), icon, size);
    let icon_rect = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(size));
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    ui.painter().image(tex.id(), icon_rect, uv, tint);
}

fn render_svg(svg: &str, px: u32) -> egui::ColorImage {
    let data = render_svg_rgba(svg, px, None);
    egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], &data)
}

/// Render a white SVG icon into premultiplied RGBA bytes, optionally tinting
/// white (`#ffffff`) shapes to `color`. Used by the native GTK4 frontend too.
pub fn render_svg_rgba(svg: &str, px: u32, color: Option<[u8; 3]>) -> Vec<u8> {
    let tinted;
    let svg = if let Some([r, g, b]) = color {
        tinted = svg.replace("#ffffff", &format!("#{r:02x}{g:02x}{b:02x}"));
        tinted.as_str()
    } else {
        svg
    };
    let Some(mut pixmap) = tiny_skia::Pixmap::new(px, px) else {
        return vec![0; (px as usize * px as usize * 4).max(1)];
    };
    let Ok(tree) = usvg::Tree::from_str(svg, &usvg::Options::default()) else {
        return pixmap.data().to_vec();
    };

    let tree_size = tree.size();
    let tw = tree_size.width().max(1.0);
    let th = tree_size.height().max(1.0);
    let scale = (px as f32 / tw).min(px as f32 / th);
    let transform = tiny_skia::Transform::from_scale(scale, scale);

    resvg::render(&tree, transform, &mut pixmap.as_mut());
    pixmap.data().to_vec() // premultiplied RGBA
}
