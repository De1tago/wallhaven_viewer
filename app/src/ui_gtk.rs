#![cfg(all(target_os = "linux", feature = "ui-gtk"))]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use gdk4::Texture;
use glib::Bytes;
use gtk4::gio;
use gtk4::gio::prelude::*;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, CssProvider, DropDown, Entry, FlowBox, IconSize, Image, InfoBar,
    Label, MenuButton, MessageType, Orientation, Overlay, Picture, PolicyType, ProgressBar,
    ResponseType, ScrolledWindow, SearchEntry, SelectionMode, Separator, SpinButton, StyleContext,
    Switch, ToggleButton, Window,
};
use libadwaita as adw;
use libadwaita::prelude::*;
use libadwaita::{Application, ApplicationWindow};

use crate::api::{
    self, SearchQuery, DOWNLOAD_TIMEOUT_SECS, INFO_TIMEOUT_SECS, RATIO_OPTIONS,
    RESOLUTION_OPTIONS, SEARCH_TIMEOUT_SECS, SORT_OPTIONS, WALLPAPER_URL_DEFAULT_EXTENSION,
};
use crate::cache;
use crate::images;
use crate::layout::{DEFAULT_COLUMNS, MAX_SETTING_COLUMNS, MIN_SETTING_COLUMNS};
use crate::models::{WallpaperInfo, WallpaperItem};
use crate::settings::{self, Settings};
use crate::wallpaper;

/// Original `data/css/style.css`, embedded verbatim.
const APP_CSS: &str = r#"/*
 * Общие стили для Wallhaven Viewer
 */

/* Стили для кнопок-миниатюр */
.thumbnail {
    border-radius: 6px;
    padding: 0; /* Убираем стандартный отступ кнопки */
    transition: 200ms cubic-bezier(0.25, 0.46, 0.45, 0.94);
    box-shadow: none;
}

.thumbnail:hover {
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.2);
    transform: scale(1.02);
}

.thumbnail GtkPicture {
    border-radius: 6px;
}

/* Стили для заглушки (скелета) */
.skeleton {
    background-color: @theme_bg_color;
/*    opacity: 0.8;*/
}

.skeleton AdwSpinner {
    color: @accent_bg_color;
}
/* Стили для скачанных обоев */
.downloaded {
/* Используем @accent_bg_color для системной обводки */
    border: 2px solid @accent_bg_color;
    border-radius: 6px;
}

/* Стиль для значка "Скачано" на миниатюрах */
.download-indicator {
/* Системный цвет текста для акцента (обычно белый) */
    color: @accent_fg_color;            /* Цвет текста на акценте */
    background-color: @accent_bg_color; /* Фон акцента */
    padding: 4px;
    border-radius: 4px;
}
/* Стили для InfoBar */
.error {
    background-color: @error_bg_color;
    color: @error_fg_color;
    border-radius: 8px;
    padding: 10px;
}

/* Стили для HeaderBar */
GtkHeaderBar {
    padding-left: 10px;
    padding-right: 10px;
    border-bottom: 1px solid @borders;
}

/* Стили для кнопок-тегов (pill) */
.pill {
    border-radius: 20px;
    padding: 6px 12px;
    background-color: @theme_bg_color;
    border: 1px solid @borders;
    color: @theme_fg_color;
}

.pill:hover {
    background-color: @accent_bg_color;
    color: @accent_fg_color;
}

.pill:active {
    background-color: @accent_bg_color;
}

/* Небольшие скругления у сгруппированных кнопок фильтров */
.round-linked.linked > button:first-child {
    border-top-left-radius: 6px;
    border-bottom-left-radius: 6px;
}

.round-linked.linked > button:last-child {
    border-top-right-radius: 6px;
    border-bottom-right-radius: 6px;
}"#;

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/app-icon.png");

#[derive(Clone)]
struct UiRefs {
    window: ApplicationWindow,
    entry: SearchEntry,
    flowbox: FlowBox,
    scrolled: ScrolledWindow,
    infobar: InfoBar,
    infobar_label: Label,
    btn_general: ToggleButton,
    btn_anime: ToggleButton,
    btn_people: ToggleButton,
    btn_sfw: ToggleButton,
    btn_sketchy: ToggleButton,
    btn_nsfw: ToggleButton,
    res_dropdown: DropDown,
    ratio_dropdown: DropDown,
    sort_dropdown: DropDown,
    bottom_spinner: adw::Spinner,
    btn_downloaded: ToggleButton,
}

struct CardWidgets {
    button: Button,
    indicator: Option<Image>,
    wallpaper_id: String,
    full_url: String,
    local_path: Option<String>,
}

struct CardSpec {
    thumb_url: Option<String>,
    full_url: String,
    wallpaper_id: String,
    local_path: Option<String>,
}

enum Msg {
    SearchDone {
        token: u64,
        page: i64,
        items: Vec<WallpaperItem>,
        has_more: bool,
    },
    SearchError {
        token: u64,
    },
    ThumbLoaded {
        key: u64,
        bytes: Option<Vec<u8>>,
    },
    FullLocalLoaded {
        full_id: u64,
        result: Result<FullLocalData, String>,
    },
    FullRemoteInfo {
        full_id: u64,
        meta: Option<serde_json::Value>,
        tags: Vec<serde_json::Value>,
        resolution: String,
    },
    FullProgress {
        full_id: u64,
        fraction: f64,
        percent: i32,
    },
    FullRemoteImage {
        full_id: u64,
        bytes: Option<Vec<u8>>,
    },
}

struct FullLocalData {
    bytes: Vec<u8>,
    meta: Option<serde_json::Value>,
    tags: Vec<serde_json::Value>,
    resolution: String,
    /// True when the original Python code managed to assign `self._meta_info`
    /// before the `self.save_btn.set_label("Скачано")` line. If it stays unset
    /// (missing/unparseable sidecar and failed API lookup), the original raises
    /// AttributeError in `__init__` and keeps the icon-only save button.
    meta_attr_set: bool,
}

struct State {
    settings: Settings,
    downloaded_files: BTreeMap<String, String>,
    cards: HashMap<u64, CardWidgets>,
    card_counter: u64,
    current_page: i64,
    current_query: String,
    is_loading: bool,
    has_more_pages: bool,
    is_downloaded_mode: bool,
    search_token: u64,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    dialogs: Vec<(u64, Window)>,
    dialog_seq: u64,
    full_window: Option<FullWindow>,
    full_seq: u64,
}

type AppRef = Rc<RefCell<State>>;

pub fn run(_screenshot: Option<PathBuf>) -> Result<(), String> {
    let app = Application::builder()
        .application_id("cc.wallhaven.Viewer")
        .build();
    let window_holder: Rc<RefCell<Option<ApplicationWindow>>> = Rc::new(RefCell::new(None));
    app.connect_activate(move |app| {
        register_app_icon();
        let mut slot = window_holder.borrow_mut();
        if slot.is_none() {
            *slot = Some(build_ui(app));
        }
        if let Some(win) = slot.as_ref() {
            win.present();
        }
    });
    // run_with_args blocks; exit code 0 is success.
    let code = app.run_with_args::<&str>(&[]);
    if code == glib::ExitCode::SUCCESS {
        Ok(())
    } else {
        Err(format!("GTK app exited with code {:?}", code))
    }
}

/// Original registers the folder containing `cc.wallhaven.Viewer.png` in the
/// GTK icon theme before opening the About window. We materialize the bundled
/// icon under that name in the cache folder and register it.
fn register_app_icon() {
    if let Some(cache_dir) = cache::cache_dir() {
        // Both layouts: original loose file in the search path and standard
        // hicolor theme layout so GtkIconTheme resolves the short icon name.
        let loose = cache_dir.join("cc.wallhaven.Viewer.png");
        if !loose.exists() {
            let _ = std::fs::write(&loose, APP_ICON_PNG);
        }
        let apps_dir = cache_dir.join("hicolor/256x256/apps");
        let themed = apps_dir.join("cc.wallhaven.Viewer.png");
        if !themed.exists() {
            let _ = std::fs::create_dir_all(&apps_dir);
            let _ = std::fs::write(&themed, APP_ICON_PNG);
        }
        if let Some(display) = gdk4::Display::default() {
            gtk4::IconTheme::for_display(&display).add_search_path(&cache_dir);
        }
    }
    Window::set_default_icon_name("cc.wallhaven.Viewer");
}

fn effective_columns(settings: &Settings) -> i64 {
    (settings.columns_num() as i64).max(1)
}

fn thumbnail_size(cols: i64, win_width: i32) -> (i32, i32) {
    let cols = cols.max(1) as f64;
    let win_width = if win_width <= 1 { 1200 } else { win_width };
    let available_width = win_width - 40;
    let mut target_width = (available_width as f64 / cols).floor() as i32 - 15;
    if target_width < 50 {
        target_width = 50;
    }
    let target_height = (target_width as f64 * 0.66) as i32;
    (target_width, target_height)
}

fn current_thumbnail_size(st: &AppRef, r: &UiRefs) -> (i32, i32) {
    let cols = effective_columns(&st.borrow().settings);
    thumbnail_size(cols, r.window.width())
}

fn show_infobar(r: &UiRefs, message: &str) {
    r.infobar_label.set_text(message);
    r.infobar.set_visible(true);
    let bar = r.infobar.clone();
    glib::timeout_add_seconds_local_once(5, move || {
        bar.set_visible(false);
    });
}

fn update_grid_columns(r: &UiRefs, cols: i64) {
    let cols = cols.max(1) as u32;
    r.flowbox.set_min_children_per_line(cols);
    r.flowbox.set_max_children_per_line(cols);
}

