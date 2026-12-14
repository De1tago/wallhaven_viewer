#![cfg(all(target_os = "linux", feature = "ui-gtk"))]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};

use gdk4::Texture;
use glib::Bytes;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CheckButton, ComboBoxText,
    Entry, FlowBox, FlowBoxChild, Label, Orientation, Overlay, Picture, PolicyType,
    ScrolledWindow, SelectionMode,
};

use crate::api::{self, SearchQuery, DOWNLOAD_TIMEOUT_SECS, INFO_LOAD_TIMEOUT_SECS, RATIO_OPTIONS, RESOLUTION_OPTIONS, SEARCH_TIMEOUT_SECS, SORT_OPTIONS};
use crate::cache;
use crate::images;
use crate::layout::{DEFAULT_WINDOW_H, DEFAULT_WINDOW_W, MIN_COLUMNS};
use crate::models::WallpaperItem;
use crate::settings::{self, Settings};
use crate::wallpaper;

#[derive(Clone)]
struct UiRefs {
    window: ApplicationWindow,
    query: Entry,
    grid: FlowBox,
    status: Label,
    downloaded_toggle: gtk4::ToggleButton,
    cat_general: CheckButton,
    cat_anime: CheckButton,
    cat_people: CheckButton,
    purity_sfw: CheckButton,
    purity_sketchy: CheckButton,
    purity_nsfw: CheckButton,
    sort_combo: ComboBoxText,
    res_combo: ComboBoxText,
    ratio_combo: ComboBoxText,
}

#[derive(Clone)]
enum Msg {
    SearchDone {
        reset: bool,
        items: Vec<WallpaperItem>,
        has_more: bool,
        token: u64,
        notify_empty: bool,
    },
    SearchError {
        reset: bool,
        token: u64,
    },
    ThumbLoaded {
        url: String,
        bytes: Vec<u8>,
    },
    Saved {
        wallpaper_id: String,
        path: String,
    },
    SaveError(String),
    WallpaperSet(String),
    TagsLoaded {
        wallpaper_id: String,
        names: Vec<String>,
    },
}

