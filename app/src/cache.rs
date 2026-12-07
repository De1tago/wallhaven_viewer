//! Cache + download-dir scanning (original `wallhaven_viewer/core/cache.py`
//! + `backend.scan_downloaded` + `_default_download_dir`).

use std::path::{Path, PathBuf};

use crate::settings::home_dir;

pub const CACHE_DIR_NAME: &str = "wallhaven_viewer_cache";
pub const CACHE_MAX_AGE_DAYS: u64 = 7; // clean_cache(max_age_days=7)
pub const CACHE_MAX_TOTAL_MB: u64 = 300; // clean_cache(max_total_mb=300)

// Wallhaven "real" id prefixes stripped when scanning downloaded files (cache.py).
pub const ID_PREFIXES: [&str; 4] = ["wallhaven-", "full-", "w-", "wh-"];

pub fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| home_dir().join(".cache"));
    let dir = base.join(CACHE_DIR_NAME);
    match std::fs::create_dir_all(&dir) {
        Ok(()) => Some(dir),
        Err(e) => {
            eprintln!("Ошибка создания папки кэша: {e}");
            None
        }
    }
}

pub fn meta_dir() -> Option<PathBuf> {
    let base = cache_dir()?;
    let dir = base.join("meta");
    match std::fs::create_dir_all(&dir) {
        Ok(()) => Some(dir),
        Err(e) => {
            eprintln!("Ошибка создания папки метаданных: {e}");
            None
        }
    }
}

/// cache.py get_cache_path: filename = url.split('/')[-1].
pub fn cache_path_for_url(url: &str, cache: &Path) -> Option<PathBuf> {
    if url.is_empty() {
        return None;
    }
    let filename = url.rsplit('/').next().unwrap_or("");
    if filename.is_empty() {
        return None;
    }
    Some(cache.join(filename))
}

/// cache.py get_sidecar_path_for_image: sha256(abs path utf-8) + .json in meta dir.
pub fn sidecar_path_for_image(image_path: &Path) -> Option<PathBuf> {
    let meta = meta_dir()?;
    let abs = std::fs::canonicalize(image_path).unwrap_or_else(|_| image_path.to_path_buf());
    let key = sha256_hex(abs.to_string_lossy().as_bytes());
    Some(meta.join(format!("{key}.json")))
}

pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data);
    let out = h.finalize();
    let mut s = String::with_capacity(out.len() * 2);
    for b in out {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// backend._default_download_dir: first existing of $XDG_DOWNLOAD_DIR, ~/Downloads,
/// ~/Загрузки, ~/Documents, ~/Документы + /Wallhaven; else ~/Wallhaven.
pub fn default_download_dir() -> PathBuf {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(env) = std::env::var_os("XDG_DOWNLOAD_DIR").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty()) {
        candidates.push(env);
    }
    let home = home_dir();
    candidates.push(home.join("Downloads"));
    candidates.push(home.join("Загрузки"));
    candidates.push(home.join("Documents"));
    candidates.push(home.join("Документы"));
    for c in candidates {
        if c.is_dir() {
            return c.join("Wallhaven");
        }
    }
    home.join("Wallhaven")
}

/// cache.py extract_wallpaper_id.
pub fn extract_wallpaper_id(filename: &str) -> String {
    let name = filename.split('.').next().unwrap_or("");
    let mut name = name.to_string();
    for prefix in ID_PREFIXES {
        if name.starts_with(prefix) {
            name = name[prefix.len()..].to_string();
        }
    }
    name
}

pub fn is_image_ext(ext: &str) -> bool {
    matches!(ext.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png")
}

/// cache.py clean_cache(max_age_days=7, max_total_mb=300): remove files older
/// than max_age_days, then if total > max_total remove oldest-first; top-level only.
pub fn clean_cache(max_age_days: u64, max_total_mb: Option<u64>) {
    let cache = match cache_dir() {
        Some(c) => c,
        None => return,
    };
    let now = std::time::SystemTime::now();
    let max_age = std::time::Duration::from_secs(max_age_days * 24 * 60 * 60);
    let max_total_bytes = max_total_mb.map(|m| m * 1024 * 1024);

    struct Entry { path: PathBuf, mtime: std::time::SystemTime, size: u64, removed: bool }
    let mut files: Vec<Entry> = Vec::new();
    let read_dir = match std::fs::read_dir(&cache) {
        Ok(r) => r,
        Err(_) => return,
    };
    for e in read_dir.flatten() {
        let path = e.path();
        if !path.is_file() {
            continue;
        }
        if let Ok(meta) = e.metadata() {
            let mtime = meta.modified().unwrap_or(now);
            files.push(Entry { path, mtime, size: meta.len(), removed: false });
        }
    }

    for f in files.iter_mut() {
        if now.duration_since(f.mtime).unwrap_or_default() > max_age {
            if std::fs::remove_file(&f.path).is_ok() {
                f.removed = true;
            }
        }
    }

    if let Some(max_total) = max_total_bytes {
        let mut remaining: Vec<&mut Entry> = files.iter_mut().filter(|f| !f.removed).collect();
        let mut total: u64 = remaining.iter().map(|f| f.size).sum();
        if total > max_total {
            remaining.sort_by_key(|f| f.mtime);
            for f in remaining {
                if std::fs::remove_file(&f.path).is_ok() {
                    total = total.saturating_sub(f.size);
                }
                if total <= max_total {
                    break;
                }
            }
        }
    }
}