fn build_ui(app: &Application) -> ApplicationWindow {
    let (tx, rx) = mpsc::channel::<Msg>();
    let settings = settings::load_settings();
    std::thread::spawn(|| {
        cache::clean_cache(cache::CACHE_MAX_AGE_DAYS, Some(cache::CACHE_MAX_TOTAL_MB))
    });

    let provider = CssProvider::new();
    provider.load_from_data(APP_CSS);
    if let Some(display) = gdk4::Display::default() {
        StyleContext::add_provider_for_display(&display, &provider, 600);
    }

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Wallhaven Viewer")
        .default_width(1200)
        .default_height(850)
        .build();
    window.set_icon_name(Some("cc.wallhaven.Viewer"));

    // root GtkBox (original) -> GtkOverlay -> main_vbox + infobar overlay
    let root = GtkBox::new(Orientation::Horizontal, 0);
    let overlay = Overlay::new();
    overlay.set_hexpand(true);
    overlay.set_vexpand(true);
    root.append(&overlay);

    let main_vbox = GtkBox::new(Orientation::Vertical, 0);
    main_vbox.set_hexpand(true);
    main_vbox.set_vexpand(true);

    // ---- AdwHeaderBar ----
    let header_bar = adw::HeaderBar::new();
    header_bar.set_show_end_title_buttons(true);

    let menu_btn = MenuButton::new();
    menu_btn.set_icon_name("open-menu-symbolic");
    menu_btn.set_tooltip_text(Some("Меню"));
    header_bar.pack_end(&menu_btn);
    main_vbox.append(&header_bar);

    // ---- top toolbar ----
    let top_toolbar = GtkBox::new(Orientation::Horizontal, 10);
    top_toolbar.set_margin_start(10);
    top_toolbar.set_margin_end(10);
    top_toolbar.set_margin_top(10);
    top_toolbar.set_margin_bottom(5);

    let btn_search = Button::from_icon_name("view-refresh-symbolic");
    btn_search.set_tooltip_text(Some("Обновить поиск"));

    let entry = SearchEntry::new();
    entry.set_placeholder_text(Some("Поиск (оставьте пустым для топа)..."));
    entry.set_hexpand(true);
    entry.set_text(&settings.last_query);

    let btn_downloaded = ToggleButton::with_label("Скачанные");
    btn_downloaded.set_icon_name("folder-download-symbolic");

    top_toolbar.append(&btn_search);
    top_toolbar.append(&entry);
    top_toolbar.append(&btn_downloaded);
    main_vbox.append(&top_toolbar);

    main_vbox.append(&Separator::new(Orientation::Horizontal));

    // ---- filters ----
    let filters_box = GtkBox::new(Orientation::Horizontal, 15);
    filters_box.set_halign(Align::Center);
    filters_box.set_margin_start(15);
    filters_box.set_margin_end(15);
    filters_box.set_margin_top(10);
    filters_box.set_margin_bottom(10);

    let cat_box = GtkBox::new(Orientation::Horizontal, 0);
    cat_box.add_css_class("linked");
    cat_box.add_css_class("round-linked");
    let btn_general = ToggleButton::with_label("General");
    let btn_anime = ToggleButton::with_label("Anime");
    let btn_people = ToggleButton::with_label("People");
    btn_general.set_active(settings.cat_general);
    btn_anime.set_active(settings.cat_anime);
    btn_people.set_active(settings.cat_people);
    cat_box.append(&btn_general);
    cat_box.append(&btn_anime);
    cat_box.append(&btn_people);

    let purity_box = GtkBox::new(Orientation::Horizontal, 0);
    purity_box.add_css_class("linked");
    purity_box.add_css_class("round-linked");
    let btn_sfw = ToggleButton::with_label("SFW");
    let btn_sketchy = ToggleButton::with_label("Sketchy");
    let btn_nsfw = ToggleButton::with_label("NSFW");
    btn_sfw.set_active(settings.purity_sfw);
    btn_sketchy.set_active(settings.purity_sketchy);
    btn_nsfw.set_active(settings.purity_nsfw);
    purity_box.append(&btn_sfw);
    purity_box.append(&btn_sketchy);
    purity_box.append(&btn_nsfw);

    let res_labels: Vec<&str> = RESOLUTION_OPTIONS.iter().map(|(label, _)| *label).collect();
    let res_dropdown = DropDown::from_strings(&res_labels);
    let res_idx = settings.resolution_index.min(RESOLUTION_OPTIONS.len().saturating_sub(1));
    res_dropdown.set_selected(res_idx as u32);

    let ratio_labels: Vec<&str> = RATIO_OPTIONS.iter().map(|(label, _)| *label).collect();
    let ratio_dropdown = DropDown::from_strings(&ratio_labels);
    let ratio_idx = settings.ratio_index.min(RATIO_OPTIONS.len().saturating_sub(1));
    ratio_dropdown.set_selected(ratio_idx as u32);

    let sort_dropdown = DropDown::from_strings(&SORT_OPTIONS);
    let sort_idx = settings.sort_index.min(SORT_OPTIONS.len().saturating_sub(1));
    sort_dropdown.set_selected(sort_idx as u32);

    filters_box.append(&cat_box);
    filters_box.append(&purity_box);
    filters_box.append(&Label::new(Some("Разрешение:")));
    filters_box.append(&res_dropdown);
    filters_box.append(&Label::new(Some("Соотношение:")));
    filters_box.append(&ratio_dropdown);
    filters_box.append(&Label::new(Some("Сортировка:")));
    filters_box.append(&sort_dropdown);

    let filters_scrolled = ScrolledWindow::new();
    filters_scrolled.set_min_content_height(50);
    filters_scrolled.set_vscrollbar_policy(PolicyType::Never);
    filters_scrolled.set_hscrollbar_policy(PolicyType::Automatic);
    filters_scrolled.set_vexpand(false);
    filters_scrolled.set_child(Some(&filters_box));
    main_vbox.append(&filters_scrolled);

    main_vbox.append(&Separator::new(Orientation::Horizontal));

    // ---- grid ----
    let content_box = GtkBox::new(Orientation::Vertical, 20);
    content_box.set_margin_top(10);
    content_box.set_margin_bottom(10);
    content_box.set_margin_start(10);
    content_box.set_margin_end(10);

    let flowbox = FlowBox::new();
    flowbox.set_valign(Align::Start);
    flowbox.set_halign(Align::Fill);
    flowbox.set_hexpand(true);
    flowbox.set_column_spacing(10);
    flowbox.set_row_spacing(10);
    flowbox.set_selection_mode(SelectionMode::None);
    flowbox.set_homogeneous(true);
    update_grid_columns_raw(&flowbox, effective_columns(&settings));
    content_box.append(&flowbox);

    let bottom_spinner = adw::Spinner::new();
    bottom_spinner.set_width_request(32);
    bottom_spinner.set_height_request(32);
    bottom_spinner.set_halign(Align::Center);
    content_box.append(&bottom_spinner);

    let scrolled = ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    scrolled.set_child(Some(&content_box));
    main_vbox.append(&scrolled);

    overlay.set_child(Some(&main_vbox));

    // ---- InfoBar overlay ----
    let infobar = InfoBar::new();
    infobar.set_visible(false);
    infobar.set_halign(Align::Center);
    infobar.set_valign(Align::Start);
    infobar.set_margin_top(20);
    infobar.add_css_class("error");
    let infobar_label = Label::new(None);
    infobar.add_child(&infobar_label);
    let infobar_close = Button::with_label("Закрыть");
    infobar.add_action_widget(&infobar_close, ResponseType::Close);
    overlay.add_overlay(&infobar);

    window.set_content(Some(&root));

    let st: AppRef = Rc::new(RefCell::new(State {
        settings,
        downloaded_files: BTreeMap::new(),
        cards: HashMap::new(),
        card_counter: 0,
        current_page: 1,
        current_query: String::new(),
        is_loading: false,
        has_more_pages: true,
        is_downloaded_mode: false,
        search_token: 0,
        tx,
        rx,
        dialogs: Vec::new(),
        dialog_seq: 0,
        full_window: None,
        full_seq: 0,
    }));

    let refs = UiRefs {
        window: window.clone(),
        entry: entry.clone(),
        flowbox: flowbox.clone(),
        scrolled: scrolled.clone(),
        infobar: infobar.clone(),
        infobar_label: infobar_label.clone(),
        btn_general: btn_general.clone(),
        btn_anime: btn_anime.clone(),
        btn_people: btn_people.clone(),
        btn_sfw: btn_sfw.clone(),
        btn_sketchy: btn_sketchy.clone(),
        btn_nsfw: btn_nsfw.clone(),
        res_dropdown: res_dropdown.clone(),
        ratio_dropdown: ratio_dropdown.clone(),
        sort_dropdown: sort_dropdown.clone(),
        bottom_spinner: bottom_spinner.clone(),
        btn_downloaded: btn_downloaded.clone(),
    };

    // Menu actions: win.preferences / win.about
    let action_group = gio::SimpleActionGroup::new();
    let act_preferences = gio::SimpleAction::new("preferences", None);
    {
        let stc = st.clone();
        let rc = refs.clone();
        act_preferences.connect_activate(move |_, _| {
            show_settings_dialog(stc.clone(), rc.clone());
        });
    }
    action_group.add_action(&act_preferences);
    let act_about = gio::SimpleAction::new("about", None);
    {
        let stc = st.clone();
        let rc = refs.clone();
        act_about.connect_activate(move |_, _| {
            show_about_dialog(stc.clone(), rc.clone());
        });
    }
    action_group.add_action(&act_about);
    window.insert_action_group("win", Some(&action_group));
    let menu = gio::Menu::new();
    menu.append(Some("Настройки"), Some("win.preferences"));
    menu.append(Some("О приложении"), Some("win.about"));
    menu_btn.set_menu_model(Some(&menu));

    // ---- wire actions ----
    {
        let stc = st.clone();
        let rc = refs.clone();
        btn_search.connect_clicked(move |_| on_search_clicked(stc.clone(), rc.clone()));
    }
    {
        let stc = st.clone();
        let rc = refs.clone();
        entry.connect_activate(move |_| on_search_clicked(stc.clone(), rc.clone()));
    }
    {
        let stc = st.clone();
        let rc = refs.clone();
        btn_downloaded.connect_clicked(move |btn| {
            on_downloaded_toggle(stc.clone(), rc.clone(), btn.is_active());
        });
    }
    {
        let bar = infobar.clone();
        infobar_close.connect_clicked(move |_| bar.set_visible(false));
    }
    for btn in [&btn_sketchy, &btn_nsfw] {
        let stc = st.clone();
        let rc = refs.clone();
        btn.connect_clicked(move |btn| {
            on_purity_clicked(stc.clone(), rc.clone(), btn);
        });
    }
    for dd in [&res_dropdown, &ratio_dropdown, &sort_dropdown] {
        let stc = st.clone();
        let rc = refs.clone();
        dd.connect_selected_notify(move |_| {
            on_filter_changed(stc.clone(), rc.clone());
        });
    }

    // original MainWindow.close-request -> application.quit()
    window.connect_close_request(|win| {
        if let Some(app) = win.application() {
            app.quit();
        }
        glib::Propagation::Proceed
    });

    // notify::default-width -> idle check_if_can_load_next_page
    {
        let stc = st.clone();
        let rc = refs.clone();
        window.connect_notify_local(Some("default-width"), move |_, _| {
            let st2 = stc.clone();
            let rc2 = rc.clone();
            glib::idle_add_local_once(move || {
                check_if_can_load_next_page(st2, rc2);
            });
        });
    }

    // vadjustment value-changed -> on_scroll_changed
    {
        let stc = st.clone();
        let rc = refs.clone();
        let adj = scrolled.vadjustment();
        adj.connect_value_changed(move |adj| {
            on_scroll_changed(stc.clone(), rc.clone(), adj);
        });
    }

    // message pump (50 ms)
    {
        let stc = st.clone();
        let rc = refs.clone();
        glib::timeout_add_local(Duration::from_millis(50), move || {
            drain_messages(stc.clone(), rc.clone());
            glib::ControlFlow::Continue
        });
    }

    // original constructor: scan downloaded wallpapers, then start search
    drag_scan_and_initial_search(st.clone(), refs.clone());

    window
}

