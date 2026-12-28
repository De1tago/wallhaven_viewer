//! Background-thread events delivered to the UI thread over a channel.

use eframe::egui::ColorImage;

use crate::models::WallpaperItem;

pub enum Event {
    SearchDone {
        reset: bool,
        items: Vec<WallpaperItem>,
        has_more: bool,
        token: u64,
        /// Network search resets show "Ничего не найдено"; downloaded-mode loads do not
        /// (original `_search_worker` only, not `_load_downloaded_items`).
        notify_empty: bool,
    },
    SearchError { reset: bool, token: u64 },
    ImageLoaded { key: String, image: ColorImage },
    ImageFailed { key: String },
    TagsLoaded { wallpaper_id: String, names: Vec<String> },
    Saved {
        path: String,
        error: String,
        scanned: Option<std::collections::BTreeMap<String, String>>,
    },
    WallpaperSet(String),
    DownloadedScanned(std::collections::BTreeMap<String, String>),
    AccentLoaded(eframe::egui::Color32),
}
