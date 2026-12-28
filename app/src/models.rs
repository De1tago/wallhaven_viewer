//! Data models (original `wallhaven_viewer/core/models.py`).

#[derive(Clone, Default)]
pub struct Tag {
    pub name: String,
    pub slug: String,
    pub namespace: Option<String>,
}

impl Tag {
    pub fn from_json(v: &serde_json::Value) -> Tag {
        if let Some(obj) = v.as_object() {
            Tag {
                name: obj.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                slug: obj.get("slug").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                namespace: obj.get("namespace").and_then(|x| x.as_str()).map(|s| s.to_string()),
            }
        } else if let Some(s) = v.as_str() {
            Tag { name: s.to_string(), slug: String::new(), namespace: None }
        } else {
            Tag::default()
        }
    }
}

#[derive(Clone, Default)]
pub struct WallpaperItem {
    pub wallpaper_id: String,
    pub thumb_url: String,
    pub full_url: String,
    pub path: String,
    pub extension: String,
    pub resolution: String,
    pub width: i64,
    pub height: i64,
    pub colors: Vec<String>,
    pub tags: Vec<Tag>,
    pub local_path: Option<String>,
}

impl WallpaperItem {
    pub fn from_json(raw: &serde_json::Value) -> Option<WallpaperItem> {
        let obj = raw.as_object()?;
        let id = obj.get("id").and_then(|x| x.as_str()).unwrap_or("");
        if id.is_empty() {
            return None; // skip if no id
        }
        let thumbs = obj.get("thumbs").and_then(|x| x.as_object());
        let thumb = thumbs
            .and_then(|t| t.get("large").and_then(|x| x.as_str()))
            .filter(|s| !s.is_empty())
            .or_else(|| thumbs.and_then(|t| t.get("original").and_then(|x| x.as_str())).filter(|s| !s.is_empty()))
            .unwrap_or("");
        let full = obj.get("path").and_then(|x| x.as_str()).unwrap_or("");
        if thumb.is_empty() || full.is_empty() {
            return None; // skip if thumb empty OR full empty
        }
        let tags = obj.get("tags").and_then(|x| x.as_array()).map(|a| a.iter().map(Tag::from_json).collect()).unwrap_or_default();
        let colors = obj.get("colors").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
        Some(WallpaperItem {
            wallpaper_id: id.to_string(),
            thumb_url: thumb.to_string(),
            full_url: full.to_string(),
            path: obj.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            extension: obj.get("file_type").and_then(|x| x.as_str()).unwrap_or("").replace("image/", ""),
            resolution: obj.get("resolution").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            width: json_int(obj.get("dimension_x")),
            height: json_int(obj.get("dimension_y")),
            colors,
            tags,
            local_path: None,
        })
    }

    /// What the card shows: local file if downloaded, else remote thumbnail.
    pub fn image_source(&self) -> String {
        match &self.local_path {
            Some(p) if !p.is_empty() => local_uri(p),
            _ => self.thumb_url.clone(),
        }
    }

    /// WallpaperCard.qml shows the downloaded badge whenever `localPath` is
    /// non-empty; the scan already verified the file exists.
    pub fn is_downloaded(&self) -> bool {
        matches!(&self.local_path, Some(p) if !p.is_empty())
    }
}

/// Python `int(v)` on a JSON value: integer, truncated float, or numeric string;
/// non-numeric -> `0`. (Original uses `int(x or d)`; see `py_int_or`.)
pub fn json_int(v: Option<&serde_json::Value>) -> i64 {
    match v {
        Some(serde_json::Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i
            } else if let Some(f) = n.as_f64() {
                f.trunc() as i64 // Python int(float) truncates toward zero
            } else {
                0
            }
        }
        Some(serde_json::Value::String(s)) => {
            let t = s.trim();
            if let Ok(i) = t.parse::<i64>() {
                i
            } else if let Ok(f) = t.parse::<f64>() {
                f.trunc() as i64
            } else {
                0
            }
        }
        Some(serde_json::Value::Bool(b)) => {
            if *b { 1 } else { 0 } // Python int(True)=1, int(False)=0
        }
        _ => 0,
    }
}

/// Python truthiness for a JSON value (`v or default`).
pub fn json_truthy(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        serde_json::Value::String(s) => !s.is_empty(),
        serde_json::Value::Array(a) => !a.is_empty(),
        serde_json::Value::Object(o) => !o.is_empty(),
    }
}

