//! Settings (original `wallhaven_viewer/core/config.py` `DEFAULT_SETTINGS`
//! + configparser `[Settings]` INI persistence).

use std::collections::HashMap;
use std::path::PathBuf;

use crate::api::DEFAULT_SORT_INDEX;
use crate::layout::DEFAULT_COLUMNS;

pub const SETTINGS_SECTION: &str = "Settings";
pub const CONFIG_DIR_NAME: &str = "wallhaven-viewer";
pub const CONFIG_FILE_NAME: &str = "config.ini";

#[derive(Clone)]
pub struct Settings {
    pub api_key: String,
    pub download_path: String,
    pub columns: String,
    pub last_query: String,
    pub cat_general: bool,
    pub cat_anime: bool,
    pub cat_people: bool,
    pub purity_sfw: bool,
    pub purity_sketchy: bool,
    pub purity_nsfw: bool,
    pub sort_index: usize,
    pub resolution_index: usize,
    pub ratio_index: usize,
    pub copy_to_gnome_backgrounds: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            api_key: String::new(),
            download_path: String::new(),
            columns: DEFAULT_COLUMNS.to_string(),
            last_query: String::new(),
            cat_general: true,
            cat_anime: true,
            cat_people: true,
            purity_sfw: true,
            purity_sketchy: false,
            purity_nsfw: false,
            sort_index: DEFAULT_SORT_INDEX,
            resolution_index: 0,
            ratio_index: 0,
            copy_to_gnome_backgrounds: false,
        }
    }
}

impl Settings {
    /// Original: `int(columns)` (no clamp in backend; grid applies `max(2, columns)`,
    /// saved value clamped 2..10; DEFAULT_SETTINGS `columns='4'`). Invalid -> DEFAULT_COLUMNS.
    pub fn columns_num(&self) -> usize {
        self.columns.trim().parse::<i64>().unwrap_or(DEFAULT_COLUMNS as i64).max(0) as usize
    }
}

pub fn get_bool(s: &str) -> bool {
    s.trim().eq_ignore_ascii_case("true")
}

pub fn home_dir() -> PathBuf {
    if let Some(h) = std::env::var_os("HOME").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty()) {
        return h;
    }
    if let Some(h) = std::env::var_os("USERPROFILE").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty()) {
        return h;
    }
    PathBuf::from(".")
}

/// core/config.py get_config_dir: $XDG_CONFIG_HOME or ~/.config + wallhaven-viewer.
pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| home_dir().join(".config"));
    let dir = base.join(CONFIG_DIR_NAME);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn config_path() -> PathBuf {
    config_dir().join(CONFIG_FILE_NAME)
}

// --- INI (configparser-compatible subset) ---

pub fn parse_ini(text: &str) -> HashMap<String, HashMap<String, String>> {
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut current = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            current = line[1..line.len() - 1].trim().to_string();
            sections.entry(current.clone()).or_default();
            continue;
        }
        if let Some(eq) = line.find(['=', ':']) {
            // configparser's default optionxform lowercases option names.
            let key = line[..eq].trim().to_lowercase();
            let value = line[eq + 1..].trim().to_string();
            sections.entry(current.clone()).or_default().insert(key, value);
        }
    }
    sections
}

pub fn load_settings() -> Settings {
    let mut s = Settings::default();
    let text = std::fs::read_to_string(config_path()).unwrap_or_default();
    let ini = parse_ini(&text);
    if let Some(sec) = ini.get(SETTINGS_SECTION) {
        let get = |k: &str| sec.get(k);
        if let Some(v) = get("api_key") { s.api_key = v.clone(); }
        if let Some(v) = get("download_path") { s.download_path = v.clone(); }
        if let Some(v) = get("columns") { s.columns = v.clone(); }
        if let Some(v) = get("last_query") { s.last_query = v.clone(); }
        if let Some(v) = get("cat_general") { s.cat_general = get_bool(v); }
        if let Some(v) = get("cat_anime") { s.cat_anime = get_bool(v); }
        if let Some(v) = get("cat_people") { s.cat_people = get_bool(v); }
        if let Some(v) = get("purity_sfw") { s.purity_sfw = get_bool(v); }
        if let Some(v) = get("purity_sketchy") { s.purity_sketchy = get_bool(v); }
        if let Some(v) = get("purity_nsfw") { s.purity_nsfw = get_bool(v); }
        if let Some(v) = get("sort_index") { s.sort_index = v.trim().parse().unwrap_or(DEFAULT_SORT_INDEX); }
        if let Some(v) = get("resolution_index") { s.resolution_index = v.trim().parse().unwrap_or(0); }
        if let Some(v) = get("ratio_index") { s.ratio_index = v.trim().parse().unwrap_or(0); }
        if let Some(v) = get("copy_to_gnome_backgrounds") { s.copy_to_gnome_backgrounds = get_bool(v); }
    }
    s
}