fn update_grid_columns_raw(flowbox: &FlowBox, cols: i64) {
    let cols = cols.max(1) as u32;
    flowbox.set_min_children_per_line(cols);
    flowbox.set_max_children_per_line(cols);
}

fn drag_scan_and_initial_search(st: AppRef, r: UiRefs) {
    scan_downloaded_wallpapers(&st, &r);
    let q = st.borrow().settings.last_query.clone();
    start_new_search(st, r, &q);
}

fn merge_ui_search_into(settings: &mut Settings, r: &UiRefs) {
    settings.last_query = r.entry.text().trim().to_string();
    settings.cat_general = r.btn_general.is_active();
    settings.cat_anime = r.btn_anime.is_active();
    settings.cat_people = r.btn_people.is_active();
    settings.purity_sfw = r.btn_sfw.is_active();
    settings.purity_sketchy = r.btn_sketchy.is_active();
    settings.purity_nsfw = r.btn_nsfw.is_active();
    settings.sort_index = r.sort_dropdown.selected() as usize;
    settings.resolution_index = r.res_dropdown.selected() as usize;
    settings.ratio_index = r.ratio_dropdown.selected() as usize;
}

fn save_current_ui_state(st: &AppRef, r: &UiRefs) {
    let mut s = st.borrow_mut();
    merge_ui_search_into(&mut s.settings, r);
    settings::save_settings(&s.settings);
}

fn on_search_clicked(st: AppRef, r: UiRefs) {
    let query = r.entry.text().trim().to_string();
    save_current_ui_state(&st, &r);
    start_new_search(st, r, &query);
}

fn on_filter_changed(st: AppRef, r: UiRefs) {
    save_current_ui_state(&st, &r);
    let query = r.entry.text().trim().to_string();
    start_new_search(st, r, &query);
}

fn on_purity_clicked(st: AppRef, r: UiRefs, btn: &ToggleButton) {
    let no_key = st.borrow().settings.api_key.is_empty();
    if btn.is_active() && no_key {
        show_settings_dialog(st.clone(), r.clone());
        btn.set_active(false);
    }
    on_filter_changed(st, r);
}

fn on_downloaded_toggle(st: AppRef, r: UiRefs, active: bool) {
    r.entry.set_sensitive(!active);
    let query = {
        let mut s = st.borrow_mut();
        s.is_downloaded_mode = active;
        if active {
            s.current_query = String::new();
        } else {
            s.current_query = s.settings.last_query.clone();
        }
        s.current_query.clone()
    };
    if active {
        show_infobar(&r, "Отображаются только скачанные обои. Фильтры временно отключены.");
    }
    start_new_search(st, r, &query);
}

