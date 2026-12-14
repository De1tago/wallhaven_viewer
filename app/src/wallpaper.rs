//! Download + sidecar + desktop wallpaper setting + open-in-browser
//! (original `ui_qt/backend.py saveTo/_write_sidecar`,
//! `core/wallpaper_setter.py`, `cache.py`).

use std::path::{Path, PathBuf};

use crate::api::{self, INFO_TIMEOUT_SECS, WALLHAVEN_PAGE_URL};
use crate::cache;

pub fn download_to(url: &str, dest: &Path, timeout_secs: u64) -> Result<(), String> {
    let body = api::http_get(url, &[], timeout_secs).ok_or_else(|| "download failed".to_string())?;
    std::fs::write(dest, body).map_err(|e| e.to_string())
}

/// backend._write_sidecar: meta in cache `meta/`, sha256(abspath utf-8)+'.json',
/// {"meta":{"size":"X.XX MB","uploader","views","favorites","resolution"},"tags":[names]}.
pub fn write_sidecar(image_path: &Path, wallpaper_id: &str) {
    // original `_write_sidecar`: `WallhavenAPI.get_wallpaper_info(timeout=5)` RAW dict
    let info = match api::get_wallpaper_data_raw(wallpaper_id, INFO_TIMEOUT_SECS) {
        Some(i) => i,
        None => return, // `if not info: return None`
    };
    let sidecar = match cache::sidecar_path_for_image(image_path) {
        Some(p) => p,
        None => return, // `if not sidecar: return None`
    };
    // `tags = [t.get('name') if isinstance(t,dict) else str(t) for t in (info.get('tags') or [])]`
    let empty: Vec<serde_json::Value> = Vec::new();
    let tag_list = info.get("tags").and_then(|x| x.as_array()).unwrap_or(&empty);
    let tags: Vec<serde_json::Value> = tag_list
        .iter()
        .map(|t| {
            if let Some(obj) = t.as_object() {
                obj.get("name").cloned().unwrap_or(serde_json::Value::Null) // t.get('name')
            } else {
                // str(t)
                match t {
                    serde_json::Value::String(s) => serde_json::Value::String(s.clone()),
                    serde_json::Value::Null => serde_json::Value::String("None".into()),
                    serde_json::Value::Bool(b) => serde_json::Value::String(if *b { "True".into() } else { "False".into() }),
                    serde_json::Value::Number(n) => serde_json::Value::String(n.to_string()),
                    other => serde_json::Value::String(other.to_string()),
                }
            }
        })
        .collect();
    // `file_size = info.get('file_size') or 0`
    let file_size = match info.get("file_size") {
        Some(v) if crate::models::json_truthy(v) => v.clone(),
        _ => serde_json::json!(0),
    };
    let size_str = match py_float(&file_size) {
        Some(f) => format!("{:.2} MB", f / 1_048_576.0), // 1048576 = 1024*1024; .2f; ' MB'
        None => str_value(&file_size),                   // `except Exception: size_str = str(file_size)`
    };
    let uploader = match info.get("uploaded_by") {
        Some(v) if crate::models::json_truthy(v) => v.clone(),
        _ => match info.get("uploader") {
            Some(v) if crate::models::json_truthy(v) => v.clone(),
            _ => serde_json::json!(""),
        },
    };
    // `favorites or favourites` raw
    let favorites = match info.get("favorites") {
        Some(v) if crate::models::json_truthy(v) => v.clone(),
        _ => match info.get("favourites") {
            Some(v) => v.clone(),
            None => serde_json::Value::Null,
        },
    };
    let meta = serde_json::json!({
        "size": size_str,
        "uploader": uploader,
        "views": info.get("views").cloned().unwrap_or(serde_json::Value::Null),
        "favorites": favorites,
        "resolution": info.get("resolution").cloned().unwrap_or(serde_json::Value::Null),
    });
    let doc = serde_json::json!({ "meta": meta, "tags": tags });
    // json.dump(..., ensure_ascii=False, indent=2); `except Exception: return None`
    if let Ok(text) = serde_json::to_string_pretty(&doc) {
        let _ = std::fs::write(sidecar, text); // open(sidecar,'w',encoding='utf-8')
    }
}

/// Python `float(v)`.
fn py_float(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
        serde_json::Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

/// Python `str(v)`.
fn str_value(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => "None".to_string(),
        serde_json::Value::Bool(b) => if *b { "True".into() } else { "False".into() },
        serde_json::Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Wallpaper setting (core/wallpaper_setter.py; Windows SPI_SETDESKWALLPAPER)
// ---------------------------------------------------------------------------

pub fn set_desktop_wallpaper(image_path: &str) -> bool {
    let abs = match std::fs::canonicalize(image_path) {
        Ok(p) => p,
        Err(_) => PathBuf::from(image_path),
    };
    if !abs.exists() {
        return false; // must exist
    }
    set_desktop_wallpaper_impl(&abs)
}

#[cfg(windows)]
fn set_desktop_wallpaper_impl(abs: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    const SPI_SETDESKWALLPAPER: u32 = 20; // SPI_SETDESKWALLPAPER=20
    const SPIF_UPDATEINIFILE: u32 = 0x01;
    const SPIF_SENDCHANGE: u32 = 0x02;
    let wide: Vec<u16> = abs.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let ret = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            wide.as_ptr() as *mut core::ffi::c_void,
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE, // 0x01 | 0x02
        )
    };
    ret != 0
}

#[cfg(not(windows))]
fn set_desktop_wallpaper_impl(abs: &Path) -> bool {
    // Best-effort on non-Windows: try portal (Flatpak-friendly), then KDE/GNOME helpers.
    let path = abs.to_string_lossy().to_string();
    let uri = format!("file://{path}");

    // Flatpak sandbox: use org.freedesktop.portal.Wallpaper when available.
    if portal_set_wallpaper(&uri) {
        return true;
    }

    // KDE
    if std::process::Command::new("plasma-apply-wallpaperimage").arg(&path).status().map(|s| s.success()).unwrap_or(false) {
        return true;
    }
    // GNOME / Cinnamon
    let ok1 = std::process::Command::new("gsettings").args(["set", "org.gnome.desktop.background", "picture-uri", &uri]).status().map(|s| s.success()).unwrap_or(false);
    let _ = std::process::Command::new("gsettings").args(["set", "org.gnome.desktop.background", "picture-uri-dark", &uri]).status();
    ok1
}

#[cfg(not(windows))]
/// Call org.freedesktop.portal.Wallpaper via `gdbus` (available in the
/// Freedesktop/GNOME Flatpak runtime). Returns false when the portal is absent
/// or refuses the request; caller falls back to desktop helpers.
fn portal_set_wallpaper(uri: &str) -> bool {
    // Signature: SetWallpaperURI(s parent_window, s uri, a{sv} options)
    let out = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest", "org.freedesktop.portal.Desktop",
            "--object-path", "/org/freedesktop/portal/desktop",
            "--method", "org.freedesktop.portal.Wallpaper.SetWallpaperURI",
            "",
            uri,
            "{}",
        ])
        .output();
    match out {
        Ok(o) => o.status.success(),
        Err(_) => false,
    }
}

pub fn open_in_browser(wallpaper_id: &str) {
    let url = format!("{WALLHAVEN_PAGE_URL}/{wallpaper_id}");
    open_url(&url);
}

pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("cmd").args(["/c", "start", "", url]).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}