pub fn save_settings(s: &Settings) {
    let b = |v: bool| if v { "true" } else { "false" };
    let mut out = String::new();
    out.push_str(&format!("[{SETTINGS_SECTION}]\n"));
    out.push_str(&format!("api_key = {}\n", ini_escape(&s.api_key)));
    out.push_str(&format!("download_path = {}\n", ini_escape(&s.download_path)));
    out.push_str(&format!("columns = {}\n", ini_escape(&s.columns)));
    out.push_str(&format!("last_query = {}\n", ini_escape(&s.last_query)));
    out.push_str(&format!("cat_general = {}\n", b(s.cat_general)));
    out.push_str(&format!("cat_anime = {}\n", b(s.cat_anime)));
    out.push_str(&format!("cat_people = {}\n", b(s.cat_people)));
    out.push_str(&format!("purity_sfw = {}\n", b(s.purity_sfw)));
    out.push_str(&format!("purity_sketchy = {}\n", b(s.purity_sketchy)));
    out.push_str(&format!("purity_nsfw = {}\n", b(s.purity_nsfw)));
    out.push_str(&format!("sort_index = {}\n", s.sort_index));
    out.push_str(&format!("resolution_index = {}\n", s.resolution_index));
    out.push_str(&format!("ratio_index = {}\n", s.ratio_index));
    out.push_str(&format!("copy_to_gnome_backgrounds = {}\n", b(s.copy_to_gnome_backgrounds)));
    let _ = std::fs::write(config_path(), out);
}

pub fn ini_escape(v: &str) -> String {
    v.replace('\n', " ").replace('\r', " ")
}

/// backend._normalize_path (original `ui_qt/backend.py` line 359).
pub fn normalize_path(path: &str) -> String {
    let mut p = path.trim().to_string();
    if p.is_empty() {
        return p;
    }
    if let Some(rest) = p.strip_prefix("file://") {
        p = rest.to_string();
    }
    let b = p.as_bytes();
    if b.len() > 2 && b[0] == b'/' && b[2] == b':' {
        p.remove(0); // /C:/... -> C:/... (no path[1].isalpha check)
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_defaults_match() {
        let s = Settings::default();
        assert_eq!(s.api_key, "");
        assert_eq!(s.download_path, "");
        assert_eq!(s.columns, "4");
        assert_eq!(s.last_query, "");
        assert!(s.cat_general && s.cat_anime && s.cat_people);
        assert!(s.purity_sfw && !s.purity_sketchy && !s.purity_nsfw);
        assert_eq!(s.sort_index, crate::api::DEFAULT_SORT_INDEX);
        assert_eq!(s.resolution_index, 0);
        assert_eq!(s.ratio_index, 0);
        assert!(!s.copy_to_gnome_backgrounds);
    }

    #[test]
    fn columns_num_original_int_default_4() {
        let mut s = Settings::default();
        assert_eq!(s.columns_num(), 4); // original int(); invalid -> default 4
        s.columns = "7".into();
        assert_eq!(s.columns_num(), 7);
        s.columns = "garbage".into();
        assert_eq!(s.columns_num(), 4);
    }

    #[test]
    fn normalize_path_original() {
        assert_eq!(normalize_path("  C:\\x  "), "C:\\x");
        assert_eq!(normalize_path("file://C:/y"), "C:/y");
        assert_eq!(normalize_path("/C:/z"), "C:/z");
        assert_eq!(normalize_path(""), "");
        assert_eq!(normalize_path("   "), "");
    }
}