struct State {
    settings: Settings,
    items: Vec<WallpaperItem>,
    downloaded_files: std::collections::BTreeMap<String, String>,
    page: i64,
    has_more: bool,
    loading: bool,
    downloaded_mode: bool,
    search_token: u64,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

type AppRef = Rc<RefCell<State>>;

pub fn run(_screenshot: Option<PathBuf>) -> Result<(), String> {
    let app = Application::builder()
        .application_id("cc.wallhaven.Viewer")
        .build();
    app.connect_activate(build_ui);
    // run() blocks; exit code 0 is success.
    let code = app.run_with_args::<&str>(&[]);
    if code == gtk4::glib::ExitCode::SUCCESS {
        Ok(())
    } else {
        Err(format!("GTK app exited with code {:?}", code))
    }
}

fn build_ui(app: &Application) {
    let (tx, rx) = mpsc::channel::<Msg>();
    let settings = settings::load_settings();
    std::thread::spawn(|| cache::clean_cache(cache::CACHE_MAX_AGE_DAYS, Some(cache::CACHE_MAX_TOTAL_MB)));

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Wallhaven Viewer")
        .default_width(DEFAULT_WINDOW_W as i32)
        .default_height(DEFAULT_WINDOW_H as i32)
        .build();
    window.set_icon_name(Some("cc.wallhaven.Viewer"));

    let root = GtkBox::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    // Top row: refresh, downloaded, search, settings/about
    let top = GtkBox::new(Orientation::Horizontal, 8);
    let refresh_btn = Button::with_label("Обновить");
    let downloaded_toggle = gtk4::ToggleButton::with_label("Только скачанные");
    let query = Entry::builder()
        .placeholder_text("Поиск (например, cyberpunk):")
        .hexpand(true)
        .build();
    query.set_text(&settings.last_query);
    let search_btn = Button::with_label("Поиск");
    let settings_btn = Button::with_label("Настройки");
    let about_btn = Button::with_label("О программе");
    top.append(&refresh_btn);
    top.append(&downloaded_toggle);
    top.append(&query);
    top.append(&search_btn);
    top.append(&settings_btn);
    top.append(&about_btn);

    // Filters row
    let filters = GtkBox::new(Orientation::Horizontal, 10);

    let cat_box = GtkBox::new(Orientation::Horizontal, 6);
    let cat_general = CheckButton::with_label("General");
    let cat_anime = CheckButton::with_label("Anime");
    let cat_people = CheckButton::with_label("People");
    cat_general.set_active(settings.cat_general);
    cat_anime.set_active(settings.cat_anime);
    cat_people.set_active(settings.cat_people);
    cat_box.append(&Label::new(Some("Категории:")));
    cat_box.append(&cat_general);
    cat_box.append(&cat_anime);
    cat_box.append(&cat_people);

    let purity_box = GtkBox::new(Orientation::Horizontal, 6);
    let purity_sfw = CheckButton::with_label("SFW");
    let purity_sketchy = CheckButton::with_label("Sketchy");
    let purity_nsfw = CheckButton::with_label("NSFW");
    purity_sfw.set_active(settings.purity_sfw);
    purity_sketchy.set_active(settings.purity_sketchy);
    purity_nsfw.set_active(settings.purity_nsfw);
    purity_box.append(&Label::new(Some("Purity:")));
    purity_box.append(&purity_sfw);
    purity_box.append(&purity_sketchy);
    purity_box.append(&purity_nsfw);

    let sort_combo = ComboBoxText::new();
    for (label, _) in SORT_OPTIONS.iter().enumerate().map(|(i, v)| (*v, i)) {
        sort_combo.append_text(label);
    }
    sort_combo.set_active(Some(settings.sort_index.min(SORT_OPTIONS.len().saturating_sub(1)) as u32));

    let res_combo = ComboBoxText::new();
    for (label, _) in RESOLUTION_OPTIONS.iter() {
        res_combo.append_text(label);
    }
    res_combo.set_active(Some(settings.resolution_index.min(RESOLUTION_OPTIONS.len().saturating_sub(1)) as u32));

    let ratio_combo = ComboBoxText::new();
    for (label, _) in RATIO_OPTIONS.iter() {
        ratio_combo.append_text(label);
    }
    ratio_combo.set_active(Some(settings.ratio_index.min(RATIO_OPTIONS.len().saturating_sub(1)) as u32));

    filters.append(&cat_box);
    filters.append(&purity_box);
    filters.append(&Label::new(Some("Сортировка:")));
    filters.append(&sort_combo);
    filters.append(&Label::new(Some("Разрешение:")));
    filters.append(&res_combo);
    filters.append(&Label::new(Some("Соотношение:")));
    filters.append(&ratio_combo);

    let grid = FlowBox::new();
    grid.set_valign(Align::Start);
    grid.set_halign(Align::Fill);
    grid.set_min_children_per_line(MIN_COLUMNS as u32);
    grid.set_max_children_per_line(settings.columns.trim().parse::<u32>().unwrap_or(4).max(2));
    grid.set_selection_mode(SelectionMode::None);
    grid.set_column_spacing(8);
    grid.set_row_spacing(8);
    grid.set_homogeneous(true);

    let scrolled = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .child(&grid)
        .build();

    let status = Label::new(Some("Готово"));
    status.set_xalign(0.0);

    root.append(&top);
    root.append(&filters);
    root.append(&scrolled);
    root.append(&status);
    window.set_child(Some(&root));

    let st: AppRef = Rc::new(RefCell::new(State {
        settings,
        items: Vec::new(),
        downloaded_files: std::collections::BTreeMap::new(),
        page: 1,
        has_more: true,
        loading: false,
        downloaded_mode: false,
        search_token: 0,
        tx,
        rx,
    }));
    {
        let mut s = st.borrow_mut();
        scan_downloaded(&mut s);
    }

    let refs = UiRefs {
        window: window.clone(),
        query: query.clone(),
        grid: grid.clone(),
        status: status.clone(),
        downloaded_toggle: downloaded_toggle.clone(),
        cat_general: cat_general.clone(),
        cat_anime: cat_anime.clone(),
        cat_people: cat_people.clone(),
        purity_sfw: purity_sfw.clone(),
        purity_sketchy: purity_sketchy.clone(),
        purity_nsfw: purity_nsfw.clone(),
        sort_combo: sort_combo.clone(),
        res_combo: res_combo.clone(),
        ratio_combo: ratio_combo.clone(),
    };

    // wire actions
    {
        let stc = st.clone();
        let r = refs.clone();
        search_btn.connect_clicked(move |_| trigger_search(stc.clone(), r.clone(), true));
    }
    {
        let stc = st.clone();
        let r = refs.clone();
        query.connect_activate(move |_| trigger_search(stc.clone(), r.clone(), true));
    }
    {
        let stc = st.clone();
        let r = refs.clone();
        refresh_btn.connect_clicked(move |_| trigger_search(stc.clone(), r.clone(), true));
    }
    {
        let stc = st.clone();
        let r = refs.clone();
        downloaded_toggle.connect_toggled(move |btn| {
            {
                let mut s = stc.borrow_mut();
                s.downloaded_mode = btn.is_active();
            }
            if btn.is_active() {
                load_downloaded_items(stc.clone(), r.clone());
            } else {
                trigger_search(stc.clone(), r.clone(), true);
            }
        });
    }

    // filter changes trigger new search (except purity guard)
    for cb in [&cat_general, &cat_anime, &cat_people, &purity_sfw] {
        let stc = st.clone();
        let r = refs.clone();
        cb.connect_toggled(move |_| {
            sync_settings_from_ui(&stc, &r);
            trigger_search(stc.clone(), r.clone(), true);
        });
    }
    {
        let stc = st.clone();
        let r = refs.clone();
        purity_sketchy.connect_toggled(move |btn| {
            if btn.is_active() && stc.borrow().settings.api_key.trim().is_empty() {
                btn.set_active(false);
                r.status.set_text("Для Sketchy-контента нужен API-ключ (настройки)");
                return;
            }
            sync_settings_from_ui(&stc, &r);
            trigger_search(stc.clone(), r.clone(), true);
        });
    }
    {
        let stc = st.clone();
        let r = refs.clone();
        purity_nsfw.connect_toggled(move |btn| {
            if btn.is_active() && stc.borrow().settings.api_key.trim().is_empty() {
                btn.set_active(false);
                r.status.set_text("Для NSFW-контента нужен API-ключ (настройки)");
                return;
            }
            sync_settings_from_ui(&stc, &r);
            trigger_search(stc.clone(), r.clone(), true);
        });
    }
    for combo in [&sort_combo, &res_combo, &ratio_combo] {
        let stc = st.clone();
        let r = refs.clone();
        combo.connect_changed(move |_| {
            sync_settings_from_ui(&stc, &r);
            trigger_search(stc.clone(), r.clone(), true);
        });
    }

    {
        let stc = st.clone();
        let r = refs.clone();
        settings_btn.connect_clicked(move |_| show_settings_dialog(stc.clone(), r.clone()));
    }
    {
        let r = refs.clone();
        about_btn.connect_clicked(move |_| show_about_dialog(&r.window));
    }

    // infinite scroll
    {
        let stc = st.clone();
        let r = refs.clone();
        let adj = scrolled.vadjustment();
        adj.connect_value_changed(move |adj| {
            let near_bottom = adj.value() + adj.page_size() >= adj.upper() - 200.0;
            if near_bottom {
                maybe_load_more(stc.clone(), r.clone());
            }
        });
    }

    // message pump
    {
        let stc = st.clone();
        let r = refs.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            drain_messages(stc.clone(), r.clone());
            glib::ControlFlow::Continue
        });
    }

    // initial search
    trigger_search(st.clone(), refs.clone(), true);

    window.present();
}