fn scan_downloaded_wallpapers(st: &AppRef, r: &UiRefs) {
    let download_path = {
        let mut s = st.borrow_mut();
        s.downloaded_files.clear();
        s.settings.download_path.clone()
    };
    let trimmed = settings::normalize_path(&download_path);
    let dir = PathBuf::from(download_path.trim());
    if trimmed.is_empty() || !dir.is_dir() {
        show_infobar(r, "Папка для загрузок не задана или не существует");
        return;
    }
    let mut entries: Vec<(u8, String, PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("");
            let group = match ext {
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
    }
    entries.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let mut s = st.borrow_mut();
    for (_, name, path) in entries {
        let w_id = cache::extract_wallpaper_id(&name);
        if !w_id.is_empty() {
            s.downloaded_files
                .insert(w_id, path.to_string_lossy().to_string());
        }
    }
}

fn refresh_downloaded_state_in_ui(st: &AppRef) {
    let downloaded = st.borrow().downloaded_files.clone();
    let mut s = st.borrow_mut();
    for cw in s.cards.values_mut() {
        if let Some(path) = downloaded.get(&cw.wallpaper_id) {
            cw.button.add_css_class("downloaded");
            cw.local_path = Some(path.clone());
            if let Some(ind) = cw.indicator.as_ref() {
                ind.set_visible(true);
            }
        } else {
            cw.button.remove_css_class("downloaded");
            cw.local_path = None;
            if let Some(ind) = cw.indicator.as_ref() {
                ind.set_visible(false);
            }
        }
    }
}

fn start_new_search(st: AppRef, r: UiRefs, query: &str) {
    let token = {
        let mut s = st.borrow_mut();
        s.current_page = 1;
        s.current_query = query.to_string();
        s.has_more_pages = !s.is_downloaded_mode;
        s.search_token += 1;
        s.cards.clear();
        s.search_token
    };
    r.infobar.set_visible(false);
    while let Some(child) = r.flowbox.first_child() {
        r.flowbox.remove(&child);
    }
    load_wallpapers(st, r, query, 1, token);
}

fn load_wallpapers(st: AppRef, r: UiRefs, query: &str, page: i64, token: u64) {
    {
        let mut s = st.borrow_mut();
        s.is_loading = true;
        if s.is_downloaded_mode {
            r.bottom_spinner.set_visible(false);
            let items: Vec<CardSpec> = s
                .downloaded_files
                .iter()
                .map(|(w_id, local_path)| CardSpec {
                    thumb_url: None,
                    full_url: api::build_wallpaper_url(w_id, WALLPAPER_URL_DEFAULT_EXTENSION),
                    wallpaper_id: w_id.clone(),
                    local_path: Some(local_path.clone()),
                })
                .collect();
            drop(s);
            create_placeholders_and_load(st.clone(), r.clone(), items);
            finish_loading_page(st, r, false, token);
            return;
        }
    }
    if page > 1 {
        r.bottom_spinner.set_visible(true);
    }
    let eff_settings = {
        let mut eff = st.borrow().settings.clone();
        merge_ui_search_into(&mut eff, &r);
        eff
    };
    let tx = st.borrow().tx.clone();
    let query_owned = query.to_string();
    std::thread::spawn(move || {
        let sq = SearchQuery {
            query: query_owned,
            page,
            api_key: eff_settings.api_key,
            cat_general: eff_settings.cat_general,
            cat_anime: eff_settings.cat_anime,
            cat_people: eff_settings.cat_people,
            purity_sfw: eff_settings.purity_sfw,
            purity_sketchy: eff_settings.purity_sketchy,
            purity_nsfw: eff_settings.purity_nsfw,
            sort_index: eff_settings.sort_index,
            resolution_index: eff_settings.resolution_index,
            ratio_index: eff_settings.ratio_index,
        };
        match api::search_wallpapers(&sq, SEARCH_TIMEOUT_SECS) {
            Some((items, meta)) => {
                let has_more = page < meta.last_page;
                let _ = tx.send(Msg::SearchDone {
                    token,
                    page,
                    items,
                    has_more,
                });
            }
            None => {
                let _ = tx.send(Msg::SearchError { token });
            }
        }
    });
}

fn load_next_page(st: &AppRef, r: &UiRefs) {
    let (query, page, token) = {
        let mut s = st.borrow_mut();
        s.current_page += 1;
        let page = s.current_page;
        (s.current_query.clone(), page, s.search_token)
    };
    load_wallpapers(st.clone(), r.clone(), &query, page, token);
}

fn finish_loading_page(st: AppRef, r: UiRefs, has_more: bool, token: u64) {
    {
        let mut s = st.borrow_mut();
        if s.search_token != token {
            return;
        }
        s.is_loading = false;
        s.has_more_pages = has_more;
    }
    r.bottom_spinner.set_visible(false);
    let st2 = st.clone();
    let rc = r.clone();
    glib::idle_add_local_once(move || {
        check_if_can_load_next_page(st2, rc);
    });
}

fn check_if_can_load_next_page(st: AppRef, r: UiRefs) -> bool {
    {
        let s = st.borrow();
        if s.is_loading || !s.has_more_pages || s.is_downloaded_mode {
            return false;
        }
    }
    let adj = r.scrolled.vadjustment();
    let current_pos = adj.value() + adj.page_size();
    let max_height = adj.upper();
    if max_height > adj.page_size() {
        let (_, thumb_h) = current_thumbnail_size(&st, &r);
        let row_height = (thumb_h + 10) as f64;
        if max_height - current_pos < row_height {
            load_next_page(&st, &r);
            return true;
        }
    } else if r.flowbox.first_child().is_some() {
        load_next_page(&st, &r);
        return true;
    }
    false
}

fn on_scroll_changed(st: AppRef, r: UiRefs, adj: &gtk4::Adjustment) {
    {
        let stc = st.clone();
        let rc = r.clone();
        glib::idle_add_local_once(move || {
            check_if_can_load_next_page(stc, rc);
        });
    }
    {
        let s = st.borrow();
        if s.is_loading || !s.has_more_pages || s.is_downloaded_mode {
            return;
        }
    }
    let (_, thumb_h) = current_thumbnail_size(&st, &r);
    let row_height = (thumb_h + 10) as f64;
    let current_pos = adj.value() + adj.page_size();
    let max_height = adj.upper();
    if max_height - current_pos < row_height * 1.5 {
        load_next_page(&st, &r);
    }
}

fn create_placeholders_and_load(st: AppRef, r: UiRefs, items: Vec<CardSpec>) {
    let (target_width, target_height) = current_thumbnail_size(&st, &r);
    for spec in items {
        let btn = Button::new();
        btn.set_size_request(-1, target_height);
        btn.set_hexpand(true);
        btn.set_margin_start(5);
        btn.set_margin_end(5);
        btn.set_margin_top(5);
        btn.set_margin_bottom(5);
        let local_exists = spec
            .local_path
            .as_ref()
            .map(|p| !p.is_empty() && Path::new(p).exists())
            .unwrap_or(false);
        if local_exists {
            btn.add_css_class("downloaded");
        }
        btn.add_css_class("skeleton");
        btn.add_css_class("thumbnail");

        let spinner = adw::Spinner::new();
        spinner.set_halign(Align::Center);
        spinner.set_valign(Align::Center);
        btn.set_child(Some(&spinner));

        let key = {
            let mut s = st.borrow_mut();
            s.card_counter += 1;
            s.card_counter
        };
        {
            let mut s = st.borrow_mut();
            s.cards.insert(
                key,
                CardWidgets {
                    button: btn.clone(),
                    indicator: None,
                    wallpaper_id: spec.wallpaper_id.clone(),
                    full_url: spec.full_url.clone(),
                    local_path: spec.local_path.clone(),
                },
            );
        }
        {
            let stc = st.clone();
            let rc = r.clone();
            btn.connect_clicked(move |_| {
                open_full_view_for_card(stc.clone(), rc.clone(), key);
            });
        }
        r.flowbox.append(&btn);

        let local_path = spec.local_path.clone();
        let thumb_url = spec.thumb_url.clone();
        let tx = st.borrow().tx.clone();
        std::thread::spawn(move || {
            let bytes = load_thumbnail_bytes(
                local_path.as_deref(),
                thumb_url.as_deref(),
                (target_width, target_height),
            );
            let _ = tx.send(Msg::ThumbLoaded { key, bytes });
        });
    }
}

/// Original `ImageLoader.load_thumbnail` priority: local file, disk cache, network.
fn encode_thumbnail_png(img: image::DynamicImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Mirrors `ImageLoader.load_thumbnail`: local files are scaled to fit inside
/// the target box preserving aspect ratio, while cache/network thumbnails use
/// the exact target dimensions (GdkPixbuf `scale_simple(target_width,
/// target_height, BILINEAR)`).
fn scale_thumbnail(bytes: &[u8], target: (i32, i32), preserve_aspect: bool) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let tw = target.0.max(1) as u32;
    let th = target.1.max(1) as u32;
    let (new_w, new_h) = if preserve_aspect {
        let scale = (tw as f64 / w as f64).min(th as f64 / h as f64);
        (
            ((w as f64 * scale) as u32).max(1),
            ((h as f64 * scale) as u32).max(1),
        )
    } else {
        (tw, th)
    };
    let resized = img.resize_exact(new_w, new_h, image::imageops::FilterType::Triangle);
    encode_thumbnail_png(resized)
}

fn load_thumbnail_bytes(
    local_path: Option<&str>,
    thumb_url: Option<&str>,
    target: (i32, i32),
) -> Option<Vec<u8>> {
    if let Some(lp) = local_path.filter(|s| !s.is_empty()) {
        let p = Path::new(lp);
        if p.is_file() {
            if let Ok(meta) = std::fs::metadata(p) {
                if meta.len() >= 100 {
                    if let Ok(bytes) = std::fs::read(p) {
                        if let Some(scaled) = scale_thumbnail(&bytes, target, true) {
                            return Some(scaled);
                        }
                    }
                }
            }
        }
    }
    let cache_path = thumb_url
        .filter(|u| !u.is_empty())
        .and_then(|url| cache::cache_dir().and_then(|c| cache::cache_path_for_url(url, &c)));
    if let Some(cp) = &cache_path {
        if cp.is_file() {
            if let Ok(bytes) = std::fs::read(cp) {
                if bytes.len() >= 100 {
                    if let Some(scaled) = scale_thumbnail(&bytes, target, false) {
                        return Some(scaled);
                    }
                }
            }
        }
    }
    if let Some(url) = thumb_url.filter(|u| !u.is_empty()) {
        if let Some(bytes) = api::http_get(url, &[], 15) {
            if bytes.len() >= 100 {
                if let Some(cp) = &cache_path {
                    let _ = std::fs::write(cp, &bytes);
                }
                if let Some(scaled) = scale_thumbnail(&bytes, target, false) {
                    return Some(scaled);
                }
            }
        }
    }
    None
}

fn update_thumbnail_ui(st: &AppRef, r: &UiRefs, key: u64, texture: Texture) {
    let (button, id) = {
        let s = st.borrow();
        match s.cards.get(&key) {
            Some(cw) => (cw.button.clone(), cw.wallpaper_id.clone()),
            None => return,
        }
    };
    let downloaded_path = st.borrow().downloaded_files.get(&id).cloned();
    let is_downloaded = downloaded_path.is_some();
    let (_, target_height) = current_thumbnail_size(st, r);

    button.add_css_class("thumbnail");
    button.remove_css_class("skeleton");
    if is_downloaded {
        button.add_css_class("downloaded");
    } else {
        button.remove_css_class("downloaded");
    }
    button.set_hexpand(true);
    button.set_vexpand(false);

    let overlay = Overlay::new();
    let picture = Picture::new();
    picture.set_paintable(Some(&texture));
    picture.set_content_fit(gtk4::ContentFit::Cover);
    picture.set_size_request(-1, target_height);
    overlay.set_child(Some(&picture));

    let icon = Image::from_icon_name("media-floppy-symbolic");
    icon.add_css_class("download-indicator");
    icon.set_halign(Align::End);
    icon.set_valign(Align::End);
    icon.set_margin_end(10);
    icon.set_margin_bottom(10);
    icon.set_visible(is_downloaded);
    overlay.add_overlay(&icon);

    button.set_child(Some(&overlay));

    if let Some(cw) = st.borrow_mut().cards.get_mut(&key) {
        cw.indicator = Some(icon);
        cw.local_path = downloaded_path;
    }
}

fn show_error_indicator(st: &AppRef, r: &UiRefs, key: u64) {
    let (button, id) = {
        let s = st.borrow();
        match s.cards.get(&key) {
            Some(cw) => (cw.button.clone(), cw.wallpaper_id.clone()),
            None => return,
        }
    };
    let is_downloaded = st.borrow().downloaded_files.contains_key(&id);
    let (_, target_height) = current_thumbnail_size(st, r);

    button.remove_css_class("skeleton");
    let error_box = GtkBox::new(Orientation::Vertical, 5);
    error_box.set_size_request(-1, target_height);
    error_box.set_halign(Align::Center);
    error_box.set_valign(Align::Center);

    let icon = Image::from_icon_name("media-floppy-symbolic");
    icon.add_css_class("download-indicator");
    icon.set_icon_size(IconSize::Large);

    let label = Label::new(Some(&format!("ID: {id}\n(Нет миниатюры)")));
    label.add_css_class("dim-label");

    error_box.append(&icon);
    error_box.append(&label);
    if is_downloaded {
        button.add_css_class("downloaded");
    }
    button.set_child(Some(&error_box));
}

fn handle_thumb_loaded(st: &AppRef, r: &UiRefs, key: u64, bytes: Option<Vec<u8>>) {
    if !st.borrow().cards.contains_key(&key) {
        return;
    }
    if let Some(bytes) = bytes {
        let gbytes = Bytes::from(&bytes[..]);
        match Texture::from_bytes(&gbytes) {
            Ok(texture) => update_thumbnail_ui(st, r, key, texture),
            Err(_) => show_error_indicator(st, r, key),
        }
    } else {
        show_error_indicator(st, r, key);
    }
}

fn drain_messages(st: AppRef, r: UiRefs) {
    let mut msgs = Vec::new();
    {
        let s = st.borrow();
        while let Ok(msg) = s.rx.try_recv() {
            msgs.push(msg);
        }
    }
    for msg in msgs {
        match msg {
            Msg::SearchDone {
                token,
                page,
                items,
                has_more,
            } => {
                if token != st.borrow().search_token {
                    continue;
                }
                if page == 1 && items.is_empty() {
                    show_infobar(&r, "Ничего не найдено");
                }
                let specs: Vec<CardSpec> = items
                    .into_iter()
                    .map(|it| CardSpec {
                        thumb_url: Some(it.thumb_url),
                        full_url: it.full_url,
                        wallpaper_id: it.wallpaper_id,
                        local_path: None,
                    })
                    .collect();
                create_placeholders_and_load(st.clone(), r.clone(), specs);
                finish_loading_page(st.clone(), r.clone(), has_more, token);
            }
            Msg::SearchError { token } => {
                if token != st.borrow().search_token {
                    continue;
                }
                show_infobar(
                    &r,
                    "Ошибка загрузки: проверьте подключение к интернету и повторите попытку",
                );
                finish_loading_page(st.clone(), r.clone(), false, token);
            }
            Msg::ThumbLoaded { key, bytes } => {
                handle_thumb_loaded(&st, &r, key, bytes);
            }
            Msg::FullLocalLoaded { full_id, result } => {
                handle_full_local_loaded(&st, &r, full_id, result);
            }
            Msg::FullRemoteInfo {
                full_id,
                meta,
                tags,
                resolution,
            } => {
                handle_full_remote_info(&st, full_id, meta, tags, resolution);
            }
            Msg::FullProgress {
                full_id,
                fraction,
                percent,
            } => {
                handle_full_progress(&st, full_id, fraction, percent);
            }
            Msg::FullRemoteImage { full_id, bytes } => {
                handle_full_remote_image(&st, &r, full_id, bytes);
            }
        }
    }
}

/// Python `str(v)` for simple JSON values.
fn py_str(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => "None".to_string(),
        serde_json::Value::Bool(b) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        serde_json::Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// Python `v or ''` then `str(...)`.
fn py_or_empty(v: Option<&serde_json::Value>) -> String {
    match v {
        Some(val) if crate::models::json_truthy(val) => py_str(val),
        _ => String::new(),
    }
}

fn py_float(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
        serde_json::Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn resolution_from_info(info: &serde_json::Value) -> String {
    match info.get("resolution") {
        Some(v) if crate::models::json_truthy(v) => py_str(v),
        _ => String::new(),
    }
}

fn extract_tags(info: &serde_json::Value) -> Vec<serde_json::Value> {
    info.get("tags")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
}

fn build_meta_from_wallpaper_info(
    info: &serde_json::Value,
    include_resolution: bool,
) -> Option<serde_json::Value> {
    let obj = info.as_object()?;
    let truthy = |v: Option<&serde_json::Value>| v.map(crate::models::json_truthy).unwrap_or(false);

    let file_size_val = if truthy(obj.get("file_size")) {
        obj.get("file_size").cloned().unwrap()
    } else if truthy(obj.get("size")) {
        obj.get("size").cloned().unwrap()
    } else {
        serde_json::json!(0)
    };
    let size_str = match py_float(&file_size_val) {
        Some(f) => format!("{:.2} MB", f / 1_048_576.0),
        None => py_str(&file_size_val),
    };

    let uploader = if truthy(obj.get("uploaded_by")) {
        obj.get("uploaded_by").cloned().unwrap()
    } else if truthy(obj.get("uploader")) {
        obj.get("uploader").cloned().unwrap()
    } else if truthy(obj.get("user")) {
        obj.get("user").cloned().unwrap()
    } else {
        serde_json::json!("")
    };

    let views = obj.get("views").cloned().unwrap_or_else(|| serde_json::json!(""));
    let favorites = if truthy(obj.get("favorites")) {
        obj.get("favorites").cloned().unwrap()
    } else if truthy(obj.get("favourites")) {
        obj.get("favourites").cloned().unwrap()
    } else {
        serde_json::json!("")
    };

    let mut map = serde_json::Map::new();
    map.insert("size".to_string(), serde_json::json!(size_str));
    map.insert("uploader".to_string(), uploader);
    map.insert("views".to_string(), views);
    map.insert("favorites".to_string(), favorites);
    if include_resolution {
        let res = obj
            .get("resolution")
            .cloned()
            .unwrap_or_else(|| serde_json::json!(""));
        map.insert("resolution".to_string(), res);
    }
    Some(serde_json::Value::Object(map))
}

fn format_meta_markup(meta: &serde_json::Value) -> String {
    let obj = meta.as_object();
    let esc = |s: &str| glib::markup_escape_text(s).to_string();

    let size = py_or_empty(obj.and_then(|o| o.get("size")));
    let uploader = match obj.and_then(|o| o.get("uploader")) {
        Some(v) if crate::models::json_truthy(v) => match v {
            serde_json::Value::Object(map) => {
                let pick = |k: &str| {
                    map.get(k)
                        .filter(|x| crate::models::json_truthy(x))
                        .map(py_str)
                };
                pick("username").or_else(|| pick("name")).unwrap_or_else(|| py_str(v))
            }
            other => py_str(other),
        },
        _ => String::new(),
    };
    let views = py_or_empty(obj.and_then(|o| o.get("views")));
    let favorites = py_or_empty(obj.and_then(|o| o.get("favorites")));

    let mut parts: Vec<String> = Vec::new();
    if !size.is_empty() {
        parts.push(format!("Размер: {}", esc(&size)));
    }
    if !uploader.is_empty() {
        parts.push(format!(
            "Автор: <a href='https://wallhaven.cc/user/{}'>{}</a>",
            esc(&uploader),
            esc(&uploader)
        ));
    }
    if !views.is_empty() {
        parts.push(format!("Просмотры: {}", esc(&views)));
    }
    if !favorites.is_empty() {
        parts.push(format!("Лайки: {}", esc(&favorites)));
    }
    if parts.is_empty() {
        "Информация недоступна".to_string()
    } else {
        parts.join(" | ")
    }
}

fn search_and_present(st: AppRef, r: UiRefs, query: &str) {
    r.entry.set_text(query);
    r.entry.grab_focus();
    start_new_search(st, r.clone(), query);
    r.window.present();
}

fn apply_settings(st: AppRef, r: UiRefs, new_settings: Settings) {
    let (old_cols, old_key, new_cols, new_key, res_sel, ratio_sel, sort_sel) = {
        let mut s = st.borrow_mut();
        let old_cols = s.settings.columns_num() as i64;
        let old_key = s.settings.api_key.clone();
        s.settings = new_settings.clone();
        (
            old_cols,
            old_key,
            new_settings.columns_num() as i64,
            new_settings.api_key.clone(),
            new_settings.resolution_index as u32,
            new_settings.ratio_index as u32,
            new_settings.sort_index as u32,
        )
    };

    update_grid_columns(&r, new_cols);
    r.res_dropdown.set_selected(res_sel);
    r.ratio_dropdown.set_selected(ratio_sel);
    r.sort_dropdown.set_selected(sort_sel);

    if old_cols != new_cols || old_key != new_key {
        let q = {
            let s = st.borrow();
            s.current_query.clone()
        };
        start_new_search(st, r, &q);
    }
}

// ===========================================================================
// Full image window (original fullimage.ui + full_image_window.py)
// ===========================================================================

struct FullWidgets {
    picture: Picture,
    spinner: gtk4::Spinner,
    save_btn: Button,
    set_wp_btn: Button,
    progress_bar: ProgressBar,
    meta_box: GtkBox,
    meta_label: Label,
    tags_flowbox: FlowBox,
    tags_scrolled: ScrolledWindow,
    infobar: InfoBar,
    infobar_label: Label,
    wallpaper_id: String,
    download_path: String,
    local_path: RefCell<Option<String>>,
    image_data: RefCell<Option<Vec<u8>>>,
    meta_info: RefCell<Option<serde_json::Value>>,
    pending_tags: RefCell<Vec<serde_json::Value>>,
}

struct FullWindow {
    id: u64,
    window: Window,
    widgets: Rc<FullWidgets>,
}

fn full_window_by_id(st: &AppRef, full_id: u64) -> Option<(Window, Rc<FullWidgets>)> {
    let s = st.borrow();
    match &s.full_window {
        Some(fw) if fw.id == full_id => Some((fw.window.clone(), fw.widgets.clone())),
        _ => None,
    }
}

fn parse_wallpaper_id_from_url(url: &str) -> String {
    let last = url.rsplit('/').next().unwrap_or("");
    let raw = last.split('.').next().unwrap_or("");
    raw.strip_prefix("wallhaven-").unwrap_or(raw).to_string()
}

fn show_full_infobar(fw: &FullWidgets, message_type: MessageType, message: &str) {
    fw.infobar.set_message_type(message_type);
    fw.infobar_label.set_text(message);
    fw.infobar.set_visible(true);
    let bar = fw.infobar.clone();
    glib::timeout_add_seconds_local_once(5, move || {
        bar.set_visible(false);
    });
}

fn decode_texture(bytes: &[u8]) -> Result<Texture, glib::Error> {
    let gbytes = Bytes::from(bytes);
    Texture::from_bytes(&gbytes)
}

fn open_full_view_for_card(st: AppRef, r: UiRefs, key: u64) {
    let (url, card_local) = {
        let s = st.borrow();
        match s.cards.get(&key) {
            Some(cw) => (cw.full_url.clone(), cw.local_path.clone()),
            None => return,
        }
    };
    {
        let s = st.borrow();
        if let Some(fw) = &s.full_window {
            fw.window.present();
            return;
        }
    }
    let wallpaper_id = parse_wallpaper_id_from_url(&url);
    let mut local_path = card_local.filter(|p| !p.is_empty());
    if local_path.is_none() {
        let s = st.borrow();
        if let Some(found) = s.downloaded_files.get(&wallpaper_id) {
            if Path::new(found).exists() {
                local_path = Some(found.clone());
            }
        }
    }
    create_full_window(st, r, url, local_path);
}

fn create_full_window(
    st: AppRef,
    r: UiRefs,
    image_url: String,
    local_path: Option<String>,
) {
    let wallpaper_id = parse_wallpaper_id_from_url(&image_url);
    let download_path = st.borrow().settings.download_path.clone();

    let window = Window::builder()
        .title(format!("Wallhaven - ID: {wallpaper_id}"))
        .default_width(900)
        .default_height(700)
        .transient_for(&r.window)
        .build();

    let overlay = Overlay::new();
    let outer_vbox = GtkBox::new(Orientation::Vertical, 0);

    let root = GtkBox::new(Orientation::Horizontal, 10);
    root.set_margin_top(10);
    root.set_margin_bottom(10);
    root.set_margin_start(10);
    root.set_margin_end(10);

    let set_wp_btn = Button::new();
    set_wp_btn.set_label("Установить обои");
    set_wp_btn.set_icon_name("preferences-desktop-wallpaper-symbolic");
    set_wp_btn.set_tooltip_text(Some("Установить как обои"));

    let spacer = Label::new(None);
    spacer.set_hexpand(true);

    let save_btn = Button::new();
    save_btn.set_label("Скачать");
    save_btn.set_icon_name("document-save-symbolic");
    save_btn.set_sensitive(false);
    save_btn.add_css_class("suggested-action");

    root.append(&set_wp_btn);
    root.append(&spacer);
    root.append(&save_btn);

    outer_vbox.append(&root);
    outer_vbox.append(&Separator::new(Orientation::Horizontal));

    let content_box = GtkBox::new(Orientation::Vertical, 10);
    content_box.set_halign(Align::Center);
    content_box.set_valign(Align::Center);

    let spinner = gtk4::Spinner::new();
    spinner.set_width_request(64);
    spinner.set_height_request(64);
    spinner.set_halign(Align::Center);
    spinner.set_margin_top(20);
    spinner.set_spinning(true);

    let picture = Picture::new();
    picture.set_halign(Align::Center);
    picture.set_valign(Align::Start);
    picture.set_can_shrink(true);

    let progress_bar = ProgressBar::new();
    progress_bar.set_visible(false);
    progress_bar.set_width_request(300);
    progress_bar.set_show_text(true);
    progress_bar.set_halign(Align::Center);
    progress_bar.set_valign(Align::Center);

    let meta_box = GtkBox::new(Orientation::Vertical, 8);
    meta_box.set_halign(Align::Center);
    meta_box.set_margin_start(10);
    meta_box.set_margin_end(10);
    meta_box.set_margin_top(15);
    meta_box.set_margin_bottom(10);
    meta_box.set_visible(false);

    let meta_label = Label::new(Some("Загрузка информации..."));
    meta_label.set_wrap(true);
    meta_label.set_xalign(0.5);
    meta_label.add_css_class("dim-label");

    let sep2 = Separator::new(Orientation::Horizontal);
    let tags_heading = Label::new(Some("Теги:"));
    tags_heading.set_xalign(0.5);
    tags_heading.add_css_class("heading");

    let tags_flowbox = FlowBox::new();
    tags_flowbox.set_valign(Align::Start);
    tags_flowbox.set_halign(Align::Center);
    tags_flowbox.set_column_spacing(6);
    tags_flowbox.set_row_spacing(6);
    tags_flowbox.set_selection_mode(SelectionMode::None);

    let tags_scrolled = ScrolledWindow::new();
    tags_scrolled.set_hexpand(true);
    tags_scrolled.set_vexpand(false);
    tags_scrolled.set_vscrollbar_policy(PolicyType::Automatic);
    tags_scrolled.set_child(Some(&tags_flowbox));

    meta_box.append(&meta_label);
    meta_box.append(&sep2);
    meta_box.append(&tags_heading);
    meta_box.append(&tags_scrolled);

    content_box.append(&spinner);
    content_box.append(&picture);
    content_box.append(&progress_bar);
    content_box.append(&meta_box);

    let scrolled = ScrolledWindow::new();
    scrolled.set_hscrollbar_policy(PolicyType::Automatic);
    scrolled.set_vscrollbar_policy(PolicyType::Automatic);
    scrolled.set_vexpand(true);
    scrolled.set_hexpand(true);
    scrolled.set_child(Some(&content_box));

    outer_vbox.append(&scrolled);
    overlay.set_child(Some(&outer_vbox));

    let infobar = InfoBar::new();
    infobar.set_visible(false);
    infobar.add_css_class("error");
    infobar.set_halign(Align::Center);
    infobar.set_valign(Align::Start);
    infobar.set_margin_top(10);
    infobar.set_margin_start(10);
    infobar.set_margin_end(10);
    infobar.set_show_close_button(true);
    infobar.connect_response(|bar, _| bar.set_visible(false));
    let infobar_label = Label::new(None);
    infobar.add_child(&infobar_label);
    overlay.add_overlay(&infobar);

    window.set_child(Some(&overlay));

    let full_id = {
        let mut s = st.borrow_mut();
        s.full_seq += 1;
        s.full_seq
    };

    let fw = Rc::new(FullWidgets {
        picture,
        spinner,
        save_btn: save_btn.clone(),
        set_wp_btn: set_wp_btn.clone(),
        progress_bar,
        meta_box,
        meta_label: meta_label.clone(),
        tags_flowbox: tags_flowbox.clone(),
        tags_scrolled,
        infobar,
        infobar_label,
        wallpaper_id: wallpaper_id.clone(),
        download_path,
        local_path: RefCell::new(local_path.clone()),
        image_data: RefCell::new(None),
        meta_info: RefCell::new(None),
        pending_tags: RefCell::new(Vec::new()),
    });

    // Clickable links in metadata (author profile).
    {
        meta_label.set_use_markup(true);
        meta_label.connect_activate_link(move |_, uri| {
            if gio::AppInfo::launch_default_for_uri(uri, None::<&gio::AppLaunchContext>).is_err() {
                let _ = std::process::Command::new("xdg-open").arg(uri).spawn();
            }
            glib::Propagation::Stop
        });
    }

    // Save / install wallpaper buttons.
    {
        let stc = st.clone();
        let rc = r.clone();
        let fwc = fw.clone();
        let weak_win = window.downgrade();
        save_btn.connect_clicked(move |_| {
            on_full_save_clicked(stc.clone(), rc.clone(), fwc.clone(), weak_win.upgrade());
        });
    }
    {
        let fwc = fw.clone();
        set_wp_btn.connect_clicked(move |_| {
            on_full_set_wp_clicked(fwc.clone());
        });
    }

    // Recompute tag columns after first layout and on width changes.
    {
        let fwc = fw.clone();
        window.connect_map(move |_| {
            let fw2 = fwc.clone();
            glib::idle_add_local_once(move || update_tag_columns(&fw2));
        });
    }
    {
        let fwc = fw.clone();
        window.connect_notify_local(Some("default-width"), move |_, _| {
            let fw2 = fwc.clone();
            glib::idle_add_local_once(move || update_tag_columns(&fw2));
        });
    }

    // Reset stored reference when the window closes.
    {
        let stc = st.clone();
        window.connect_close_request(move |_| {
            let mut s = stc.borrow_mut();
            if s.full_window.as_ref().map(|f| f.id == full_id).unwrap_or(false) {
                s.full_window = None;
            }
            glib::Propagation::Proceed
        });
    }

    {
        let mut s = st.borrow_mut();
        s.full_window = Some(FullWindow {
            id: full_id,
            window: window.clone(),
            widgets: fw.clone(),
        });
    }

    let is_local = local_path.is_some();
    if is_local {
        fw.set_wp_btn.set_sensitive(true);
        fw.save_btn.set_sensitive(false);
        let tx = st.borrow().tx.clone();
        let lp = local_path.unwrap();
        let wid = wallpaper_id;
        std::thread::spawn(move || {
            let result = load_full_local(&lp, &wid);
            let _ = tx.send(Msg::FullLocalLoaded { full_id, result });
        });
    } else {
        let tx = st.borrow().tx.clone();
        spawn_full_remote_worker(tx, full_id, wallpaper_id, image_url);
    }

    window.present();
}

fn load_full_local(local_path: &str, wallpaper_id: &str) -> Result<FullLocalData, String> {
    let bytes = std::fs::read(local_path).map_err(|e| e.to_string())?;
    let sidecar = cache::sidecar_path_for_image(Path::new(local_path));

    if let Some(sc) = &sidecar {
        if sc.exists() {
            let parsed = std::fs::read_to_string(sc)
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
            if let Some(j) = parsed {
                if j.is_object() {
                    let meta = j.get("meta").cloned().filter(|v| !v.is_null());
                    let tags = j
                        .get("tags")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let resolution = meta
                        .as_ref()
                        .and_then(|m| m.get("resolution"))
                        .filter(|v| crate::models::json_truthy(v))
                        .map(py_str)
                        .unwrap_or_default();
                    return Ok(FullLocalData {
                        bytes,
                        meta,
                        tags,
                        resolution,
                        meta_attr_set: true,
                    });
                }
            }
            // Sidecar exists but could not be parsed (or is not a JSON object):
            // original swallows the error and never sets `_meta_info`.
            return Ok(FullLocalData {
                bytes,
                meta: None,
                tags: Vec::new(),
                resolution: String::new(),
                meta_attr_set: false,
            });
        }
    }

    let mut info = None;
    for attempt in 1..=3 {
        if let Some(data) = api::get_wallpaper_data_raw(wallpaper_id, INFO_TIMEOUT_SECS) {
            info = Some(data);
            break;
        }
        if attempt < 3 {
            std::thread::sleep(Duration::from_millis(600));
        }
    }

    if let Some(i) = info {
        let meta = build_meta_from_wallpaper_info(&i, true);
        let tags = extract_tags(&i);
        let resolution = resolution_from_info(&i);
        if let Some(sc) = &sidecar {
            let doc = serde_json::json!({
                "meta": meta,
                "tags": tags,
            });
            if let Ok(text) = serde_json::to_string_pretty(&doc) {
                let _ = std::fs::write(sc, text);
            }
        }
        Ok(FullLocalData {
            bytes,
            meta,
            tags,
            resolution,
            meta_attr_set: true,
        })
    } else {
        Ok(FullLocalData {
            bytes,
            meta: None,
            tags: Vec::new(),
            resolution: String::new(),
            meta_attr_set: false,
        })
    }
}

fn spawn_full_remote_worker(
    tx: Sender<Msg>,
    full_id: u64,
    wallpaper_id: String,
    image_url: String,
) {
    std::thread::spawn(move || {
        let mut info = None;
        for attempt in 1..=3 {
            if let Some(data) = api::get_wallpaper_data_raw(&wallpaper_id, INFO_TIMEOUT_SECS) {
                info = Some(data);
                break;
            }
            if attempt < 3 {
                std::thread::sleep(Duration::from_millis(600));
            }
        }

        let resolution = info
            .as_ref()
            .map(resolution_from_info)
            .unwrap_or_default();
        let (meta, tags) = match &info {
            Some(i) => (build_meta_from_wallpaper_info(i, false), extract_tags(i)),
            None => (None, Vec::new()),
        };
        let _ = tx.send(Msg::FullRemoteInfo {
            full_id,
            meta,
            tags,
            resolution,
        });

        let bytes = download_full_image(&image_url, full_id, &tx, DOWNLOAD_TIMEOUT_SECS);
        let _ = tx.send(Msg::FullRemoteImage { full_id, bytes });
    });
}

fn download_full_image(
    url: &str,
    full_id: u64,
    tx: &Sender<Msg>,
    timeout_secs: u64,
) -> Option<Vec<u8>> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build()
        .new_agent();
    let mut resp = agent.get(url).call().ok()?;
    if resp.status().as_u16() >= 400 {
        return None;
    }
    let total: u64 = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let mut data: Vec<u8> = Vec::with_capacity(total as usize);
    use std::io::Read;
    let mut reader = resp.body_mut().as_reader();
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                data.extend_from_slice(&buf[..n]);
                if total > 0 {
                    let fraction = data.len() as f64 / total as f64;
                    let percent = (fraction * 100.0) as i32;
                    let _ = tx.send(Msg::FullProgress {
                        full_id,
                        fraction,
                        percent,
                    });
                }
            }
            Err(_) => return None,
        }
    }
    Some(data)
}

