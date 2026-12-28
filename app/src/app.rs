//! Application state + UI (original `ui_qt/backend.py` Backend + `Main.qml`
//! + `FullImageView.qml` + `SettingsDialog.qml` + `AboutDialog.qml`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{Color32, CornerRadius, TextureHandle, Vec2};
use eframe::egui;

use crate::api::{
    self, SearchQuery, DOWNLOAD_TIMEOUT_SECS, INFO_LOAD_TIMEOUT_SECS, RATIO_LABELS,
    RESOLUTION_LABELS, SEARCH_TIMEOUT_SECS, SORT_OPTIONS,
};
use crate::cache::{self, CACHE_MAX_AGE_DAYS, CACHE_MAX_TOTAL_MB};
use crate::events::Event;
use crate::icons::Icon;
use crate::images;
use crate::layout::*;
use crate::models::WallpaperItem;
use crate::settings::{self, Settings};
use crate::theme::{apply_theme, darken, theme_for, Theme, DEFAULT_ACCENT, FULL_VIEW_DARK};
use crate::wallpaper;
use crate::widgets::*;

// ---------------------------------------------------------------------------
// Full image view
// ---------------------------------------------------------------------------

struct FullView {
    wallpaper_id: String,
    full_url: String,
    local_path: String,
    tags: Vec<String>,
    tags_loaded: bool,
    status: String,
}

/// Scan the configured download folder: non-recursive *.jpg/*.jpeg/*.png,
/// sorted by id with the same extension precedence as the Python glob groups.
/// Runs on a background thread; the result is delivered via events.
fn scan_downloaded_map(download_path: &str) -> BTreeMap<String, String> {
    let raw = settings::normalize_path(download_path);
    let mut dir = if raw.is_empty() {
        cache::default_download_dir()
    } else {
        PathBuf::from(raw)
    };
    if !dir.is_absolute() {
        if let Ok(cwd) = std::env::current_dir() {
            dir = cwd.join(dir);
        }
    }
    let mut map = BTreeMap::new();
    let Ok(read_dir) = std::fs::read_dir(&dir) else {
        return map;
    };
    let mut entries: Vec<(u8, String, PathBuf)> = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let group = match ext.as_str() {
            "jpg" => 0u8,
            "jpeg" => 1,
            "png" => 2,
            _ => continue,
        };
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        entries.push((group, name, path));
    }
    // backend.scan_downloaded globs extension groups in order *.jpg, *.jpeg,
    // *.png; a later group overwrites the same wallpaper id.
    entries.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    for (_, name, path) in entries {
        let w_id = cache::extract_wallpaper_id(&name);
        if !w_id.is_empty() {
            map.insert(w_id, path.to_string_lossy().to_string());
        }
    }
    map
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

pub struct WallhavenApp {
    settings: Settings,
    query: String,
    page: i64,
    has_more: bool,
    loading: bool,
    downloaded_mode: bool,
    items: Vec<WallpaperItem>,
    downloaded_files: BTreeMap<String, String>,



    tx: Sender<Event>,
    rx: Receiver<Event>,
    ctx: Option<egui::Context>,
    search_token: u64,

    textures: HashMap<String, TextureHandle>,
    pending_images: HashSet<String>,
    failed_images: HashSet<String>,

    info: Option<(String, Instant)>,
    full_view: Option<FullView>,
    full_center_pending: bool,
    full_position: Option<egui::Pos2>,

    settings_open: bool,
    settings_center_pending: bool,
    settings_position: Option<egui::Pos2>,
    settings_buf_api_key: String,
    settings_buf_download_path: String,
    settings_buf_columns: i64,
    about_open: bool,
    about_center_pending: bool,
    about_position: Option<egui::Pos2>,
    about_icon: Option<TextureHandle>,

    system_accent: Color32,
    accent_refresh_pending: bool,
    main_was_focused: bool,
    last_dark_theme: Option<bool>,

    screenshot_path: Option<PathBuf>,
    screenshot_requested: bool,
    frames: u32,
    pending_initial_search: bool,
}

impl WallhavenApp {
    pub fn new(screenshot_path: Option<PathBuf>) -> Self {
        let settings = settings::load_settings();
        let query = settings.last_query.clone();
        let (tx, rx) = channel();

        // background cache cleanup (backend._cleanup_cache_async -> clean_cache(7,300))
        std::thread::spawn(|| cache::clean_cache(CACHE_MAX_AGE_DAYS, Some(CACHE_MAX_TOTAL_MB)));

        // Initial download scan happens off the UI thread.
        let scan_tx = tx.clone();
        let scan_path = settings.download_path.clone();
        std::thread::spawn(move || {
            let map = scan_downloaded_map(&scan_path);
            let _ = scan_tx.send(Event::DownloadedScanned(map));
        });

        let mut app = WallhavenApp {
            settings,
            query,
            page: 1,
            has_more: true,
            loading: false,
            downloaded_mode: false,
            items: Vec::new(),
            downloaded_files: BTreeMap::new(),

            tx,
            rx,
            ctx: None,
            search_token: 0,
            textures: HashMap::new(),
            pending_images: HashSet::new(),
            failed_images: HashSet::new(),
            info: None,
            full_view: None,
            full_center_pending: false,
            full_position: None,
            settings_open: false,
            settings_center_pending: false,
            settings_position: None,
            settings_buf_api_key: String::new(),
            settings_buf_download_path: String::new(),
            settings_buf_columns: DEFAULT_COLUMNS as i64,
            about_open: false,
            about_center_pending: false,
            about_position: None,
            about_icon: None,
            system_accent: DEFAULT_ACCENT,
            accent_refresh_pending: false,
            main_was_focused: true,
            last_dark_theme: None,
            screenshot_path,
            screenshot_requested: false,
            frames: 0,
            pending_initial_search: true,
        };
        if crate::theme::system_theme_requested() {
            app.refresh_system_accent();
        }
        app
    }