fn sync_settings_from_ui(st: &AppRef, r: &UiRefs) {
    let mut s = st.borrow_mut();
    s.settings.last_query = r.query.text().to_string();
    s.settings.cat_general = r.cat_general.is_active();
    s.settings.cat_anime = r.cat_anime.is_active();
    s.settings.cat_people = r.cat_people.is_active();
    s.settings.purity_sfw = r.purity_sfw.is_active();
    s.settings.purity_sketchy = r.purity_sketchy.is_active();
    s.settings.purity_nsfw = r.purity_nsfw.is_active();
    s.settings.sort_index = r.sort_combo.active().unwrap_or(5) as usize;
    s.settings.resolution_index = r.res_combo.active().unwrap_or(0) as usize;
    s.settings.ratio_index = r.ratio_combo.active().unwrap_or(0) as usize;
    settings::save_settings(&s.settings);
}

fn trigger_search(st: AppRef, r: UiRefs, reset: bool) {
    sync_settings_from_ui(&st, &r);
    let (downloaded_mode, query, token, tx, settings_snap, page) = {
        let mut s = st.borrow_mut();
        if s.loading && !reset { return; }
        if reset {
            s.page = 1;
            s.has_more = true;
            s.items.clear();
            clear_grid(&r.grid);
        }
        s.loading = true;
        s.search_token += 1;
        let token = s.search_token;
        let page = if reset { 1 } else { s.page };
        (s.downloaded_mode, r.query.text().to_string().trim().to_string(), token, s.tx.clone(), s.settings.clone(), page)
    };

    r.status.set_text("Загрузка...");

    if downloaded_mode {
        load_downloaded_items(st, r);
        return;
    }

    std::thread::spawn(move || {
        let q = SearchQuery {
            query,
            page,
            api_key: settings_snap.api_key,
            cat_general: settings_snap.cat_general,
            cat_anime: settings_snap.cat_anime,
            cat_people: settings_snap.cat_people,
            purity_sfw: settings_snap.purity_sfw,
            purity_sketchy: settings_snap.purity_sketchy,
            purity_nsfw: settings_snap.purity_nsfw,
            sort_index: settings_snap.sort_index,
            resolution_index: settings_snap.resolution_index,
            ratio_index: settings_snap.ratio_index,
        };
        let res = api::search_wallpapers(&q, SEARCH_TIMEOUT_SECS);
        let msg = match res {
            Some((items, meta)) => {
                let last_page = meta.last_page;
                let has_more = !items.is_empty() && page < last_page;
                Msg::SearchDone { reset, items, has_more, token, notify_empty: reset }
            }
            None => Msg::SearchError { reset, token },
        };
        let _ = tx.send(msg);
    });
}

