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
pub const DEFAULT_ACCENT: Color32 = Color32::from_rgb(0x3d, 0xae, 0xe9); // Breeze blue fallback

/// Original `ui_qt/app.py` only takes colours from the system palette when
/// `WALLHAVEN_SYSTEM_THEME=1`; otherwise the Qt frontend uses the Breeze palette.
pub fn system_theme_requested() -> bool {
    std::env::var("WALLHAVEN_SYSTEM_THEME").ok().as_deref() == Some("1")
}

pub fn theme_for(ctx: &eframe::egui::Context, accent: Color32) -> Theme {
    let dark = match ctx.theme() {
        eframe::egui::Theme::Dark => true,
        eframe::egui::Theme::Light => false,
    };
    let mut t = if dark { BREEZE_DARK } else { BREEZE_LIGHT };
    t.accent = accent;
    t.highlighted_text = accent_foreground(accent);
    t
}

/// Pick a readable foreground for the given accent colour. The Breeze blue and
/// most dark/saturated system accents keep the original near-white text; only
/// very bright accents switch to dark text.
pub fn accent_foreground(accent: Color32) -> Color32 {
    let lin = |v: u8| {
        let c = v as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * lin(accent.r()) + 0.7152 * lin(accent.g()) + 0.0722 * lin(accent.b());
    if luminance > 0.45 {
        Color32::from_rgb(0x1d, 0x20, 0x23)
    } else {
        Color32::from_rgb(0xfc, 0xfc, 0xfc)
    }
}

/// Best-effort lookup of the desktop accent colour:
/// 1) XDG Desktop Portal (`org.freedesktop.appearance.accent-color`),
/// 2) KDE `kdeglobals` (AccentColor / selection background),
/// 3) GNOME `org.gnome.desktop.interface accent-color`,
/// 4) Breeze blue fallback.
pub fn system_accent() -> Color32 {
    #[cfg(not(windows))]
    {
        if let Some(c) = portal_accent() {
            return c;
        }
        if let Some(c) = kde_accent() {
            return c;
        }
        if let Some(c) = gnome_accent() {
            return c;
        }
    }
    DEFAULT_ACCENT
}

#[cfg(not(windows))]
fn portal_accent() -> Option<Color32> {
    let out = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest", "org.freedesktop.portal.Desktop",
            "--object-path", "/org/freedesktop/portal/desktop",
            "--method", "org.freedesktop.portal.Settings.Read",
            "org.freedesktop.appearance",
            "accent-color",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_portal_accent(&text)
}

/// Parse `gdbus call ... Settings.Read` output, e.g.
/// `(<<(0.90196079015731812, 0.17647059261798859, 0.25882354378700256)>>,)`.
pub fn parse_portal_accent(text: &str) -> Option<Color32> {
    let mut nums = Vec::new();
    let mut token = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() || matches!(ch, '.' | '-' | '+' | 'e' | 'E') {
            token.push(ch);
        } else if !token.is_empty() {
            if let Ok(v) = token.parse::<f64>() {
                nums.push(v);
                if nums.len() == 3 {
                    break;
                }
            }
            token.clear();
        }
    }
    if nums.len() < 3 && !token.is_empty() {
        if let Ok(v) = token.parse::<f64>() {
            nums.push(v);
        }
    }
    if nums.len() != 3 || nums.iter().any(|v| !v.is_finite() || *v < 0.0 || *v > 1.0) {
        return None;
    }
    let to_u8 = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    Some(Color32::from_rgb(to_u8(nums[0]), to_u8(nums[1]), to_u8(nums[2])))
}

/// Parse `r,g,b` or `r,g,b,a` as used by KDE colour settings.
fn parse_rgb_list(value: &str) -> Option<Color32> {
    let parts: Vec<u8> = value
        .split(',')
        .map(|p| p.trim().parse::<u8>())
        .collect::<Result<_, _>>()
        .ok()?;
    if parts.len() < 3 {
        return None;
    }
    Some(Color32::from_rgb(parts[0], parts[1], parts[2]))
}

/// Parse KDE `kdeglobals`: prefer `[General] AccentColor`, then fall back to
/// `[Colors:Selection] BackgroundNormal`.
pub fn parse_kde_accent(text: &str) -> Option<Color32> {
    let mut section = String::new();
    let mut accent = None;
    let mut selection = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if section == "General" && key == "AccentColor" {
            accent = parse_rgb_list(value);
        } else if section == "Colors:Selection" && key == "BackgroundNormal" {
            selection = parse_rgb_list(value);
        }
    }
    accent.or(selection)
}

#[cfg(not(windows))]
fn kde_accent() -> Option<Color32> {
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    let text = std::fs::read_to_string(config_home.join("kdeglobals")).ok()?;
    parse_kde_accent(&text)
}