fn update_full_title(window: &Window, fw: &FullWidgets, resolution: &str) {
    let res_str = if resolution.is_empty() {
        String::new()
    } else {
        format!(" ({resolution})")
    };
    window.set_title(Some(&format!(
        "Wallhaven - ID: {}{}",
        fw.wallpaper_id, res_str
    )));
}

fn handle_full_local_loaded(
    st: &AppRef,
    r: &UiRefs,
    full_id: u64,
    result: Result<FullLocalData, String>,
) {
    let Some((window, fw)) = full_window_by_id(st, full_id) else {
        return;
    };
    match result {
        Err(e) => {
            show_full_infobar(
                &fw,
                MessageType::Error,
                &format!("Ошибка чтения файла: {e}"),
            );
            // In the original the read error is swallowed inside
            // load_image_and_info(), and __init__ still reaches set_label("Скачано").
            fw.save_btn.set_label("Скачано");
        }
        Ok(data) => {
            *fw.image_data.borrow_mut() = Some(data.bytes.clone());
            *fw.meta_info.borrow_mut() = data.meta.clone();
            *fw.pending_tags.borrow_mut() = data.tags.clone();
            if data.meta_attr_set {
                fw.save_btn.set_label("Скачано");
            }
            update_full_title(&window, &fw, &data.resolution);
            if let Ok(texture) = decode_texture(&data.bytes) {
                apply_full_image(st, r, &fw, texture);
            }
        }
    }
}