fn maybe_load_more(st: AppRef, r: UiRefs) {
    let can = {
        let s = st.borrow();
        !s.loading && s.has_more && !s.downloaded_mode && !s.items.is_empty()
    };
    if !can { return; }
    {
        let mut s = st.borrow_mut();
        s.page += 1;
    }
    // load next page (append)
    sync_settings_from_ui(&st, &r);
    let (query, token, tx, settings_snap, page) = {
        let mut s = st.borrow_mut();
        s.loading = true;
        s.search_token += 1;
        (r.query.text().to_string().trim().to_string(), s.search_token, s.tx.clone(), s.settings.clone(), s.page)
    };
    r.status.set_text("Загрузка...");
    std::thread::spawn(move || {
        let q = SearchQuery {
            query,
            page,
            api_key: settings_snap.api_key,
            cat_general: settings_snap.cat_general,
            cat_anime: settings_snap.cat_anime,
            cat_people: settings_snap.cat_people,
            purity_sfw: settings_snap.purity_sfw,
            purity_sketchy: settings_snap.purity_sketchy,
            purity_nsfw: settings_snap.purity_nsfw,
            sort_index: settings_snap.sort_index,
            resolution_index: settings_snap.resolution_index,
            ratio_index: settings_snap.ratio_index,
        };
        let res = api::search_wallpapers(&q, SEARCH_TIMEOUT_SECS);
        let msg = match res {
            Some((items, meta)) => {
                let last_page = meta.last_page;
                let has_more = !items.is_empty() && page < last_page;
                Msg::SearchDone { reset: false, items, has_more, token, notify_empty: false }
            }
            None => Msg::SearchError { reset: false, token },
        };
        let _ = tx.send(msg);
    });
}

fn scan_downloaded(state: &mut State) {
    state.downloaded_files.clear();
    let raw = settings::normalize_path(&state.settings.download_path);
    let download_path = if raw.is_empty() { cache::default_download_dir() } else { PathBuf::from(raw) };
    if let Ok(rd) = std::fs::read_dir(&download_path) {
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort_by_key(|p| {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let group = match ext.as_str() { "jpg" => 0u8, "jpeg" => 1, "png" => 2, _ => 3 };
            (group, p.clone())
        });
        for path in entries {
            if !path.is_file() { continue; }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if !cache::is_image_ext(&ext) { continue; }
            let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let w_id = cache::extract_wallpaper_id(fname);
            if !w_id.is_empty() {
                state.downloaded_files.insert(w_id, path.to_string_lossy().to_string());
            }
        }
    }
    for item in state.items.iter_mut() {
        item.local_path = state.downloaded_files.get(&item.wallpaper_id).cloned();
    }
}