    /// Only `WALLHAVEN_SYSTEM_THEME=1` reads the desktop accent (original Qt
    /// default is Breeze blue). The lookup runs off the UI thread.
    fn refresh_system_accent(&mut self) {
        if self.accent_refresh_pending {
            return;
        }
        self.accent_refresh_pending = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let accent = crate::theme::system_accent();
            let _ = tx.send(Event::AccentLoaded(accent));
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    fn persist(&self) {
        settings::save_settings(&self.settings);
    }

    fn show_info(&mut self, msg: impl Into<String>) {
        self.info = Some((msg.into(), Instant::now()));
    }

    fn effective_search(&self, query: String, page: i64) -> SearchQuery {
        SearchQuery {
            query,
            page,
            api_key: self.settings.api_key.clone(),
            cat_general: self.settings.cat_general,
            cat_anime: self.settings.cat_anime,
            cat_people: self.settings.cat_people,
            purity_sfw: self.settings.purity_sfw,
            purity_sketchy: self.settings.purity_sketchy,
            purity_nsfw: self.settings.purity_nsfw,
            sort_index: self.settings.sort_index,
            resolution_index: self.settings.resolution_index,
            ratio_index: self.settings.ratio_index,
        }
    }

    // scan_downloaded(): non-recursive *.jpg/*.jpeg/*.png, sorted by id.
    // Runs on a background thread; `DownloadedScanned` applies the result.
    fn scan_downloaded(&mut self) {
        let tx = self.tx.clone();
        let path = self.settings.download_path.clone();
        std::thread::spawn(move || {
            let map = scan_downloaded_map(&path);
            let _ = tx.send(Event::DownloadedScanned(map));
        });
    }

    fn apply_scanned(&mut self, map: BTreeMap<String, String>) {
        self.downloaded_files = map;
        for item in self.items.iter_mut() {
            item.local_path = self.downloaded_files.get(&item.wallpaper_id).cloned();
        }
    }

    fn download_dir(&self) -> PathBuf {
        let raw = settings::normalize_path(&self.settings.download_path);
        if raw.is_empty() { cache::default_download_dir() } else { PathBuf::from(raw) }
    }

    // search(query)
    fn search(&mut self, query: String) {
        let query = query.trim().to_string();
        self.query = query.clone();
        self.settings.last_query = query.clone();
        self.persist();
        self.page = 1;
        self.has_more = true;
        self.loading = true;
        self.search_token += 1;
        let token = self.search_token;

        if self.downloaded_mode {
            self.load_downloaded_items();
        } else {
            let q = self.effective_search(query, 1);
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                let res = api::search_wallpapers(&q, SEARCH_TIMEOUT_SECS);
                let ev = match res {
                    Some((items, meta)) => {
                        let last_page = meta.last_page; // original (meta or {}).get('last_page',1); no extra clamp
                        let has_more = !items.is_empty() && 1 < last_page;
                        Event::SearchDone { reset: true, items, has_more, token, notify_empty: true }
                    }
                    None => Event::SearchError { reset: true, token },
                };
                let _ = tx.send(ev);
                if let Some(c) = ctx { c.request_repaint(); }
            });
        }
    }

    // loadMore()
    fn load_more(&mut self) {
        if self.loading || !self.has_more || self.downloaded_mode {
            return;
        }
        self.page += 1;
        self.loading = true;
        let token = self.search_token;
        let q = self.effective_search(self.query.clone(), self.page);
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let page = q.page;
            let res = api::search_wallpapers(&q, SEARCH_TIMEOUT_SECS);
            let ev = match res {
                Some((items, meta)) => {
                    let last_page = meta.last_page; // original (meta or {}).get('last_page',1); no extra clamp
                    let has_more = !items.is_empty() && page < last_page;
                    Event::SearchDone { reset: false, items, has_more, token, notify_empty: false }
                }
                None => Event::SearchError { reset: false, token },
            };
            let _ = tx.send(ev);
            if let Some(c) = ctx { c.request_repaint(); }
        });
    }

    // Toggle the "Только скачанные обои" section.
    // Original QML: `backend.downloadedMode = checked; root.doSearch()`.
    // Original backend scans only at init and after saveTo; doSearch() loads the
    // already-indexed list in downloaded mode (no rescan).
    fn toggle_downloaded(&mut self) {
        self.downloaded_mode = !self.downloaded_mode;
        self.persist();
        let q = self.query.clone();
        self.search(q);
    }

    // _load_downloaded_items(): wallpaper_id + thumb=local + full + local_path; sorted by id; has_more=false.
    fn load_downloaded_items(&mut self) {
        let mut items = Vec::new();
        for (w_id, local_path) in self.downloaded_files.iter() {
            items.push(WallpaperItem {
                wallpaper_id: w_id.clone(),
                thumb_url: crate::models::local_uri(local_path),
                full_url: api::build_wallpaper_url(w_id, api::WALLPAPER_URL_DEFAULT_EXTENSION),
                path: String::new(),
                extension: String::new(),
                resolution: String::new(),
                width: 0,
                height: 0,
                colors: Vec::new(),
                tags: Vec::new(),
                local_path: Some(local_path.clone()),
            });
        }
        let token = self.search_token;
        let _ = self.tx.send(Event::SearchDone { reset: true, items, has_more: false, token, notify_empty: false });
    }

    fn on_search_done(&mut self, reset: bool, mut items: Vec<WallpaperItem>, has_more: bool, token: u64, notify_empty: bool) {
        if token != self.search_token {
            return;
        }
        for item in items.iter_mut() {
            item.local_path = self.downloaded_files.get(&item.wallpaper_id).cloned();
        }
        if reset {
            // Original shows "Ничего не найдено" only inside `_search_worker` (network
            // reset), never for `_load_downloaded_items`.
            if items.is_empty() && notify_empty {
                self.show_info("Ничего не найдено");
            }
            self.items = items;
        } else {
            self.items.extend(items);
        }
        self.has_more = has_more;
        self.loading = false;
    }

    // saveTo(url, wallpaper_id, destination="")
    fn save_to(&mut self, url: String, wallpaper_id: String, destination: String) {
        let download_path = self.download_dir();
        let scan_path = self.settings.download_path.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<String, String> {
                let local_path: PathBuf;
                if !destination.trim().is_empty() {
                    local_path = PathBuf::from(settings::normalize_path(&destination));
                } else {
                    let basename = {
                        let raw = url.rsplit('/').next().unwrap_or("");
                        if raw.is_empty() || !raw.contains('.') {
                            // {id}.{ext}; ext=lower(url suffix) or 'jpg'; only jpg|jpeg|png allowed
                            let mut ext = if url.contains('.') {
                                url.rsplit('.').next().unwrap_or("jpg").to_ascii_lowercase()
                            } else {
                                "jpg".to_string()
                            };
                            if !cache::is_image_ext(&ext) {
                                ext = "jpg".to_string();
                            }
                            format!("{wallpaper_id}.{ext}")
                        } else {
                            raw.to_string()
                        }
                    };
                    let dl = download_path;
                    std::fs::create_dir_all(&dl).map_err(|e| e.to_string())?;
                    local_path = dl.join(basename);
                }
                wallpaper::download_to(&url, &local_path, DOWNLOAD_TIMEOUT_SECS)?;
                wallpaper::write_sidecar(&local_path, &wallpaper_id);
                Ok(local_path.to_string_lossy().to_string())
            })();

            let ev = match result {
                Ok(path) => {
                    let scanned = scan_downloaded_map(&scan_path);
                    Event::Saved { path, error: String::new(), scanned: Some(scanned) }
                }
                Err(e) => Event::Saved { path: String::new(), error: e, scanned: None },
            };
            let _ = tx.send(ev);
            if let Some(c) = ctx { c.request_repaint(); }
        });
    }

    // setWallpaper(local_path)
    fn set_wallpaper(&mut self, local_path: String) {
        if local_path.is_empty() || !Path::new(&local_path).exists() {
            // backend emits `wallpaperSet`; FullImageView shows it in the status label.
            if let Some(fv) = self.full_view.as_mut() {
                fv.status = "Нет локального файла — сначала сохраните обои".to_string();
            }
            return;
        }
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            // original `setWallpaper` worker: success `Установлено успешно`; false
            // `Не удалось установить обои: нет портала или поддерживаемого окружения`;
            // exception `Ошибка установки обоев: {e}`. `Нет локального файла - сначала сохраните обои` above.
            let msg = match std::panic::catch_unwind(|| wallpaper::set_desktop_wallpaper(&local_path)) {
                Ok(true) => "Установлено успешно".to_string(),
                Ok(false) => "Не удалось установить обои: нет портала или поддерживаемого окружения".to_string(),
                Err(payload) => {
                    let e = payload
                        .downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .or_else(|| payload.downcast_ref::<String>().cloned())
                        .unwrap_or_default();
                    format!("Ошибка установки обоев: {e}")
                }
            };
            let _ = tx.send(Event::WallpaperSet(msg));
            if let Some(c) = ctx { c.request_repaint(); }
        });
    }

    // loadTags(wallpaper_id)
    fn load_tags(&mut self, wallpaper_id: String) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let names = api::get_wallpaper_tags(&wallpaper_id, INFO_LOAD_TIMEOUT_SECS);
            let _ = tx.send(Event::TagsLoaded { wallpaper_id, names });
            if let Some(c) = ctx { c.request_repaint(); }
        });
    }

    // searchByTag(tag)
    fn search_by_tag(&mut self, tag: String) {
        let tag = tag.trim().to_string();
        if tag.is_empty() {
            return;
        }
        self.query = tag.clone();
        self.full_view = None; // closeFull()
        self.search(tag); // doSearch()
    }

    // purity setter guards (backend puritySketchy/purityNsfw). The QML
    // `onToggled` always calls doSearch afterwards, even when the guard rejects.
    fn set_purity_sketchy(&mut self, value: bool) {
        if value && self.settings.api_key.is_empty() {
            self.show_info("Для Sketchy-контента нужен API-ключ (Настройки)");
            return;
        }
        self.settings.purity_sketchy = value;
        self.persist();
    }

    fn set_purity_nsfw(&mut self, value: bool) {
        if value && self.settings.api_key.is_empty() {
            self.show_info("Для NSFW-контента нужен API-ключ (Настройки)");
            return;
        }
        self.settings.purity_nsfw = value;
        self.persist();
    }

    fn request_image(&mut self, key: &str, source: &str, ctx: &egui::Context) {
        if self.textures.contains_key(key) || self.pending_images.contains(key) || self.failed_images.contains(key) {
            return;
        }
        self.pending_images.insert(key.to_string());
        let key = key.to_string();
        let source = source.to_string();
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let ev = match images::load_image_source(&source) {
                Some(image) => Event::ImageLoaded { key, image },
                None => Event::ImageFailed { key },
            };
            let _ = tx.send(ev);
            ctx2.request_repaint();
        });
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Event::SearchDone { reset, items, has_more, token, notify_empty } => self.on_search_done(reset, items, has_more, token, notify_empty),
                Event::SearchError { reset, token } => {
                    if token != self.search_token {
                        continue;
                    }
                    if reset {
                        self.items.clear();
                        self.show_info("Ошибка загрузки: проверьте подключение к интернету");
                    }
                    self.has_more = false;
                    self.loading = false;
                }
                Event::ImageLoaded { key, image } => {
                    self.pending_images.remove(&key);
                    let tex = ctx.load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
                    self.textures.insert(key, tex);
                }
                Event::ImageFailed { key } => {
                    self.pending_images.remove(&key);
                    self.failed_images.insert(key);
                }
                Event::TagsLoaded { wallpaper_id, names } => {
                    if let Some(fv) = self.full_view.as_mut() {
                        if fv.wallpaper_id == wallpaper_id {
                            fv.tags = names;
                            fv.tags_loaded = true;
                        }
                    }
                }
                Event::Saved { path, error, scanned } => {
                    if !path.is_empty() {
                        if let Some(map) = scanned {
                            self.apply_scanned(map); // original scan_downloaded after saved
                        } else {
                            self.scan_downloaded();
                        }
                        if let Some(fv) = self.full_view.as_mut() {
                            fv.local_path = path.clone();
                            fv.status = format!("Скачано: {path}");
                        }
                    } else if let Some(fv) = self.full_view.as_mut() {
                        fv.status = format!("Ошибка сохранения: {error}");
                    }
                }
                Event::WallpaperSet(msg) => {
                    // FullImageView.statusLabel only; Main.qml has no wallpaperSet handler.
                    if let Some(fv) = self.full_view.as_mut() {
                        fv.status = msg;
                    }
                }
                Event::DownloadedScanned(map) => self.apply_scanned(map),
                Event::AccentLoaded(accent) => {
                    self.system_accent = accent;
                    self.accent_refresh_pending = false;
                }
            }
        }
    }

    fn open_settings(&mut self) {
        self.settings_buf_api_key = self.settings.api_key.clone();
        self.settings_buf_download_path = self.settings.download_path.clone();
        self.settings_buf_columns = self.settings.columns_num() as i64;
        self.settings_open = true;
        self.settings_center_pending = true;
    }

    fn open_full(&mut self, id: String, full_url: String, local_path: String) {
        let status = if local_path.is_empty() { String::new() } else { format!("Скачано: {local_path}") };
        self.full_view = Some(FullView {
            wallpaper_id: id.clone(),
            full_url,
            local_path,
            tags: Vec::new(),
            tags_loaded: false,
            status,
        });
        self.full_center_pending = true;
        self.load_tags(id); // loadTags
    }
}