fn handle_full_remote_info(
    st: &AppRef,
    full_id: u64,
    meta: Option<serde_json::Value>,
    tags: Vec<serde_json::Value>,
    resolution: String,
) {
    let Some((window, fw)) = full_window_by_id(st, full_id) else {
        return;
    };
    *fw.meta_info.borrow_mut() = meta;
    *fw.pending_tags.borrow_mut() = tags;
    update_full_title(&window, &fw, &resolution);
}

fn handle_full_progress(st: &AppRef, full_id: u64, fraction: f64, percent: i32) {
    let Some((_, fw)) = full_window_by_id(st, full_id) else {
        return;
    };
    fw.progress_bar.set_fraction(fraction);
    fw.progress_bar.set_text(Some(&format!("Загрузка: {percent}%")));
    fw.progress_bar.set_visible(true);
    fw.spinner.set_visible(false);
}

fn handle_full_remote_image(
    st: &AppRef,
    r: &UiRefs,
    full_id: u64,
    bytes: Option<Vec<u8>>,
) {
    let Some((_, fw)) = full_window_by_id(st, full_id) else {
        return;
    };
    match bytes {
        Some(data) => {
            *fw.image_data.borrow_mut() = Some(data.clone());
            match decode_texture(&data) {
                Ok(texture) => apply_full_image(st, r, &fw, texture),
                Err(e) => {
                    show_full_infobar(
                        &fw,
                        MessageType::Error,
                        &format!("Ошибка обработки изображения: {e}"),
                    );
                    fw.progress_bar.set_visible(false);
                }
            }
        }
        None => {
            fw.spinner.set_visible(false);
            fw.progress_bar.set_visible(false);
        }
    }
}

