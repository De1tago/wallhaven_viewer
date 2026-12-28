//! Wallhaven API (original `wallhaven_viewer/core/api.py`, `core/config.py`).
//!
//! Constants + `build_search_params` recovered verbatim (see MECHANICS.md §2).

use std::time::Duration;

use crate::models::{SearchMeta, WallpaperInfo, WallpaperItem};

pub const API_URL: &str = "https://wallhaven.cc/api/v1/search";
pub const WALLPAPER_API_URL: &str = "https://wallhaven.cc/api/v1/w";
pub const WALLHAVEN_PAGE_URL: &str = "https://wallhaven.cc/w";

pub const SEARCH_TIMEOUT_SECS: u64 = 10; // search timeout=10
pub const INFO_TIMEOUT_SECS: u64 = 5; // get_wallpaper_info timeout=5
pub const INFO_LOAD_TIMEOUT_SECS: u64 = 10; // loadTags timeout=10
pub const DOWNLOAD_TIMEOUT_SECS: u64 = 60; // saveTo timeout=60

// Sorting (core/api.py build_search_params): label list vs API value list.
pub const SORT_OPTIONS: [&str; 7] = [
    "Relevance", "Random", "Date Added", "Views", "Favorites", "Toplist", "Hot",
];
pub const SORT_MODES: [&str; 7] = [
    "relevance", "random", "date_added", "views", "favorites", "toplist", "hot",
];
// sorting = sort_modes[i] if i < len(sort_modes) else 'views'
pub const SORTING_FALLBACK: &str = "views";
pub const DEFAULT_SORT_INDEX: usize = 5; // sort_index='5' -> sort_modes[5]='toplist'

pub const RESOLUTION_OPTIONS: [(&str, &str); 8] = [
    ("Любое", ""),
    ("1024x768 (XGA)", "1024x768"),
    ("1280x720 (HD)", "1280x720"),
    ("1920x1080 (FHD)", "1920x1080"),
    ("2560x1440 (QHD)", "2560x1440"),
    ("3840x2160 (4K)", "3840x2160"),
    ("5120x2880 (5K)", "5120x2880"),
    ("7680x4320 (8K)", "7680x4320"),
];

pub const RATIO_OPTIONS: [(&str, &str); 7] = [
    ("Любое", ""),
    ("16:9", "16x9"),
    ("16:10", "16x10"),
    ("4:3", "4x3"),
    ("5:4", "5x4"),
    ("21:9", "21x9"),
    ("32:9", "32x9"),
];

/// Labels only, for egui comboboxes without allocating per frame.
pub const RESOLUTION_LABELS: [&str; 8] = [
    "Любое",
    "1024x768 (XGA)",
    "1280x720 (HD)",
    "1920x1080 (FHD)",
    "2560x1440 (QHD)",
    "3840x2160 (4K)",
    "5120x2880 (5K)",
    "7680x4320 (8K)",
];
pub const RATIO_LABELS: [&str; 7] = [
    "Любое",
    "16:9",
    "16:10",
    "4:3",
    "5:4",
    "21:9",
    "32:9",
];

#[derive(Clone)]
pub struct SearchQuery {
    pub query: String,
    pub page: i64,
    // effective settings snapshot
    pub api_key: String,
    pub cat_general: bool,
    pub cat_anime: bool,
    pub cat_people: bool,
    pub purity_sfw: bool,
    pub purity_sketchy: bool,
    pub purity_nsfw: bool,
    pub sort_index: usize,
    pub resolution_index: usize,
    pub ratio_index: usize,
}

/// Exact formula from `WallhavenAPI.build_search_params` (core/api.py line 12).
pub fn build_search_params(q: &SearchQuery) -> Vec<(String, String)> {
    let c_gen = if q.cat_general { "1" } else { "0" };
    let c_ani = if q.cat_anime { "1" } else { "0" };
    let c_peo = if q.cat_people { "1" } else { "0" };
    let p_sfw = if q.purity_sfw { "1" } else { "0" };
    let has_key = !q.api_key.is_empty();
    let (p_sky, p_nsf) = if has_key {
        (
            if q.purity_sketchy { "1" } else { "0" },
            if q.purity_nsfw { "1" } else { "0" },
        )
    } else {
        ("0", "0") // no key -> forced 0
    };

    let sort_idx = q.sort_index;
    let sorting = SORT_MODES.get(sort_idx).copied().unwrap_or(SORTING_FALLBACK);

    let selected_res = RESOLUTION_OPTIONS.get(q.resolution_index).map(|(_, v)| *v).unwrap_or("");
    let selected_ratio = RATIO_OPTIONS.get(q.ratio_index).map(|(_, v)| *v).unwrap_or("");

    let mut params = vec![
        ("q".to_string(), q.query.clone()),
        ("categories".to_string(), format!("{c_gen}{c_ani}{c_peo}")),
        ("purity".to_string(), format!("{p_sfw}{p_sky}{p_nsf}")),
        ("sorting".to_string(), sorting.to_string()),
        ("page".to_string(), q.page.to_string()),
    ];
    if !selected_res.is_empty() {
        params.push(("resolutions".to_string(), selected_res.to_string()));
    }
    if !selected_ratio.is_empty() {
        params.push(("ratios".to_string(), selected_ratio.to_string()));
    }
    if has_key {
        params.push(("apikey".to_string(), q.api_key.clone()));
    }
    params
}

