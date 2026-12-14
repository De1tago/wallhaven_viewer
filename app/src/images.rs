//! Image loading (thumbnail cache + decode) + screenshot saving.

use std::path::Path;

use eframe::egui::ColorImage;

use crate::api::{self, SEARCH_TIMEOUT_SECS};
use crate::cache::{cache_dir, cache_path_for_url};

/// Load raw image bytes for a URL or local/file:// path (with thumbnail disk cache).
/// Used by both egui and GTK frontends.
pub fn load_image_bytes(source: &str) -> Option<Vec<u8>> {
    if source.starts_with("http://") || source.starts_with("https://") {
        // thumbnail disk cache (cache.py get_cache_path + Qt cache:true)
        let cached = cache_dir().and_then(|c| cache_path_for_url(source, &c));
        if let Some(p) = &cached {
            if p.exists() {
                if let Ok(b) = std::fs::read(p) {
                    return Some(b);
                }
            }
        }
        let body = api::http_get(source, &[], SEARCH_TIMEOUT_SECS)?;
        if let Some(p) = &cached {
            let _ = std::fs::write(p, &body);
        }
        Some(body)
    } else {
        // local file (downloaded wallpaper / file:// URI; Path.as_uri from _load_downloaded_items)
        let stripped = source.strip_prefix("file://").unwrap_or(source);
        // normalize: strip leading slash before Windows drive (`/C:/x` -> `C:/x`); file:///C:/...
        let path = crate::settings::normalize_path(stripped);
        std::fs::read(&path).ok()
    }
}

pub fn load_image_source(source: &str) -> Option<ColorImage> {
    let bytes = load_image_bytes(source)?;
    decode_image(&bytes)
}

pub fn decode_image(bytes: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    Some(ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw()))
}

pub fn save_screenshot_png(image: &ColorImage, out: &Path) {
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let w = image.width() as u32;
    let h = image.height() as u32;
    let mut buf = Vec::with_capacity((w * h * 4) as usize);
    for px in image.pixels() {
        buf.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
    }
    if let Some(img) = image::RgbaImage::from_raw(w, h, buf) {
        let _ = img.save(out);
    }
}