fn apply_full_image(st: &AppRef, r: &UiRefs, fw: &Rc<FullWidgets>, texture: Texture) {
    fw.picture.set_paintable(Some(&texture));
    fw.spinner.set_visible(false);
    fw.progress_bar.set_visible(false);
    if fw.local_path.borrow().is_none() {
        fw.save_btn.set_sensitive(true);
    }
    fw.set_wp_btn.set_sensitive(true);
    show_meta_and_tags(st, r, fw);
}

/// Python `str(dict)` fallback is not critical; tag names are plain strings in API data.
fn tag_display_name(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Object(map) => map
            .get("name")
            .map(py_str)
            .unwrap_or_else(|| py_str(v)),
        serde_json::Value::String(s) => s.clone(),
        other => py_str(other),
    }
}

fn update_tag_columns(fw: &Rc<FullWidgets>) {
    let mut width = fw.tags_scrolled.allocated_width();
    if width <= 0 {
        width = 800;
    }
    let cols = ((width / 120).max(1) as u32).min(8);
    fw.tags_flowbox.set_max_children_per_line(cols);
}

fn populate_tags(st: &AppRef, r: &UiRefs, fw: &Rc<FullWidgets>, tags: &[serde_json::Value]) {
    while let Some(child) = fw.tags_flowbox.first_child() {
        fw.tags_flowbox.remove(&child);
    }
    for t in tags {
        let name = tag_display_name(t);
        let btn = Button::with_label(&name);
        btn.add_css_class("pill");
        {
            let stc = st.clone();
            let rc = r.clone();
            let tag_name = name.clone();
            btn.connect_clicked(move |_| {
                search_and_present(stc.clone(), rc.clone(), &tag_name);
            });
        }
        let fb_child = gtk4::FlowBoxChild::new();
        fb_child.set_child(Some(&btn));
        fw.tags_flowbox.append(&fb_child);
    }
    let count = tags.len();
    let h = if count <= 8 {
        100
    } else if count <= 20 {
        160
    } else {
        260
    };
    fw.tags_scrolled.set_height_request(h);
    let fwc = fw.clone();
    glib::idle_add_local_once(move || update_tag_columns(&fwc));
}

fn show_meta_and_tags(st: &AppRef, r: &UiRefs, fw: &Rc<FullWidgets>) {
    let meta = fw.meta_info.borrow().clone();
    match meta {
        Some(m) if crate::models::json_truthy(&m) => {
            let markup = format_meta_markup(&m);
            fw.meta_label.set_markup(&markup);
        }
        _ => {
            fw.meta_label.set_text("Информация недоступна");
        }
    }

    let tags = fw.pending_tags.borrow().clone();
    if !tags.is_empty() {
        populate_tags(st, r, fw, &tags);
    } else {
        populate_tags(st, r, fw, &[]);
        let placeholder = Label::new(Some("Теги отсутствуют"));
        placeholder.add_css_class("dim-label");
        let fb_child = gtk4::FlowBoxChild::new();
        fb_child.set_child(Some(&placeholder));
        fw.tags_flowbox.append(&fb_child);
    }
    fw.meta_box.set_visible(true);
    let fwc = fw.clone();
    glib::idle_add_local_once(move || update_tag_columns(&fwc));
}

fn full_image_format_name(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "jpeg"
    } else {
        "jpeg"
    }
}

fn write_full_sidecar(fw: &FullWidgets, image_path: &Path) {
    let Some(sp) = cache::sidecar_path_for_image(image_path) else {
        return;
    };
    let doc = serde_json::json!({
        "meta": fw.meta_info.borrow().clone(),
        "tags": fw.pending_tags.borrow().clone(),
    });
    if let Ok(text) = serde_json::to_string_pretty(&doc) {
        let _ = std::fs::write(sp, text);
    }
}

fn gnome_backgrounds_dir() -> Option<PathBuf> {
    let flatpak = std::env::var("FLATPAK_ID")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    let base = if flatpak {
        settings::home_dir().join(".local/share")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| settings::home_dir().join(".local/share"))
    };
    let bg_dir = base.join("backgrounds");
    if !bg_dir.exists() && std::fs::create_dir_all(&bg_dir).is_err() {
        return None;
    }
    Some(bg_dir)
}