pub fn http_get(url: &str, params: &[(String, String)], timeout_secs: u64) -> Option<Vec<u8>> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build()
        .new_agent();
    let mut req = agent.get(url);
    for (k, v) in params {
        req = req.query(k, v);
    }
    let mut resp = req.call().ok()?;
    if resp.status().as_u16() >= 400 {
        return None;
    }
    let mut buf = Vec::new();
    use std::io::Read;
    resp.body_mut().as_reader().read_to_end(&mut buf).ok()?;
    Some(buf)
}

pub fn search_wallpapers(q: &SearchQuery, timeout_secs: u64) -> Option<(Vec<WallpaperItem>, SearchMeta)> {
    let params = build_search_params(q);
    let body = http_get(API_URL, &params, timeout_secs)?;
    let json: serde_json::Value = serde_json::from_slice(&body).ok()?;
    let data = json.get("data").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    let meta = SearchMeta::from_json(json.get("meta").unwrap_or(&serde_json::Value::Null));
    let items = data.iter().filter_map(WallpaperItem::from_json).collect();
    Some((items, meta)) // error -> (None,None) -> None
}

pub fn get_wallpaper_info(wallpaper_id: &str, timeout_secs: u64) -> Option<WallpaperInfo> {
    let url = format!("{WALLPAPER_API_URL}/{wallpaper_id}");
    let body = http_get(&url, &[], timeout_secs)?;
    let json: serde_json::Value = serde_json::from_slice(&body).ok()?;
    let data = json.get("data")?;
    if !data.is_object() || data.as_object().map(|o| o.is_empty()).unwrap_or(true) {
        return None; // data truthy & is dict else None
    }
    WallpaperInfo::from_json(data)
}

/// `WallhavenAPI.get_wallpaper_info` RAW `data` dict (original `_write_sidecar` reads raw,
/// NOT `WallpaperInfo.from_api`); `None` if not a truthy object.
pub fn get_wallpaper_data_raw(wallpaper_id: &str, timeout_secs: u64) -> Option<serde_json::Value> {
    let url = format!("{WALLPAPER_API_URL}/{wallpaper_id}");
    let body = http_get(&url, &[], timeout_secs)?;
    let json: serde_json::Value = serde_json::from_slice(&body).ok()?;
    let data = json.get("data")?.clone();
    if !crate::models::json_truthy(&data) {
        return None; // `if not data: return None`
    }
    Some(data)
}

pub fn get_wallpaper_tags(wallpaper_id: &str, timeout_secs: u64) -> Vec<String> {
    match get_wallpaper_info(wallpaper_id, timeout_secs) {
        Some(info) => info.tags.into_iter().map(|t| t.name).filter(|n| !n.is_empty()).collect(),
        None => Vec::new(),
    }
}

/// core/api.py `WallhavenAPI.build_wallpaper_url` (line 116; verified in Deep mode).
///
/// `"https://w.wallhaven.cc/full/" + id[0:2] + "/wallhaven-" + id + "." + extension`
/// default `extension="jpg"`. Python `id[0:2]` slices the first two *characters*
/// (never raises; `'x'[0:2] == 'x'`), so take two `char`s, not two bytes.
pub fn build_wallpaper_url(wallpaper_id: &str, extension: &str) -> String {
    let prefix: String = wallpaper_id.chars().take(2).collect();
    format!("https://w.wallhaven.cc/full/{prefix}/wallhaven-{wallpaper_id}.{extension}")
}

/// core/api.py `build_wallpaper_url` default `extension='jpg'`.
pub const WALLPAPER_URL_DEFAULT_EXTENSION: &str = "jpg";