/// `int(raw.get(key) or default)`: `default` if absent/falsy; non-numeric truthy -> `default`.
pub fn py_int_or(v: Option<&serde_json::Value>, default: i64) -> i64 {
    match v {
        // `int(raw.get(key) or default)`: `or` then `int`; int(True)=1, int(False)=0
        Some(v) if json_truthy(v) => json_int(Some(v)),
        _ => default,
    }
}

/// `str(raw.get(key) or '')`-style: empty on absent/falsy; numbers/bools -> Python `str`.
pub fn json_str(v: Option<&serde_json::Value>) -> String {
    match v {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        Some(serde_json::Value::Bool(b)) => {
            if *b { "True".to_string() } else { "False".to_string() }
        }
        _ => String::new(),
    }
}

/// `Path(local_path).as_uri()` — `file://` URI for an absolute local path
/// (forward slashes; original `ui_qt/backend.py _load_downloaded_items`).
pub fn local_uri(path: &str) -> String {
    // Paths from the background download scan are already absolute; avoid a
    // filesystem canonicalize on every frame just to render a card.
    let mut s = path.replace('\\', "/");
    // strip Windows verbatim prefix `//?/`
    if let Some(stripped) = s.strip_prefix("//?/") {
        s = stripped.to_string();
    }
    if s.starts_with('/') {
        format!("file://{s}") // file:///abs/unix
    } else {
        format!("file:///{s}") // file:///C:/...
    }
}

#[derive(Clone, Default)]
pub struct SearchMeta {
    pub current_page: i64,
    pub last_page: i64,
    pub total: i64,
    pub seed: String,
}

impl SearchMeta {
    pub fn from_json(v: &serde_json::Value) -> SearchMeta {
        if !v.is_object() {
            return SearchMeta { current_page: 1, last_page: 1, total: 0, seed: String::new() };
        }
        SearchMeta {
            // original SearchMeta.from_api: int(raw.get(k) or default); NO clamp
            current_page: py_int_or(v.get("current_page"), 1),
            last_page: py_int_or(v.get("last_page"), 1),
            total: py_int_or(v.get("total"), 0),
            seed: if v.get("seed").map(json_truthy).unwrap_or(false) {
                json_str(v.get("seed"))
            } else {
                String::new()
            },
        }
    }
}

#[derive(Clone, Default)]
pub struct WallpaperInfo {
    pub wallpaper_id: String,
    pub resolution: String,
    pub file_size: i64,
    pub views: i64,
    pub favorites: i64,
    pub uploader: String,
    pub tags: Vec<Tag>,
}

impl WallpaperInfo {
    pub fn from_json(raw: &serde_json::Value) -> Option<WallpaperInfo> {
        let obj = raw.as_object()?;
        // `raw.get('uploaded_by') or raw.get('uploader') or (raw.get('user') or {}).get('username') or ''`
        let pick = |v: Option<&serde_json::Value>| -> Option<String> {
            match v {
                Some(v) if json_truthy(v) => Some(json_str(Some(v))).filter(|s| !s.is_empty()),
                _ => None,
            }
        };
        let uploader = pick(obj.get("uploaded_by"))
            .or_else(|| pick(obj.get("uploader")))
            .or_else(|| obj.get("user").and_then(|x| x.as_object()).and_then(|u| pick(u.get("username"))))
            .unwrap_or_default();
        let tags = obj.get("tags").and_then(|x| x.as_array()).map(|a| a.iter().map(Tag::from_json).collect()).unwrap_or_default();
        // original: `int(raw.get('favorites') or raw.get('favourites') or 0)`; Python truthiness
        let fav_v = obj.get("favorites");
        let fav2 = obj.get("favourites");
        let chosen = if fav_v.map(json_truthy).unwrap_or(false) {
            fav_v
        } else if fav2.map(json_truthy).unwrap_or(false) {
            fav2
        } else {
            None
        };
        let favorites = json_int(chosen);
        Some(WallpaperInfo {
            // original `str(raw.get('id',''))` / `str(raw.get('resolution',''))` / `int(raw.get(k) or 0)`
            wallpaper_id: json_str(obj.get("id")),
            resolution: json_str(obj.get("resolution")),
            file_size: json_int(obj.get("file_size")),
            views: json_int(obj.get("views")),
            favorites,
            uploader: uploader.to_string(),
            tags,
        })
    }
}