fn finalize_full_save(st: AppRef, r: UiRefs, fw: Rc<FullWidgets>, local_path: PathBuf) {
    write_full_sidecar(&fw, &local_path);
    *fw.local_path.borrow_mut() = Some(local_path.to_string_lossy().to_string());
    fw.save_btn.set_label("Скачано");
    fw.save_btn.set_sensitive(false);
    fw.set_wp_btn.set_sensitive(true);

    if st.borrow().settings.copy_to_gnome_backgrounds {
        if let Some(bg_dir) = gnome_backgrounds_dir() {
            if local_path.exists() {
                if let Some(fname) = local_path.file_name() {
                    let dest = bg_dir.join(fname);
                    if let Err(e) = std::fs::copy(&local_path, &dest) {
                        show_full_infobar(
                            &fw,
                            MessageType::Error,
                            &format!("Ошибка копирования в меню обоев GNOME: {e}"),
                        );
                    }
                }
            }
        }
    }

    scan_downloaded_wallpapers(&st, &r);
    refresh_downloaded_state_in_ui(&st);
}

fn open_full_save_dialog(
    st: AppRef,
    r: UiRefs,
    fw: Rc<FullWidgets>,
    name: String,
    parent: Option<Window>,
) {
    let dlg = gtk4::FileDialog::new();
    dlg.set_initial_name(Some(&name));
    let fw_cb = fw.clone();
    dlg.save(
        parent.as_ref(),
        None::<&gio::Cancellable>,
        move |result| match result {
            Ok(file) => {
                if let Some(path) = file.path() {
                    let data = fw_cb.image_data.borrow().clone();
                    let Some(data) = data else { return };
                    if let Err(e) = std::fs::write(&path, &data) {
                        show_full_infobar(
                            &fw_cb,
                            MessageType::Error,
                            &format!("Ошибка сохранения: {e}"),
                        );
                        return;
                    }
                    finalize_full_save(st, r, fw_cb, path);
                } else {
                    show_full_infobar(
                        &fw_cb,
                        MessageType::Error,
                        "Ошибка сохранения: путь не выбран",
                    );
                }
            }
            Err(e) => {
                show_full_infobar(
                    &fw_cb,
                    MessageType::Error,
                    &format!("Ошибка сохранения: {e}"),
                );
            }
        },
    );
}

fn on_full_save_clicked(
    st: AppRef,
    r: UiRefs,
    fw: Rc<FullWidgets>,
    parent: Option<Window>,
) {
    let data = match fw.image_data.borrow().clone() {
        Some(d) if !d.is_empty() => d,
        _ => return,
    };
    let content_type = full_image_format_name(&data);
    let ext = if content_type.contains("jpeg") {
        ".jpg"
    } else {
        ".png"
    };
    let name = format!("{}{}", fw.wallpaper_id, ext);
    let base = fw.download_path.clone();
    if !base.is_empty() && Path::new(&base).exists() {
        let local = Path::new(&base).join(&name);
        if std::fs::write(&local, &data).is_ok() {
            finalize_full_save(st, r, fw, local);
        } else {
            open_full_save_dialog(st, r, fw, name, parent);
        }
    } else {
        open_full_save_dialog(st, r, fw, name, parent);
    }
}

fn on_full_set_wp_clicked(fw: Rc<FullWidgets>) {
    let lp = fw.local_path.borrow().clone();
    let Some(path) = lp.filter(|p| !p.is_empty()) else {
        show_full_infobar(
            &fw,
            MessageType::Error,
            "Нет локального файла — нельзя установить обои",
        );
        return;
    };
    if !Path::new(&path).exists() {
        show_full_infobar(
            &fw,
            MessageType::Error,
            "Нет локального файла — нельзя установить обои",
        );
        return;
    }
    if wallpaper::set_desktop_wallpaper(&path) {
        show_full_infobar(&fw, MessageType::Info, "Установлено успешно");
    } else {
        show_full_infobar(
            &fw,
            MessageType::Error,
            "Не удалось установить обои. Убедитесь, что доступен xdg-desktop-portal или поддерживаемое окружение.",
        );
    }
}

// ===========================================================================
// Settings window (original settings_window.py)
// ===========================================================================

fn show_settings_dialog(st: AppRef, r: UiRefs) {
    let current = settings::load_settings();
    let window = Window::builder()
        .title("Настройки")
        .modal(true)
        .transient_for(&r.window)
        .default_width(400)
        .default_height(300)
        .build();

    let vbox = GtkBox::new(Orientation::Vertical, 15);
    vbox.set_margin_start(20);
    vbox.set_margin_end(20);
    vbox.set_margin_top(20);
    vbox.set_margin_bottom(20);
    window.set_child(Some(&vbox));

    let lbl_api = Label::new(Some("<b>API Ключ (для NSFW):</b>"));
    lbl_api.set_use_markup(true);
    lbl_api.set_xalign(0.0);
    vbox.append(&lbl_api);

    let entry_api = Entry::new();
    entry_api.set_text(&current.api_key);
    vbox.append(&entry_api);

    vbox.append(&Separator::new(Orientation::Horizontal));

    let lbl_path = Label::new(Some("<b>Папка для сохранения:</b>"));
    lbl_path.set_use_markup(true);
    lbl_path.set_xalign(0.0);
    vbox.append(&lbl_path);

    let hbox_path = GtkBox::new(Orientation::Horizontal, 5);
    vbox.append(&hbox_path);

    let entry_path = Entry::new();
    entry_path.set_placeholder_text(Some("Не выбрана (спрашивать каждый раз)"));
    entry_path.set_text(&current.download_path);
    entry_path.set_hexpand(true);
    entry_path.set_can_focus(false);
    hbox_path.append(&entry_path);

    let btn_path = Button::from_icon_name("folder-open-symbolic");
    {
        let win_c = window.clone();
        let entry_c = entry_path.clone();
        btn_path.connect_clicked(move |_| {
            let dialog = gtk4::FileDialog::new();
            let entry_cb = entry_c.clone();
            dialog.select_folder(
                Some(&win_c),
                None::<&gio::Cancellable>,
                move |result| {
                    if let Ok(folder) = result {
                        if let Some(path) = folder.path() {
                            entry_cb.set_text(&path.to_string_lossy());
                        }
                    }
                },
            );
        });
    }
    hbox_path.append(&btn_path);

    let btn_clear_path = Button::from_icon_name("user-trash-symbolic");
    {
        let entry_c = entry_path.clone();
        btn_clear_path.connect_clicked(move |_| entry_c.set_text(""));
    }
    hbox_path.append(&btn_clear_path);

    vbox.append(&Separator::new(Orientation::Horizontal));

    let hbox_cols = GtkBox::new(Orientation::Horizontal, 10);
    vbox.append(&hbox_cols);
    let lbl_cols = Label::new(Some("Колонок в сетке:"));
    lbl_cols.set_xalign(0.0);
    hbox_cols.append(&lbl_cols);
    let spin_cols = SpinButton::with_range(2.0, 10.0, 1.0);
    spin_cols.set_value(current.columns_num() as f64);
    hbox_cols.append(&spin_cols);

    vbox.append(&Separator::new(Orientation::Horizontal));

    let hbox_gnome = GtkBox::new(Orientation::Horizontal, 10);
    vbox.append(&hbox_gnome);
    let lbl_gnome = Label::new(Some("Копировать в меню обоев GNOME при сохранении:"));
    lbl_gnome.set_xalign(0.0);
    lbl_gnome.set_hexpand(true);
    lbl_gnome.set_wrap(true);
    hbox_gnome.append(&lbl_gnome);
    let switch_gnome = Switch::new();
    switch_gnome.set_active(current.copy_to_gnome_backgrounds);
    switch_gnome.set_valign(Align::Center);
    hbox_gnome.append(&switch_gnome);

    vbox.append(&Separator::new(Orientation::Horizontal));

    let btn_save = Button::with_label("Сохранить настройки");
    btn_save.add_css_class("suggested-action");
    {
        let stc = st.clone();
        let rc = r.clone();
        let win_c = window.clone();
        let entry_api_c = entry_api.clone();
        let entry_path_c = entry_path.clone();
        let spin_c = spin_cols.clone();
        let switch_c = switch_gnome.clone();
        btn_save.connect_clicked(move |_| {
            let mut final_settings = {
                let s = stc.borrow();
                s.settings.clone()
            };
            merge_ui_search_into(&mut final_settings, &rc);
            final_settings.api_key = entry_api_c.text().trim().to_string();
            final_settings.download_path = entry_path_c.text().trim().to_string();
            final_settings.columns = spin_c.value_as_int().to_string();
            final_settings.copy_to_gnome_backgrounds = switch_c.is_active();

            settings::save_settings(&final_settings);
            apply_settings(stc.clone(), rc.clone(), final_settings);
            scan_downloaded_wallpapers(&stc, &rc);
            win_c.close();
        });
    }
    vbox.append(&btn_save);

    window.present();
}

// ===========================================================================
// About dialog (original show_about_dialog)
// ===========================================================================

fn show_about_dialog(_st: AppRef, r: UiRefs) {
    let about = adw::AboutWindow::new();
    about.set_transient_for(Some(&r.window));
    about.set_application_name("Wallhaven Viewer");
    about.set_application_icon("cc.wallhaven.Viewer");
    about.set_developer_name("De1tago");
    about.set_version("5.0.0");
    about.set_comments("Просмотр и скачивание обоев с Wallhaven.cc");
    about.set_website("https://wallhaven.cc");
    about.set_copyright("© 2025 De1tago");
    #[allow(deprecated)]
    about.set_license_type(gtk4::License::MitX11);
    about.present();
}