// ---------------------------------------------------------------------------
// eframe App
// ---------------------------------------------------------------------------

impl eframe::App for WallhavenApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.ctx.is_none() {
            self.ctx = Some(ctx.clone());
        }
        let dark = ctx.theme() == egui::Theme::Dark;
        let focused = ctx.input(|i| i.focused);
        let accent_changed = self.last_dark_theme.is_some_and(|last| last != dark);
        if (accent_changed || (focused && !self.main_was_focused))
            && crate::theme::system_theme_requested()
        {
            self.refresh_system_accent();
        }
        self.main_was_focused = focused;
        self.last_dark_theme = Some(dark);
        let theme = theme_for(&ctx, self.system_accent);
        apply_theme(&ctx, &theme);

        self.drain_events(&ctx);

        // initial search once window is ready (QML QTimer.singleShot(0, backend.search(...)))
        if self.pending_initial_search {
            self.pending_initial_search = false;
            let q = self.query.clone();
            self.search(q);
        }

        // always keep drawing (screenshot mode needs frames while not focused)
        ctx.request_repaint();

        // ---- header rows ----
        egui::Panel::top("header")
            .frame(egui::Frame::NONE.fill(theme.window))
            .show(ui, |ui| {
                ui.add_space(10.0);
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(16, 0))
                    .show(ui, |ui| {
                        // Row 1: nav left, search right, menu
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0; // RowLayout spacing: 12
                            // refresh
                            if icon_button(ui, Icon::Refresh, "Обновить", false, theme).clicked() {
                                let q = self.query.clone();
                                self.search(q);
                            }
                            // downloaded-only toggle
                            if icon_button(ui, Icon::Download, "Только скачанные обои", self.downloaded_mode, theme).clicked() {
                                self.toggle_downloaded();
                            }

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                // menu button
                                let menu = icon_button(ui, Icon::Menu, "Меню", false, theme);
                                egui::Popup::menu(&menu).show(|ui| {
                                    ui.set_min_width(190.0);
                                    // original burger menu: icon + label for both rows
                                    if menu_item(ui, Icon::Settings, "Настройки", theme).clicked() {
                                        self.open_settings();
                                        ui.close();
                                    }
                                    if menu_item(ui, Icon::About, "О программе", theme).clicked() {
                                        self.about_open = true;
                                        self.about_center_pending = true;
                                        ui.close();
                                    }
                                });

                                // search field + integrated buttons, pinned right.
                                // TextField preferredWidth 380, maximumWidth 460.
                                let mut trigger_search = false;
                                const SEARCH_WIDTH: f32 = 380.0;
                                const SEARCH_STROKE: f32 = 1.0;
                                const SEARCH_PAD_X: f32 = 6.0;
                                let search_inner = Vec2::new(
                                    SEARCH_WIDTH - SEARCH_PAD_X * 2.0 - SEARCH_STROKE * 2.0,
                                    TOOL_BUTTON_SIZE - SEARCH_STROKE * 2.0,
                                );
                                egui::Frame::NONE
                                    .fill(theme.base)
                                    .stroke(egui::Stroke::new(SEARCH_STROKE, theme.border_soft))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(6, 0))
                                    .show(ui, |ui| {
                                        ui.set_width(search_inner.x);
                                        ui.set_height(search_inner.y);
                                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                            if inline_icon_button(ui, Icon::Search, "Найти", theme).clicked() {
                                                trigger_search = true;
                                            }
                                            let clear_reserve = if self.query.is_empty() {
                                                0.0
                                            } else {
                                                22.0 + ui.spacing().item_spacing.x
                                            };
                                            let text_w = (ui.available_width() - clear_reserve).max(1.0);
                                            let resp = ui.add(
                                                egui::TextEdit::singleline(&mut self.query)
                                                    .hint_text("Поиск обоев (например, cyberpunk)…")
                                                    .desired_width(text_w)
                                                    .frame(egui::Frame::NONE),
                                            );
                                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                trigger_search = true;
                                            }
                                            if !self.query.is_empty() && inline_icon_button(ui, Icon::Clear, "Очистить", theme).clicked() {
                                                self.query.clear();
                                            }
                                        });
                                    });
                                if trigger_search {
                                    let q = self.query.clone();
                                    self.search(q);
                                }
                            });
                        });

                        ui.add_space(20.0); // two ToolBars: 10 + 10 bottom/top padding

                        // Row 2: segmented groups left, combos right — all at the same level.
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 16.0; // RowLayout spacing: 16
                            // categories
                            segmented(ui, theme, |ui| {
                                if chip(ui, "General", self.settings.cat_general, true, true, theme).clicked() {
                                    self.settings.cat_general = !self.settings.cat_general;
                                    self.persist();
                                    let q = self.query.clone(); self.search(q);
                                }
                                if chip(ui, "Anime", self.settings.cat_anime, true, false, theme).clicked() {
                                    self.settings.cat_anime = !self.settings.cat_anime;
                                    self.persist();
                                    let q = self.query.clone(); self.search(q);
                                }
                                if chip(ui, "People", self.settings.cat_people, false, false, theme).clicked() {
                                    self.settings.cat_people = !self.settings.cat_people;
                                    self.persist();
                                    let q = self.query.clone(); self.search(q);
                                }
                            });
                            // purity — SFW / Sketchy / NSFW at the same level as the other filters
                            segmented(ui, theme, |ui| {
                                if chip(ui, "SFW", self.settings.purity_sfw, true, true, theme).clicked() {
                                    self.settings.purity_sfw = !self.settings.purity_sfw;
                                    self.persist();
                                    let q = self.query.clone(); self.search(q);
                                }
                                if chip(ui, "Sketchy", self.settings.purity_sketchy, true, false, theme).clicked() {
                                    let v = !self.settings.purity_sketchy;
                                    self.set_purity_sketchy(v);
                                    // QML onToggled always runs doSearch, even when the guard rejects.
                                    let q = self.query.clone(); self.search(q);
                                }
                                if chip(ui, "NSFW", self.settings.purity_nsfw, false, false, theme).clicked() {
                                    let v = !self.settings.purity_nsfw;
                                    self.set_purity_nsfw(v);
                                    let q = self.query.clone(); self.search(q);
                                }
                            });

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                // ratio
                                combo(ui, "ratio", 120.0, &RATIO_LABELS, self.settings.ratio_index, |idx| {
                                    self.settings.ratio_index = idx; self.persist(); let q = self.query.clone(); self.search(q);
                                });
                                // resolution
                                combo(ui, "res", 130.0, &RESOLUTION_LABELS, self.settings.resolution_index, |idx| {
                                    self.settings.resolution_index = idx; self.persist(); let q = self.query.clone(); self.search(q);
                                });
                                // sort
                                combo(ui, "sort", 130.0, &SORT_OPTIONS, self.settings.sort_index, |idx| {
                                    self.settings.sort_index = idx; self.persist(); let q = self.query.clone(); self.search(q);
                                });
                            });
                        });
                    });
                ui.add_space(10.0);
                // cContent separator line under the second ToolBar.
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::ZERO, theme.content);
            });

        // ---- grid ----
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(theme.content)).show(ui, |ui| {
            let columns = self.settings.columns_num().max(MIN_COLUMNS);
            let avail_w = ui.available_width();
            let cell_w = (avail_w / columns as f32).floor().max(1.0); // cellWidth=floor(width/max(2,columns))
            let cell_h = (cell_w * CARD_ASPECT).floor().max(1.0); // cellHeight=floor(cellWidth*0.7)

            let scroll = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if self.items.is_empty() {
                    if self.loading {
                        ui.centered_and_justified(|ui| { ui.add(egui::Spinner::new()); });
                    } else {
                        ui.centered_and_justified(|ui| { ui.label(egui::RichText::new("Нет результатов").color(theme.placeholder)); });
                    }
                } else {
                    let total = self.items.len();
                    let mut idx = 0;
                    while idx < total {
                        let row_end = (idx + columns).min(total);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(0.0);
                            for i in idx..row_end {
                                let source = self.items[i].image_source();
                                if !source.is_empty() {
                                    self.request_image(&source, &source, &ctx);
                                }
                                let tex = self.textures.get(&source).cloned();
                                let state = if tex.is_some() {
                                    CardState::Ready
                                } else if self.failed_images.contains(&source) {
                                    CardState::Error
                                } else {
                                    CardState::Loading
                                };
                                let downloaded = self.items[i].is_downloaded();
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(cell_w, cell_h), egui::Sense::click());
                                draw_card(ui, rect, &self.items[i].wallpaper_id, tex.as_ref(), state, downloaded, resp.hovered(), theme);
                                if resp.clicked() {
                                    let id = self.items[i].wallpaper_id.clone();
                                    let full = self.items[i].full_url.clone();
                                    let local = self.items[i].local_path.clone().unwrap_or_default();
                                    self.open_full(id, full, local);
                                }
                            }
                        });
                        idx = row_end;
                    }
                    if self.loading {
                        ui.add(egui::Spinner::new());
                    }
                }
            });

            // infinite scroll + maybeLoadMore (page<last_page handled server-side; has_more flag)
            let at_end = scroll.content_size.y <= scroll.inner_rect.height() + 4.0
                || scroll.inner_rect.height() + scroll.state.offset().y >= scroll.content_size.y - 8.0;
            if self.has_more && !self.loading && !self.items.is_empty() && at_end {
                self.load_more();
            }
        });

        // ---- info bar (5s) ----
        if let Some((msg, when)) = self.info.clone() {
            if when.elapsed() > Duration::from_secs_f32(INFO_MESSAGE_SECS) {
                self.info = None;
            } else {
                egui::Area::new(egui::Id::new("infobar"))
                    .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -16.0))
                    .order(egui::Order::Foreground)
                    .show(&ctx, |ui| {
                        egui::Frame::NONE
                            .fill(theme.window)
                            .stroke(egui::Stroke::new(1.0, theme.border_soft))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_max_width(600.0_f32.min(ui.available_width() - 40.0));
                                ui.label(egui::RichText::new(msg).color(theme.text));
                            });
                    });
            }
        }

        // ---- full image view ----
        self.draw_full_view(&ctx, theme);

        // ---- settings dialog ----
        self.draw_settings(&ctx, theme);

        // ---- about dialog ----
        self.draw_about(&ctx, theme);

        // ---- screenshot (Craft Anything requirement; not in original) ----
        self.frames += 1;
        if !self.screenshot_requested && self.frames >= SCREENSHOT_FRAMES {
            if let Some(out) = self.screenshot_path.clone() {
                self.screenshot_requested = true;
                ctx.request_screenshot(move |image| {
                    images::save_screenshot_png(&image, &out);
                    std::process::exit(0);
                });
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Dialogs
// ---------------------------------------------------------------------------

impl WallhavenApp {
    fn draw_full_view(&mut self, ctx: &egui::Context, theme: Theme) {
        let Some(fv) = self.full_view.take() else {
            return;
        };
        const FULL_W: f32 = 1000.0;
        const FULL_H: f32 = 700.0;
        let has_local = !fv.local_path.is_empty();
        let title = format!("Wallhaven — ID: {}", fv.wallpaper_id); // FullImageView title

        // FullImageView.qml is a separate top-level resizable window (1000x700,
        // min 400x300). Center it once over the main window; keep its position
        // on subsequent opens and while the user moves it.
        let place_pending = self.full_center_pending;
        self.full_center_pending = false;
        let initial_position = if place_pending {
            self.full_position.or_else(|| {
                ctx.input(|i| {
                    i.viewport()
                        .inner_rect
                        .or(i.viewport().outer_rect)
                        .map(|r| {
                            egui::pos2(
                                r.center().x - FULL_W / 2.0,
                                r.center().y - FULL_H / 2.0,
                            )
                        })
                })
            })
        } else {
            self.full_position
        };

        let mut viewport = egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([FULL_W, FULL_H])
            .with_min_inner_size([400.0, 300.0])
            .with_resizable(true)
            .with_close_button(true);
        if let Some(pos) = initial_position {
            viewport = viewport.with_position(pos);
        }

        let mut do_close = false;
        let mut closed_by_tag = false;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("full_view"),
            viewport,
            |ui, _class| {
                let saved_rect = ui.ctx().input(|i| {
                    let vp = i.viewport();
                    if vp.close_requested() {
                        do_close = true;
                    }
                    vp.inner_rect.or(vp.outer_rect)
                });
                if let Some(rect) = saved_rect {
                    self.full_position = Some(rect.min);
                }

                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(theme.window).inner_margin(egui::Margin::same(16)))
                    .show_inside(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 12.0);
                        // image area (fullUrl, PreserveAspectFit, dark #111)
                        let img_key = fv.full_url.as_str();
                        self.request_image(img_key, img_key, ui.ctx());
                        let avail = ui.available_size();
                        let img_h = (avail.y - 140.0).max(100.0);
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(avail.x, img_h), egui::Sense::hover());
                        let painter = ui.painter_at(rect);
                        painter.rect_filled(rect, CornerRadius::same(12), FULL_VIEW_DARK);
                        if let Some(tex) = self.textures.get(img_key) {
                            let tex_size = tex.size_vec2();
                            let scale = (rect.width() / tex_size.x).min(rect.height() / tex_size.y);
                            let size = tex_size * scale;
                            let center = rect.center();
                            let img_rect = egui::Rect::from_center_size(center, size);
                            painter.image(tex.id(), img_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                        } else if self.failed_images.contains(img_key) {
                            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Не удалось загрузить изображение", egui::FontId::proportional(14.0), theme.text);
                        } else {
                            // loader: 48px translucent disc #55000000 + BusyIndicator
                            painter.circle_filled(rect.center(), 24.0, Color32::from_black_alpha(0x55));
                            let t = ui.input(|i| i.time);
                            paint_spinner(&painter, rect.center(), 11.0, t, theme.accent);
                        }

                        // status (opacity 0.8, ElideMiddle)
                        if !fv.status.is_empty() {
                            full_status_label(ui, &fv.status, theme);
                        } else if has_local {
                            full_status_label(ui, &format!("Скачано: {}", fv.local_path), theme);
                        }

                        // tags (clickable -> search by tag)
                        let mut clicked_tag: Option<String> = None;
                        if !fv.tags.is_empty() {
                            ui.scope(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    for t in &fv.tags {
                                        if tag_pill(ui, t, theme).clicked() {
                                            clicked_tag = Some(t.clone());
                                        }
                                    }
                                });
                            });
                        }
                        if let Some(t) = clicked_tag {
                            closed_by_tag = true;
                            self.search_by_tag(t);
                        }

                        // actions
                        ui.horizontal(|ui| {
                            // FullImageView: enabled: img.status === Image.Ready (full image loaded).
                            let save_enabled = self.textures.contains_key(img_key);
                            if accent_button(ui, "Сохранить", save_enabled, theme).clicked() {
                                self.save_to(fv.full_url.clone(), fv.wallpaper_id.clone(), String::new());
                            }
                            if accent_button(ui, "Установить обои", has_local, theme).clicked() {
                                self.set_wallpaper(fv.local_path.clone());
                            }
                            if ui.button("Открыть на сайте").clicked() {
                                wallpaper::open_in_browser(&fv.wallpaper_id);
                            }
                        });
                    });
            },
        );

        if !do_close && !closed_by_tag {
            self.full_view = Some(fv);
        }
    }

    fn draw_settings(&mut self, ctx: &egui::Context, theme: Theme) {
        if !self.settings_open {
            return;
        }
        const SETTINGS_W: f32 = 480.0;
        const SETTINGS_H: f32 = 360.0;
        let mut do_close = false;
        let mut do_save = false;

        // Center the new window once over the main window (original openFloating);
        // when reopened, keep the position where the user last left it.
        let place_pending = self.settings_center_pending;
        self.settings_center_pending = false;
        let initial_position = if place_pending {
            self.settings_position.or_else(|| {
                ctx.input(|i| {
                    i.viewport()
                        .inner_rect
                        .or(i.viewport().outer_rect)
                        .map(|r| {
                            egui::pos2(
                                r.center().x - SETTINGS_W / 2.0,
                                r.center().y - SETTINGS_H / 2.0,
                            )
                        })
                })
            })
        } else {
            self.settings_position
        };

        // Original SettingsDialog.qml: separate non-modal Top-Level Window,
        // title "Настройки", fixed 480x360, margins 20, spacing 14.
        let mut viewport = egui::ViewportBuilder::default()
            .with_title("Настройки")
            .with_inner_size([SETTINGS_W, SETTINGS_H])
            .with_min_inner_size([SETTINGS_W, SETTINGS_H])
            .with_max_inner_size([SETTINGS_W, SETTINGS_H])
            .with_resizable(false)
            .with_close_button(true)
            .with_minimize_button(false)
            .with_maximize_button(false);
        if let Some(pos) = initial_position {
            viewport = viewport.with_position(pos);
        }

        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("settings"),
            viewport,
            |ui, _class| {
                let saved_rect = ui.ctx().input(|i| {
                    let vp = i.viewport();
                    if vp.close_requested() {
                        do_close = true;
                    }
                    vp.inner_rect.or(vp.outer_rect)
                });
                if let Some(rect) = saved_rect {
                    self.settings_position = Some(rect.min);
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(theme.window).inner_margin(egui::Margin::same(20)))
                    .show_inside(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 14.0); // ColumnLayout spacing=14, RowLayout spacing=8
                        let panel_width = ui.available_width();

                        ui.label(egui::RichText::new("API Ключ (для NSFW/Sketchy):").color(theme.text)); // API Ключ (для NSFW/Sketchy):
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings_buf_api_key)
                                .hint_text("Вставьте ключ из wallhaven.cc")
                                .desired_width(panel_width)
                                .margin(egui::Margin::symmetric(12, 9)),
                        ); // padding 12/9

                        ui.label(egui::RichText::new("Папка для сохранения:").color(theme.text));
                        let row_width = ui.available_width();
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0; // RowLayout spacing=8
                            const BTN_W: f32 = 96.0;
                            let field_w = (row_width - BTN_W * 2.0 - 8.0 * 2.0).max(80.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.settings_buf_download_path)
                                    .hint_text("Не выбрана (по умолчанию: Загрузки/Wallhaven)")
                                    .desired_width(field_w)
                                    .margin(egui::Margin::symmetric(12, 9)),
                            );
                            if ui.add(egui::Button::new("Обзор…").min_size(Vec2::new(BTN_W, 36.0))).clicked() { // implicitWidth=96 height=36
                                let start = if self.settings_buf_download_path.is_empty() { settings::home_dir() } else { PathBuf::from(&self.settings_buf_download_path) };
                                if let Some(folder) = rfd::FileDialog::new().set_directory(start).set_title("Выберите папку для сохранения").pick_folder() {
                                    self.settings_buf_download_path = folder.to_string_lossy().to_string();
                                }
                            }
                            if ui.add(egui::Button::new("Очистить").min_size(Vec2::new(BTN_W, 36.0))).clicked() { // implicitWidth=96 height=36
                                self.settings_buf_download_path.clear();
                            }
                        });

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0; // RowLayout spacing=12
                            ui.label(egui::RichText::new("Колонок в сетке:").color(theme.text));
                            ui.add(egui::DragValue::new(&mut self.settings_buf_columns).range(MIN_SETTING_COLUMNS..=MAX_SETTING_COLUMNS)); // SpinBox 2..10
                        });

                        // Bottom-right buttons (ColumnLayout: spacer, then cancel + save).
                        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Max), |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                // AppButton cancel 100x36 + accent save 100x36, bottom-right
                                if ui.add(
                                    egui::Button::new(egui::RichText::new("Сохранить").color(theme.highlighted_text))
                                        .fill(theme.accent)
                                        .stroke(egui::Stroke::new(1.0, darken(theme.accent, 1.2)))
                                        .corner_radius(CornerRadius::same(4))
                                        .min_size(Vec2::new(100.0, 36.0)),
                                ).clicked() {
                                    do_save = true;
                                }
                                if ui.add(egui::Button::new("Отмена").min_size(Vec2::new(100.0, 36.0))).clicked() {
                                    do_close = true;
                                }
                            });
                        });
                    });
            },
        );

        if do_save {
            // apiKey setter strips whitespace
            self.settings.api_key = self.settings_buf_api_key.trim().to_string();
            let new_path = settings::normalize_path(&self.settings_buf_download_path);
            self.settings.download_path = new_path;
            self.settings.columns = self.settings_buf_columns.clamp(MIN_SETTING_COLUMNS, MAX_SETTING_COLUMNS).to_string();
            self.persist();
            self.scan_downloaded();
            // Original `backend.downloadPath = ...` always emits downloadPathChanged,
            // so `onDownloadPathChanged` re-searches on every Save (unless downloaded mode).
            if !self.downloaded_mode {
                let q = self.query.clone();
                self.search(q);
            }
            self.settings_open = false;
        } else if do_close {
            self.settings_open = false;
        }
    }

    fn draw_about(&mut self, ctx: &egui::Context, theme: Theme) {
        if !self.about_open {
            return;
        }
        const ABOUT_W: f32 = 420.0;
        const ABOUT_H: f32 = 280.0;
        if self.about_icon.is_none() {
            if let Some(image) = images::decode_image(include_bytes!("../assets/app-icon.png")) {
                self.about_icon = Some(ctx.load_texture(
                    "wallhaven_about_logo",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }

        let place_pending = self.about_center_pending;
        self.about_center_pending = false;
        let initial_position = if place_pending {
            self.about_position.or_else(|| {
                ctx.input(|i| {
                    i.viewport()
                        .inner_rect
                        .or(i.viewport().outer_rect)
                        .map(|r| {
                            egui::pos2(
                                r.center().x - ABOUT_W / 2.0,
                                r.center().y - ABOUT_H / 2.0,
                            )
                        })
                })
            })
        } else {
            self.about_position
        };

        // AboutDialog.qml: separate non-modal 420x280 window, margins 24,
        // spacing 16, cContent background, 96px app logo. Closing is via the
        // native titlebar button (no duplicate bottom button).
        let mut viewport = egui::ViewportBuilder::default()
            .with_title("О программе")
            .with_inner_size([ABOUT_W, ABOUT_H])
            .with_close_button(true)
            .with_minimize_button(false)
            .with_maximize_button(false);
        if let Some(pos) = initial_position {
            viewport = viewport.with_position(pos);
        }

        let mut do_close = false;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("about"),
            viewport,
            |ui, _class| {
                let saved_rect = ui.ctx().input(|i| {
                    let vp = i.viewport();
                    if vp.close_requested() {
                        do_close = true;
                    }
                    vp.inner_rect.or(vp.outer_rect)
                });
                if let Some(rect) = saved_rect {
                    self.about_position = Some(rect.min);
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(theme.content).inner_margin(egui::Margin::same(24)))
                    .show_inside(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 16.0);
                        ui.vertical_centered(|ui| {
                            if let Some(tex) = self.about_icon.as_ref() {
                                ui.add(egui::Image::new((tex.id(), Vec2::splat(96.0))));
                            }
                            ui.label(
                                egui::RichText::new("Wallhaven Viewer")
                                    .size(20.0)
                                    .strong()
                                    .color(theme.text),
                            );
                        });
                        ui.label(
                            egui::RichText::new("Просмотр и скачивание обоев с wallhaven.cc")
                                .color(theme.placeholder),
                        );
                        // Original ColumnLayout has a fillHeight spacer before the version block.
                        let reserve = 52.0;
                        ui.add_space((ui.available_height() - reserve).max(0.0));
                        ui.label(egui::RichText::new("Версия 5.0.0").color(theme.text));
                        ui.label(egui::RichText::new("© 2026 Wallhaven Viewer").color(theme.placeholder));
                    });
            },
        );
        if do_close {
            self.about_open = false;
        }
    }
}

/// FullImageView status Label: opacity 0.8 and middle elision when it does not fit.
fn full_status_label(ui: &mut egui::Ui, text: &str, theme: Theme) {
    let color = theme.text.gamma_multiply(0.8);
    let avail = ui.available_width().max(1.0);
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let full_w = ui
        .painter()
        .layout_no_wrap(text.to_string(), font_id.clone(), color)
        .size()
        .x;
    if full_w <= avail {
        ui.add(egui::Label::new(egui::RichText::new(text).color(color)));
        return;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    let mut best = String::from("…");
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let left = mid.div_ceil(2);
        let right = mid - left;
        let mut cand = String::new();
        cand.extend(chars.iter().take(left).copied());
        cand.push('…');
        cand.extend(chars.iter().skip(chars.len() - right).copied());
        let w = ui
            .painter()
            .layout_no_wrap(cand.clone(), font_id.clone(), color)
            .size()
            .x;
        if w <= avail {
            best = cand;
            lo = mid;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    ui.add(egui::Label::new(egui::RichText::new(best).color(color)).truncate());
}