#[cfg(not(windows))]
fn gnome_accent() -> Option<Color32> {
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "accent-color"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_gnome_accent(&text)
}

/// Map GNOME's named accent colours to their sRGB values.
pub fn parse_gnome_accent(text: &str) -> Option<Color32> {
    let name = text.trim().trim_matches('\'').trim_matches('"').to_ascii_lowercase();
    let c = match name.as_str() {
        "blue" => Color32::from_rgb(0x35, 0x84, 0xe4),
        "teal" => Color32::from_rgb(0x21, 0x90, 0xa4),
        "green" => Color32::from_rgb(0x3a, 0x94, 0x4a),
        "yellow" => Color32::from_rgb(0xc8, 0x88, 0x00),
        "orange" => Color32::from_rgb(0xed, 0x5b, 0x00),
        "red" => Color32::from_rgb(0xe6, 0x2d, 0x42),
        "pink" => Color32::from_rgb(0xd5, 0x61, 0x99),
        "purple" => Color32::from_rgb(0x91, 0x41, 0xac),
        "slate" => Color32::from_rgb(0x6f, 0x83, 0x96),
        _ => return None,
    };
    Some(c)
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
    v.widgets.noninteractive.bg_stroke.color = t.border_soft;
    v.widgets.noninteractive.corner_radius = eframe::egui::CornerRadius::same(4);
    v.widgets.inactive.bg_fill = t.base;
    v.widgets.inactive.weak_bg_fill = t.base;
    v.widgets.inactive.fg_stroke.color = t.text;
    v.widgets.inactive.bg_stroke.color = t.border_soft;
    v.widgets.inactive.corner_radius = eframe::egui::CornerRadius::same(4);
    v.widgets.hovered.bg_fill = hover_fill(t.base, t.is_dark);
    v.widgets.hovered.weak_bg_fill = hover_fill(t.base, t.is_dark);
    v.widgets.hovered.fg_stroke.color = t.text;
    v.widgets.hovered.bg_stroke.color = t.accent;
    v.widgets.hovered.corner_radius = eframe::egui::CornerRadius::same(4);
    v.widgets.active.bg_fill = t.base;
    v.widgets.active.weak_bg_fill = t.base;
    v.widgets.active.fg_stroke.color = t.text;
    v.widgets.active.bg_stroke.color = t.accent;
    v.widgets.active.corner_radius = eframe::egui::CornerRadius::same(4);
    v.widgets.open.bg_fill = t.base;
    v.widgets.open.fg_stroke.color = t.text;
    v.widgets.open.corner_radius = eframe::egui::CornerRadius::same(4);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_portal_accent() {
        let out = "(<<(0.90196079015731812, 0.17647059261798859, 0.25882354378700256)>>,)\n";
        assert_eq!(parse_portal_accent(out), Some(Color32::from_rgb(230, 45, 66)));
        assert_eq!(parse_portal_accent("(<<(1.0, 0.0, 0.5)>>,)"), Some(Color32::from_rgb(255, 0, 128)));
        assert_eq!(parse_portal_accent("(<<>>,)"), None);
        assert_eq!(parse_portal_accent("(<<(2.0, 0.0, 0.5)>>,)"), None);
    }

    #[test]
    fn parses_kde_accent() {
        let ini = "[General]\nAccentColor=61,174,233\n[Colors:Selection]\nBackgroundNormal=230,45,66\n";
        assert_eq!(parse_kde_accent(ini), Some(Color32::from_rgb(61, 174, 233)));
        let selection_only = "[Colors:Selection]\nBackgroundNormal=230,45,66\n";
        assert_eq!(parse_kde_accent(selection_only), Some(Color32::from_rgb(230, 45, 66)));
        assert_eq!(parse_kde_accent("[General]\nAccentColor=oops\n"), None);
    }

    #[test]
    fn parses_gnome_accent() {
        assert_eq!(parse_gnome_accent("'red'\n"), Some(Color32::from_rgb(230, 45, 66)));
        assert_eq!(parse_gnome_accent("'yellow'\n"), Some(Color32::from_rgb(200, 136, 0)));
        assert_eq!(parse_gnome_accent("'unknown'\n"), None);
    }

    #[test]
    fn accent_foreground_stays_light_for_breeze_and_red() {
        assert_eq!(accent_foreground(DEFAULT_ACCENT), Color32::from_rgb(0xfc, 0xfc, 0xfc));
        assert_eq!(accent_foreground(Color32::from_rgb(230, 45, 66)), Color32::from_rgb(0xfc, 0xfc, 0xfc));
        assert_eq!(accent_foreground(Color32::from_rgb(255, 255, 255)), Color32::from_rgb(0x1d, 0x20, 0x23));
    }
}