fn load_downloaded_items(st: AppRef, r: UiRefs) {
    let items = {
        let mut s = st.borrow_mut();
        scan_downloaded(&mut s);
        let mut items: Vec<WallpaperItem> = Vec::new();
        for (w_id, local_path) in s.downloaded_files.iter() {
            items.push(WallpaperItem {
                wallpaper_id: w_id.clone(),
                thumb_url: local_path.clone(),
                full_url: local_path.clone(),
                path: String::new(),
                extension: std::path::Path::new(local_path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase(),
                resolution: String::new(),
                width: 0,
                height: 0,
                colors: Vec::new(),
                tags: Vec::new(),
                local_path: Some(local_path.clone()),
            });
        }
        items.sort_by(|a, b| a.wallpaper_id.cmp(&b.wallpaper_id));
        s.items = items.clone();
        s.loading = false;
        s.has_more = false;
        s.page = 1;
        items
    };
    render_items(&st, &r, &items, true);
    r.status.set_text(&format!("Скачанные: {}", items.len()));
}

fn clear_grid(grid: &FlowBox) {
    while let Some(child) = grid.first_child() {
        grid.remove(&child);
    }
}

fn render_items(st: &AppRef, r: &UiRefs, items: &[WallpaperItem], reset: bool) {
    if reset {
        clear_grid(&r.grid);
    }
    for item in items {
        let child = make_card(st, r, item);
        r.grid.insert(&child, -1);
    }
}

fn make_card(st: &AppRef, r: &UiRefs, item: &WallpaperItem) -> FlowBoxChild {
    let overlay = Overlay::new();

    let picture = Picture::new();
    picture.set_height_request(220);
    picture.set_hexpand(true);
    picture.set_can_shrink(true);
    picture.set_content_fit(gtk4::ContentFit::Cover);
    overlay.set_child(Some(&picture));

    let id_label = Label::new(Some(&item.wallpaper_id));
    id_label.set_halign(Align::Start);
    id_label.set_valign(Align::End);
    id_label.set_margin_start(6);
    id_label.set_margin_bottom(6);
    id_label.add_css_class("osd");
    overlay.add_overlay(&id_label);

    let btn = Button::new();
    btn.set_child(Some(&overlay));
    btn.add_css_class("flat");

    let stc = st.clone();
    let rc = r.clone();
    let itemc = item.clone();
    btn.connect_clicked(move |_| open_full_view(stc.clone(), rc.clone(), itemc.clone()));

    let child = FlowBoxChild::new();
    child.set_child(Some(&btn));

    // async thumb load
    let source = item.image_source();
    let tx = st.borrow().tx.clone();
    if !source.is_empty() {
        let src2 = source.clone();
        std::thread::spawn(move || {
            if let Some(bytes) = images::load_image_bytes(&src2) {
                let _ = tx.send(Msg::ThumbLoaded { url: src2, bytes });
            }
        });
    }
    picture.set_tooltip_text(Some(&source));

    child
}

fn drain_messages(st: AppRef, r: UiRefs) {
    let mut msgs = Vec::new();
    {
        let s = st.borrow();
        while let Ok(m) = s.rx.try_recv() {
            msgs.push(m);
        }
    }
    for msg in msgs {
        match msg {
            Msg::SearchDone { reset, items, has_more, token, notify_empty } => {
                let current = st.borrow().search_token;
                if token != current { continue; }
                {
                    let mut s = st.borrow_mut();
                    s.loading = false;
                    s.has_more = has_more;
                    if reset {
                        s.items = items.clone();
                    } else {
                        s.items.extend(items.clone());
                    }
                    // refresh local_path flags
                    let downloaded = s.downloaded_files.clone();
                    for it in s.items.iter_mut() {
                        it.local_path = downloaded.get(&it.wallpaper_id).cloned();
                    }
                }
                let render_list = if reset { st.borrow().items.clone() } else { items };
                render_items(&st, &r, &render_list, reset);
                let count = st.borrow().items.len();
                if count == 0 && notify_empty {
                    r.status.set_text("Ничего не найдено");
                } else {
                    r.status.set_text(&format!("Найдено: {}", count));
                }
            }
            Msg::SearchError { reset: _, token } => {
                if token != st.borrow().search_token { continue; }
                st.borrow_mut().loading = false;
                r.status.set_text("Ошибка загрузки");
            }
            Msg::ThumbLoaded { url, bytes } => {
                apply_texture_to_grid(&r.grid, &url, &bytes);
            }
            Msg::Saved { wallpaper_id, path } => {
                {
                    let mut s = st.borrow_mut();
                    s.downloaded_files.insert(wallpaper_id.clone(), path.clone());
                    for it in s.items.iter_mut() {
                        if it.wallpaper_id == wallpaper_id {
                            it.local_path = Some(path.clone());
                        }
                    }
                }
                r.status.set_text(&format!("Сохранено: {path}"));
            }
            Msg::SaveError(err) => {
                r.status.set_text(&format!("Ошибка сохранения: {err}"));
            }
            Msg::WallpaperSet(msg) => {
                r.status.set_text(&msg);
            }
            Msg::TagsLoaded { wallpaper_id, names } => {
                if let Some(win) = find_full_window(&r.window, &wallpaper_id) {
                    // store tags in title fallback? no-op; tags are shown via dialog rebuild in open_full_view.
                    let _ = (win, names);
                }
            }
        }
    }
}

fn apply_texture_to_grid(grid: &FlowBox, url: &str, bytes: &[u8]) {
    let bytes_g = Bytes::from(bytes);
    let texture = match Texture::from_bytes(&bytes_g) {
        Ok(t) => t,
        Err(_) => return,
    };
    let mut child = grid.first_child();
    while let Some(widget) = child {
        if let Some(fbc) = widget.downcast_ref::<FlowBoxChild>() {
            if let Some(btn) = fbc.child().and_then(|c| c.downcast::<Button>().ok()) {
                if let Some(overlay) = btn.child().and_then(|c| c.downcast::<Overlay>().ok()) {
                    if let Some(pic) = overlay.child().and_then(|c| c.downcast::<Picture>().ok()) {
                        if pic.tooltip_text().as_deref() == Some(url) {
                            pic.set_paintable(Some(&texture));
                        }
                    }
                }
            }
        }
        child = widget.next_sibling();
    }
}

fn find_full_window(_parent: &ApplicationWindow, _id: &str) -> Option<ApplicationWindow> {
    None
}

fn open_full_view(st: AppRef, r: UiRefs, item: WallpaperItem) {
    let win = ApplicationWindow::builder()
        .transient_for(&r.window)
        .title(&format!("Wallhaven {}", item.wallpaper_id))
        .default_width(1000)
        .default_height(700)
        .build();
    win.set_icon_name(Some("cc.wallhaven.Viewer"));

    let root = GtkBox::new(Orientation::Vertical, 8);
    root.set_margin_top(8);
    root.set_margin_bottom(8);
    root.set_margin_start(8);
    root.set_margin_end(8);

    let info = Label::new(Some(&format!("ID: {}  {}", item.wallpaper_id, {
        if !item.resolution.is_empty() { item.resolution.clone() } else if item.width > 0 && item.height > 0 { format!("{}x{}", item.width, item.height) } else { String::new() }
    })));
    info.set_xalign(0.0);

    let picture = Picture::new();
    picture.set_hexpand(true);
    picture.set_vexpand(true);
    picture.set_can_shrink(true);
    picture.set_content_fit(gtk4::ContentFit::Contain);

    let scrolled = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&picture)
        .build();

    let actions = GtkBox::new(Orientation::Horizontal, 8);
    let save_btn = Button::with_label("Сохранить");
    let set_wp_btn = Button::with_label("Установить обои");
    let open_btn = Button::with_label("Открыть на сайте");
    let close_btn = Button::with_label("Закрыть");
    actions.append(&save_btn);
    actions.append(&set_wp_btn);
    actions.append(&open_btn);
    actions.append(&close_btn);

    let tags_box = GtkBox::new(Orientation::Horizontal, 6);
    tags_box.set_halign(Align::Start);
    let tags_label = Label::new(Some("Теги:"));
    tags_box.append(&tags_label);

    let status = Label::new(Some(if item.local_path.clone().unwrap_or_default().is_empty() { "" } else { "Скачано" }));
    status.set_xalign(0.0);

    root.append(&info);
    root.append(&scrolled);
    root.append(&actions);
    root.append(&tags_box);
    root.append(&status);
    win.set_child(Some(&root));

    // load full image (poll result on main thread; GTK widgets are not Send)
    let full_source = item.local_path.clone().filter(|p| !p.is_empty()).unwrap_or_else(|| item.full_url.clone());
    let full_bytes: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>> = std::sync::Arc::new(std::sync::Mutex::new(None));
    let full_bytes2 = full_bytes.clone();
    std::thread::spawn(move || {
        if let Some(bytes) = images::load_image_bytes(&full_source) {
            *full_bytes2.lock().unwrap() = Some(bytes);
        }
    });
    let pic_clone = picture.clone();
    glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
        let bytes_opt = full_bytes.lock().unwrap().take();
        if let Some(bytes) = bytes_opt {
            let bytes_g = Bytes::from(&bytes);
            if let Ok(tex) = Texture::from_bytes(&bytes_g) {
                pic_clone.set_paintable(Some(&tex));
            }
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });

    // tags: if item has tags show them, otherwise fetch
    let initial_tags: Vec<String> = item.tags.iter().map(|t| t.name.clone()).filter(|n| !n.is_empty()).collect();
    if initial_tags.is_empty() {
        let wid = item.wallpaper_id.clone();
        let names_shared: std::sync::Arc<std::sync::Mutex<Option<Vec<String>>>> = std::sync::Arc::new(std::sync::Mutex::new(None));
        let names_shared2 = names_shared.clone();
        std::thread::spawn(move || {
            if let Some(info) = api::get_wallpaper_info(&wid, INFO_LOAD_TIMEOUT_SECS) {
                let names: Vec<String> = info.tags.into_iter().map(|t| t.name).filter(|n| !n.trim().is_empty()).collect();
                *names_shared2.lock().unwrap() = Some(names);
            } else {
                *names_shared2.lock().unwrap() = Some(Vec::new());
            }
        });
        let tags_box_clone = tags_box.clone();
        let st_clone = st.clone();
        let r_clone = r.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
            let names_opt = names_shared.lock().unwrap().take();
            if let Some(names) = names_opt {
                if !names.is_empty() {
                    populate_tags(&tags_box_clone, &st_clone, &r_clone, names);
                }
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    } else {
        populate_tags(&tags_box, &st, &r, initial_tags);
    }

    let wallpaper_id = item.wallpaper_id.clone();
    let full_url = item.full_url.clone();
    let local_path = item.local_path.clone().unwrap_or_default();
    let status_clone = status.clone();
    let st_save = st.clone();
    let r_save = r.clone();
    let win_close = win.clone();

    save_btn.connect_clicked(move |_| {
        let wid = wallpaper_id.clone();
        let furl = full_url.clone();
        let _lpath = local_path.clone();
        let tx = st_save.borrow().tx.clone();
        let settings_snap = st_save.borrow().settings.clone();
        let status_clone2 = status_clone.clone();
        status_clone2.set_text("Сохранение...");
        std::thread::spawn(move || {
            let raw = settings::normalize_path(&settings_snap.download_path);
            let download_dir = if raw.is_empty() { cache::default_download_dir() } else { PathBuf::from(raw) };
            let _ = std::fs::create_dir_all(&download_dir);
            let ext = furl.rsplit('.').next().unwrap_or("jpg");
            let ext = if ext.len() > 5 { "jpg" } else { ext };
            let name = if wid.is_empty() { format!("wallhaven.{}", ext) } else { format!("wallhaven-{}.{}", wid, ext) };
            let dest = download_dir.join(name);
            match wallpaper::download_to(&furl, &dest, DOWNLOAD_TIMEOUT_SECS) {
                Ok(()) => {
                    wallpaper::write_sidecar(&dest, &wid);
                    let _ = tx.send(Msg::Saved { wallpaper_id: wid, path: dest.to_string_lossy().to_string() });
                }
                Err(e) => {
                    let _ = tx.send(Msg::SaveError(e));
                }
            }
        });
        let _ = (&r_save, &win_close);
    });

    let status_set = status.clone();
    let st_set = st.clone();
    let local_for_set = item.local_path.clone().unwrap_or_default();
    set_wp_btn.connect_clicked(move |_| {
        let path = local_for_set.clone();
        if path.is_empty() {
            status_set.set_text("Сначала сохраните изображение");
            return;
        }
        let tx = st_set.borrow().tx.clone();
        let status_set2 = status_set.clone();
        let msg_shared: std::sync::Arc<std::sync::Mutex<Option<String>>> = std::sync::Arc::new(std::sync::Mutex::new(None));
        let msg_shared2 = msg_shared.clone();
        std::thread::spawn(move || {
            let ok = wallpaper::set_desktop_wallpaper(&path);
            let msg = if ok {
                "Обои установлены".to_string()
            } else {
                "Не удалось установить обои".to_string()
            };
            let _ = tx.send(Msg::WallpaperSet(msg.clone()));
            *msg_shared2.lock().unwrap() = Some(msg);
        });
        let status_set3 = status_set2.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
            let msg_opt = msg_shared.lock().unwrap().take();
            if let Some(msg) = msg_opt {
                status_set3.set_text(&msg);
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    });

    let wid_open = item.wallpaper_id.clone();
    open_btn.connect_clicked(move |_| {
        wallpaper::open_in_browser(&wid_open);
    });

    let win_close2 = win.clone();
    close_btn.connect_clicked(move |_| win_close2.close());

    win.present();
}

fn populate_tags(tags_box: &GtkBox, st: &AppRef, r: &UiRefs, names: Vec<String>) {
    // remove old tag buttons (keep first label)
    let mut children = Vec::new();
    let mut child = tags_box.first_child();
    while let Some(w) = child {
        children.push(w.clone());
        child = w.next_sibling();
    }
    for (i, w) in children.into_iter().enumerate() {
        if i == 0 { continue; }
        tags_box.remove(&w);
    }
    for name in names {
        let name_trim = name.trim().to_string();
        if name_trim.is_empty() { continue; }
        let b = Button::with_label(&format!("#{name_trim}"));
        let stc = st.clone();
        let rc = r.clone();
        let q = name_trim.clone();
        b.connect_clicked(move |_| {
            rc.query.set_text(&q);
            trigger_search(stc.clone(), rc.clone(), true);
        });
        tags_box.append(&b);
    }
}

fn show_settings_dialog(st: AppRef, r: UiRefs) {
    let win = ApplicationWindow::builder()
        .transient_for(&r.window)
        .modal(true)
        .title("Настройки")
        .default_width(520)
        .default_height(260)
        .build();

    let root = GtkBox::new(Orientation::Vertical, 10);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(12);
    root.set_margin_end(12);

    let settings_snap = st.borrow().settings.clone();

    let api_row = GtkBox::new(Orientation::Horizontal, 8);
    api_row.append(&Label::new(Some("API ключ (для NSFW/Sketchy):")));
    let api_entry = Entry::builder().hexpand(true).text(&settings_snap.api_key).build();
    api_row.append(&api_entry);

    let path_row = GtkBox::new(Orientation::Horizontal, 8);
    path_row.append(&Label::new(Some("Папка загрузок:")));
    let path_entry = Entry::builder().hexpand(true).text(&settings_snap.download_path).build();
    let browse = Button::with_label("Выбрать...");
    path_row.append(&path_entry);
    path_row.append(&browse);

    let cols_row = GtkBox::new(Orientation::Horizontal, 8);
    cols_row.append(&Label::new(Some("Колонки:")));
    let cols_entry = Entry::builder().text(&settings_snap.columns).width_chars(5).build();
    cols_row.append(&cols_entry);

    let actions = GtkBox::new(Orientation::Horizontal, 8);
    actions.set_halign(Align::End);
    let cancel = Button::with_label("Отмена");
    let save = Button::with_label("Сохранить");
    actions.append(&cancel);
    actions.append(&save);

    root.append(&api_row);
    root.append(&path_row);
    root.append(&cols_row);
    root.append(&actions);
    win.set_child(Some(&root));

    {
        let win2 = win.clone();
        let path_entry2 = path_entry.clone();
        browse.connect_clicked(move |_| {
            let dialog = gtk4::FileDialog::builder().title("Папка загрузок").modal(true).build();
            let win3 = win2.clone();
            let path_entry3 = path_entry2.clone();
            dialog.select_folder(Some(&win2), gtk4::gio::Cancellable::NONE, move |res| {
                if let Ok(file) = res {
                    if let Some(path) = file.path() {
                        path_entry3.set_text(&path.to_string_lossy());
                    }
                }
                let _ = &win3;
            });
        });
    }

    {
        let win2 = win.clone();
        cancel.connect_clicked(move |_| win2.close());
    }
    {
        let win2 = win.clone();
        let stc = st.clone();
        save.connect_clicked(move |_| {
            {
                let mut s = stc.borrow_mut();
                s.settings.api_key = api_entry.text().to_string();
                s.settings.download_path = path_entry.text().to_string();
                let cols = cols_entry.text().to_string();
                s.settings.columns = cols;
                settings::save_settings(&s.settings);
            }
            r.status.set_text("Настройки сохранены");
            win2.close();
        });
    }

    win.present();
}

fn show_about_dialog(parent: &ApplicationWindow) {
    let win = ApplicationWindow::builder()
        .transient_for(parent)
        .modal(true)
        .title("О программе")
        .default_width(420)
        .default_height(180)
        .build();
    let root = GtkBox::new(Orientation::Vertical, 10);
    root.set_margin_top(16);
    root.set_margin_bottom(16);
    root.set_margin_start(16);
    root.set_margin_end(16);
    let title = Label::new(Some("Wallhaven Viewer"));
    title.add_css_class("title-2");
    let text = Label::new(Some("Rust/GTK4 порт Wallhaven Viewer.\nДва варианта интерфейса: GTK4 и egui (Qt-path)."));
    text.set_wrap(true);
    text.set_xalign(0.0);
    let close = Button::with_label("Закрыть");
    let win2 = win.clone();
    close.connect_clicked(move |_| win2.close());
    root.append(&title);
    root.append(&text);
    root.append(&close);
    win.set_child(Some(&root));
    win.present();
}
