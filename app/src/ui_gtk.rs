#![cfg(all(target_os = "linux", feature = "ui-gtk"))]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use gdk4::{MemoryFormat, MemoryTexture};
use glib::variant::ToVariant;
use glib::Bytes;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, ComboBoxText, CssProvider,
    Entry, EventControllerMotion, FlowBox, FlowBoxChild, Image, Label, MenuButton, Orientation,
    Overlay, Picture, PolicyType, Popover, ScrolledWindow, SelectionMode, SpinButton,
    StyleContext, Switch, ToggleButton,
};

use crate::api::{
    self, SearchQuery, DOWNLOAD_TIMEOUT_SECS, INFO_LOAD_TIMEOUT_SECS, RATIO_OPTIONS,
    RESOLUTION_OPTIONS, SEARCH_TIMEOUT_SECS, SORT_OPTIONS,
};
use crate::cache;
use crate::icons::{self, Icon};
use crate::images;
use crate::layout::{
    DEFAULT_WINDOW_H, DEFAULT_WINDOW_W, MAX_SETTING_COLUMNS, MIN_COLUMNS, MIN_SETTING_COLUMNS,
};
use crate::models::{WallpaperInfo, WallpaperItem};
use crate::settings::{self, Settings};
use crate::wallpaper;

// Extra icons used by dialogs / preview (same 24x24 white-filled SVG language
// as app/assets/icons/*.svg, tinted at render time for the active GTK theme).
const ICON_WALLPAPER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#ffffff"><path d="M21 3H3c-1.1 0-2 .9-2 2v11c0 1.1.9 2 2 2h7v2H8v2h8v-2h-2v-2h7c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm0 13H3V5h18v11z"/></svg>"##;
const ICON_EXTERNAL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#ffffff"><path d="M19 19H5V5h7V3H5c-1.11 0-2 .9-2 2v14c0 1.1.89 2 2 2h14c1.1 0 2-.9 2-2v-7h-2v7zM14 3v2h3.59l-9.83 9.83 1.41 1.41L19 6.41V10h2V3h-7z"/></svg>"##;
const ICON_FOLDER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#ffffff"><path d="M20 6h-8l-2-2H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2zm0 12H4V8h16v10z"/></svg>"##;
const ICON_TRASH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#ffffff"><path d="M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z"/></svg>"##;

const APP_CSS: &str = r#"
.toolbar-icon-button { min-width: 40px; min-height: 34px; padding: 0; }
.toolbar-icon-button:checked { background-color: #3daee9; color: #ffffff; }
.inline-icon-button { min-width: 28px; min-height: 28px; padding: 0; }
.menu-item { padding: 8px 12px; min-width: 190px; }
.thumbnail { padding: 0; border-radius: 6px; box-shadow: none; }
.thumbnail:hover { box-shadow: 0 4px 12px rgba(0, 0, 0, 0.2); }
.thumbnail.downloaded { border: 2px solid #3daee9; border-radius: 6px; }
.downloaded-badge {
    background-color: #2ecc71;
    color: #ffffff;
    border-radius: 9px;
    min-width: 18px;
    min-height: 18px;
    padding: 0;
    font-size: 11px;
    font-weight: bold;
}
.card-id {
    background-color: rgba(0, 0, 0, 0.55);
    color: #ffffff;
    padding: 2px 6px;
    border-radius: 4px;
    font-size: 11px;
}
.linked > button { min-height: 34px; }
.linked > button:checked { background-color: #3daee9; color: #ffffff; }
.pill { border-radius: 20px; padding: 6px 12px; }
.full-image-area { background-color: #111111; border-radius: 12px; }
.about-title { font-size: 20px; font-weight: bold; }
.error { background-color: #da4453; color: #ffffff; border-radius: 8px; padding: 10px; }
"#;

const ICON_COLOR_ON_ACCENT: [u8; 3] = [0xfc, 0xfc, 0xfc];

#[derive(Clone)]
struct UiRefs {
    window: ApplicationWindow,
    query: Entry,
    grid: FlowBox,
    scrolled: ScrolledWindow,
    status: Label,
    cat_general: ToggleButton,
    cat_anime: ToggleButton,
    cat_people: ToggleButton,
    purity_sfw: ToggleButton,
    purity_sketchy: ToggleButton,
    purity_nsfw: ToggleButton,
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
}

struct CardWidgets {
    button: Button,
    badge: Label,
    picture: Picture,
    source: String,
}

struct State {
    settings: Settings,
    items: Vec<WallpaperItem>,
    downloaded_files: BTreeMap<String, String>,
    cards: HashMap<String, CardWidgets>,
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

/// Use the real GTK theme foreground instead of guessing dark mode from the
/// theme name: GNOME/Flatpak dark style is often exposed as `Adwaita` plus a
/// dark color scheme, which made hard-coded dark icons invisible.
fn icon_color(widget: &impl IsA<gtk4::Widget>) -> [u8; 3] {
    let rgba = widget.as_ref().style_context().color();
    let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [channel(rgba.red()), channel(rgba.green()), channel(rgba.blue())]
}

thread_local! {
    /// Callbacks that repaint bundled SVG icons in the current theme colour.
    static ICON_UPDATERS: RefCell<Vec<Box<dyn Fn([u8; 3])>>> = const { RefCell::new(Vec::new()) };
}

fn register_icon_updater(f: impl Fn([u8; 3]) + 'static) {
    ICON_UPDATERS.with(|updaters| updaters.borrow_mut().push(Box::new(f)));
}

fn refresh_icons(color: [u8; 3]) {
    ICON_UPDATERS.with(|updaters| {
        for update in updaters.borrow().iter() {
            update(color);
        }
    });
}

const PORTAL_APPEARANCE_NS: &str = "org.freedesktop.appearance";
const PORTAL_COLOR_SCHEME_KEY: &str = "color-scheme";

thread_local! {
    /// Keeps the session-bus connection (and its portal signal subscription)
    /// alive for the lifetime of the UI.
    static PORTAL_CONNECTION: RefCell<Option<gio::DBusConnection>> = const { RefCell::new(None) };
}

fn set_prefer_dark_theme(dark: bool) {
    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(dark);
    }
}

/// Portal `color-scheme` values: 0 = no preference, 1 = dark, 2 = light.
fn portal_scheme_is_dark(value: &glib::Variant) -> Option<bool> {
    let inner = value.as_variant().unwrap_or_else(|| value.clone());
    match inner.get::<u32>() {
        Some(1) => Some(true),
        Some(2) => Some(false),
        _ => None,
    }
}

/// Fallback for systems without the XDG Settings portal: read GNOME settings
/// directly with the `gsettings` helper if it is available.
fn gsettings_color_scheme_is_dark() -> Option<bool> {
    let output = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let scheme = String::from_utf8_lossy(&output.stdout).to_lowercase();
    if scheme.contains("prefer-dark") {
        return Some(true);
    }
    if scheme.contains("prefer-light") {
        return Some(false);
    }
    if !scheme.contains("default") {
        return None;
    }
    let theme = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "gtk-theme"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase())
        .unwrap_or_default();
    Some(theme.contains("dark"))
}

/// Plain GTK4 (without libadwaita) does not always resolve the desktop
/// dark/light preference at startup (notably under niri/xdg-desktop-portal).
/// Query the portal once, apply it to GtkSettings, and follow later changes.
fn apply_system_theme_at_startup() {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        if let Some(dark) = gsettings_color_scheme_is_dark() {
            set_prefer_dark_theme(dark);
        }
        return;
    };

    conn.signal_subscribe(
        Some("org.freedesktop.portal.Desktop"),
        Some("org.freedesktop.portal.Settings"),
        Some("SettingChanged"),
        Some("/org/freedesktop/portal/desktop"),
        None,
        gio::DBusSignalFlags::NONE,
        |_conn, _sender, _path, _iface, _signal, params| {
            let ns = params.child_value(0).get::<String>();
            let key = params.child_value(1).get::<String>();
            if ns.as_deref() != Some(PORTAL_APPEARANCE_NS)
                || key.as_deref() != Some(PORTAL_COLOR_SCHEME_KEY)
            {
                return;
            }
            if let Some(dark) = portal_scheme_is_dark(&params.child_value(2)) {
                set_prefer_dark_theme(dark);
            }
        },
    );

    let params = (PORTAL_APPEARANCE_NS, PORTAL_COLOR_SCHEME_KEY).to_variant();
    let reply = conn.call_sync(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
        "Read",
        Some(&params),
        None,
        gio::DBusCallFlags::NONE,
        800,
        gio::Cancellable::NONE,
    );
    let dark = match &reply {
        Ok(reply) => portal_scheme_is_dark(&reply.child_value(0)),
        Err(_) => gsettings_color_scheme_is_dark(),
    };
    if let Some(dark) = dark {
        set_prefer_dark_theme(dark);
    }

    PORTAL_CONNECTION.with(|slot| *slot.borrow_mut() = Some(conn));
}

fn svg_texture(svg: &str, px: u32, color: [u8; 3]) -> MemoryTexture {
    let data = icons::render_svg_rgba(svg, px, Some(color));
    let bytes = Bytes::from(data.as_slice());
    let tex = MemoryTexture::new(
        px as i32,
        px as i32,
        MemoryFormat::R8g8b8a8Premultiplied,
        &bytes,
        (px * 4) as usize,
    );
    tex
}

fn svg_image(svg: &str, px: u32, color: [u8; 3]) -> Image {
    let tex = svg_texture(svg, px, color);
    let img = Image::from_paintable(Some(&tex));
    img.set_pixel_size(px as i32);
    img
}

fn icon_image(icon: Icon, px: u32, color: [u8; 3]) -> Image {
    themed_svg_image(icon.svg(), px, color)
}

/// Build an icon image that re-renders itself when the GTK theme changes.
fn themed_svg_image(svg: &'static str, px: u32, color: [u8; 3]) -> Image {
    let img = svg_image(svg, px, color);
    let weak = img.downgrade();
    register_icon_updater(move |new_color| {
        if let Some(img) = weak.upgrade() {
            img.set_paintable(Some(&svg_texture(svg, px, new_color)));
        }
    });
    img
}

fn toolbar_icon_button(icon: Icon, tooltip: &str, color: [u8; 3]) -> Button {
    let btn = Button::new();
    btn.set_child(Some(&icon_image(icon, 18, color)));
    btn.set_tooltip_text(Some(tooltip));
    btn.add_css_class("toolbar-icon-button");
    btn.set_size_request(40, 34);
    btn
}

fn inline_icon_button(icon: Icon, tooltip: &str, color: [u8; 3]) -> Button {
    let btn = Button::new();
    btn.set_child(Some(&icon_image(icon, 16, color)));
    btn.set_tooltip_text(Some(tooltip));
    btn.add_css_class("inline-icon-button");
    btn.set_has_frame(false);
    btn
}

fn menu_row_button(icon: Icon, label: &str, color: [u8; 3]) -> Button {
    let btn = Button::new();
    let row = GtkBox::new(Orientation::Horizontal, 10);
    row.set_halign(Align::Start);
    row.set_valign(Align::Center);
    row.append(&icon_image(icon, 18, color));
    row.append(&Label::new(Some(label)));
    btn.set_child(Some(&row));
    btn.add_css_class("menu-item");
    btn.set_has_frame(false);
    btn
}

fn labeled_icon_button(
    svg: &str,
    label: &str,
    color: [u8; 3],
    tooltip: Option<&str>,
) -> (Button, Label) {
    let btn = Button::new();
    let row = GtkBox::new(Orientation::Horizontal, 6);
    row.set_halign(Align::Center);
    row.set_valign(Align::Center);
    row.append(&svg_image(svg, 16, color));
    let lbl = Label::new(Some(label));
    row.append(&lbl);
    btn.set_child(Some(&row));
    if let Some(tip) = tooltip {
        btn.set_tooltip_text(Some(tip));
    }
    (btn, lbl)
}

fn effective_columns(settings: &Settings) -> u32 {
    settings.columns_num().max(MIN_COLUMNS) as u32
}

fn apply_grid_columns(grid: &FlowBox, cols: u32) {
    grid.set_min_children_per_line(cols);
    grid.set_max_children_per_line(cols);
}

fn card_height_for(grid: &FlowBox, cols: u32) -> i32 {
    let width = grid.width();
    let avail = if width > 1 {
        width as f32
    } else {
        (DEFAULT_WINDOW_W - 32.0).max(320.0)
    };
    let cols_f = cols.max(1) as f32;
    let spacing = grid.column_spacing() as f32;
    let cell_w = ((avail - spacing * (cols_f - 1.0)) / cols_f).max(60.0);
    (cell_w * 0.7).max(80.0).round() as i32
}

fn update_card_heights(grid: &FlowBox, cols: u32) {
    let height = card_height_for(grid, cols);
    let mut child = grid.first_child();
    while let Some(widget) = child {
        if let Some(fbc) = widget.downcast_ref::<FlowBoxChild>() {
            if let Some(btn) = fbc.child().and_then(|c| c.downcast::<Button>().ok()) {
                if let Some(overlay) = btn.child().and_then(|c| c.downcast::<Overlay>().ok()) {
                    if let Some(pic) = overlay.child().and_then(|c| c.downcast::<Picture>().ok()) {
                        pic.set_height_request(height);
                    }
                }
            }
        }
        child = widget.next_sibling();
    }
}

fn build_ui(app: &Application) {
    let (tx, rx) = mpsc::channel::<Msg>();
    let settings = settings::load_settings();
    std::thread::spawn(|| {
        cache::clean_cache(cache::CACHE_MAX_AGE_DAYS, Some(cache::CACHE_MAX_TOTAL_MB))
    });

    // Original data/css/style.css parity + theme-aware tweaks for bundled icons.
    let provider = CssProvider::new();
    provider.load_from_data(APP_CSS);
    if let Some(display) = gdk4::Display::default() {
        StyleContext::add_provider_for_display(&display, &provider, 600);
    }

    gtk4::Window::set_default_icon_name("cc.wallhaven.Viewer");

    apply_system_theme_at_startup();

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

    let color = icon_color(&window);

    // Re-tint the bundled SVG icons when the desktop switches light/dark.
    if let Some(gtk_settings) = gtk4::Settings::default() {
        for prop in ["gtk-theme-name", "gtk-application-prefer-dark-theme"] {
            let weak = window.downgrade();
            gtk_settings.connect_notify_local(Some(prop), move |_, _| {
                if let Some(win) = weak.upgrade() {
                    glib::idle_add_local_once(move || refresh_icons(icon_color(&win)));
                }
            });
        }
    }

    // ---- Row 1: nav left, search right, menu (original QML/GTK toolbar) ----
    let top = GtkBox::new(Orientation::Horizontal, 10);
    let refresh_btn = toolbar_icon_button(Icon::Refresh, "Обновить", color);

    let downloaded_toggle = ToggleButton::new();
    let dl_img = Image::from_paintable(Some(&svg_texture(
        Icon::Download.svg(),
        18,
        color,
    )));
    dl_img.set_pixel_size(18);
    let dl_active = Rc::new(Cell::new(false));
    {
        let weak = dl_img.downgrade();
        let active = dl_active.clone();
        register_icon_updater(move |new_color| {
            if let Some(img) = weak.upgrade() {
                let tint = if active.get() {
                    ICON_COLOR_ON_ACCENT
                } else {
                    new_color
                };
                img.set_paintable(Some(&svg_texture(Icon::Download.svg(), 18, tint)));
            }
        });
    }
    downloaded_toggle.set_child(Some(&dl_img));
    downloaded_toggle.set_tooltip_text(Some("Только скачанные обои"));
    downloaded_toggle.add_css_class("toolbar-icon-button");
    downloaded_toggle.set_size_request(40, 34);
    {
        let img = dl_img.clone();
        let active = dl_active.clone();
        downloaded_toggle.connect_toggled(move |btn| {
            active.set(btn.is_active());
            let tint = if btn.is_active() {
                ICON_COLOR_ON_ACCENT
            } else {
                color
            };
            img.set_paintable(Some(&svg_texture(Icon::Download.svg(), 18, tint)));
        });
    }

    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);

    let search_box = GtkBox::new(Orientation::Horizontal, 4);
    let query = Entry::builder()
        .placeholder_text("Поиск обоев (например, cyberpunk)…")
        .hexpand(true)
        .build();
    query.set_text(&settings.last_query);
    let search_btn = inline_icon_button(Icon::Search, "Найти", color);
    let clear_btn = inline_icon_button(Icon::Clear, "Очистить", color);
    clear_btn.set_visible(!query.text().is_empty());
    {
        let clear = clear_btn.clone();
        query.connect_changed(move |entry| {
            clear.set_visible(!entry.text().is_empty());
        });
    }
    search_box.append(&query);
    search_box.append(&search_btn);
    search_box.append(&clear_btn);
    search_box.set_hexpand(true);

    let menu_btn = MenuButton::new();
    menu_btn.set_child(Some(&icon_image(Icon::Menu, 18, color)));
    menu_btn.set_tooltip_text(Some("Меню"));
    menu_btn.add_css_class("toolbar-icon-button");
    menu_btn.set_size_request(40, 34);
    let pop = Popover::new();
    let menu_box = GtkBox::new(Orientation::Vertical, 4);
    menu_box.set_margin_top(6);
    menu_box.set_margin_bottom(6);
    menu_box.set_margin_start(6);
    menu_box.set_margin_end(6);
    let menu_settings_btn = menu_row_button(Icon::Settings, "Настройки", color);
    let menu_about_btn = menu_row_button(Icon::About, "О программе", color);
    menu_box.append(&menu_settings_btn);
    menu_box.append(&menu_about_btn);
    pop.set_child(Some(&menu_box));
    menu_btn.set_popover(Some(&pop));

    top.append(&refresh_btn);
    top.append(&downloaded_toggle);
    top.append(&spacer);
    top.append(&search_box);
    top.append(&menu_btn);

    // ---- Row 2: filters (categories, purity, sort, resolution, ratio) ----
    let filters = GtkBox::new(Orientation::Horizontal, 16);
    filters.set_margin_start(6);
    filters.set_margin_end(6);

    let cat_box = GtkBox::new(Orientation::Horizontal, 0);
    cat_box.add_css_class("linked");
    let cat_general = ToggleButton::with_label("General");
    let cat_anime = ToggleButton::with_label("Anime");
    let cat_people = ToggleButton::with_label("People");
    cat_general.set_active(settings.cat_general);
    cat_anime.set_active(settings.cat_anime);
    cat_people.set_active(settings.cat_people);
    cat_box.append(&cat_general);
    cat_box.append(&cat_anime);
    cat_box.append(&cat_people);

    let purity_box = GtkBox::new(Orientation::Horizontal, 0);
    purity_box.add_css_class("linked");
    let purity_sfw = ToggleButton::with_label("SFW");
    let purity_sketchy = ToggleButton::with_label("Sketchy");
    let purity_nsfw = ToggleButton::with_label("NSFW");
    purity_sfw.set_active(settings.purity_sfw);
    purity_sketchy.set_active(settings.purity_sketchy);
    purity_nsfw.set_active(settings.purity_nsfw);
    purity_box.append(&purity_sfw);
    purity_box.append(&purity_sketchy);
    purity_box.append(&purity_nsfw);

    let filter_spacer = GtkBox::new(Orientation::Horizontal, 0);
    filter_spacer.set_hexpand(true);

    let sort_combo = ComboBoxText::new();
    for label in SORT_OPTIONS.iter() {
        sort_combo.append_text(label);
    }
    sort_combo.set_active(Some(
        settings
            .sort_index
            .min(SORT_OPTIONS.len().saturating_sub(1)) as u32,
    ));

    let res_combo = ComboBoxText::new();
    for (label, _) in RESOLUTION_OPTIONS.iter() {
        res_combo.append_text(label);
    }
    res_combo.set_active(Some(
        settings
            .resolution_index
            .min(RESOLUTION_OPTIONS.len().saturating_sub(1)) as u32,
    ));

    let ratio_combo = ComboBoxText::new();
    for (label, _) in RATIO_OPTIONS.iter() {
        ratio_combo.append_text(label);
    }
    ratio_combo.set_active(Some(
        settings
            .ratio_index
            .min(RATIO_OPTIONS.len().saturating_sub(1)) as u32,
    ));

    filters.append(&cat_box);
    filters.append(&purity_box);
    filters.append(&filter_spacer);
    filters.append(&Label::new(Some("Сортировка:")));
    filters.append(&sort_combo);
    filters.append(&Label::new(Some("Разрешение:")));
    filters.append(&res_combo);
    filters.append(&Label::new(Some("Соотношение:")));
    filters.append(&ratio_combo);

    let filters_scrolled = ScrolledWindow::builder()
        .min_content_height(50)
        .vscrollbar_policy(PolicyType::Never)
        .hscrollbar_policy(PolicyType::Automatic)
        .vexpand(false)
        .child(&filters)
        .build();

    let grid = FlowBox::new();
    grid.set_valign(Align::Start);
    grid.set_halign(Align::Fill);
    grid.set_hexpand(true);
    let initial_cols = effective_columns(&settings);
    apply_grid_columns(&grid, initial_cols);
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
    status.set_margin_start(6);

    root.append(&top);
    root.append(&filters_scrolled);
    root.append(&scrolled);
    root.append(&status);
    window.set_child(Some(&root));

    let st: AppRef = Rc::new(RefCell::new(State {
        settings,
        items: Vec::new(),
        downloaded_files: BTreeMap::new(),
        cards: HashMap::new(),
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
        scrolled: scrolled.clone(),
        status: status.clone(),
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

    // ---- wire actions ----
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
        let q = query.clone();
        clear_btn.connect_clicked(move |_| {
            q.set_text("");
            q.grab_focus();
        });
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
            let active = btn.is_active();
            {
                let mut s = stc.borrow_mut();
                s.downloaded_mode = active;
            }
            r.query.set_sensitive(!active);
            if active {
                load_downloaded_items(stc.clone(), r.clone());
            } else {
                trigger_search(stc.clone(), r.clone(), true);
            }
        });
    }

    for cb in [&cat_general, &cat_anime, &cat_people, &purity_sfw] {
        let stc = st.clone();
        let r = refs.clone();
        cb.connect_toggled(move |_| {
            sync_settings_from_ui(&stc, &r);
            trigger_search(stc.clone(), r.clone(), true);
        });
    }
    for (btn, label, message) in [
        (
            &purity_sketchy,
            "Sketchy",
            "Для Sketchy-контента нужен API-ключ (Настройки)",
        ),
        (
            &purity_nsfw,
            "NSFW",
            "Для NSFW-контента нужен API-ключ (Настройки)",
        ),
    ] {
        let stc = st.clone();
        let r = refs.clone();
        let suppress = Rc::new(Cell::new(false));
        let _ = label;
        btn.connect_toggled(move |btn| {
            if suppress.get() {
                return;
            }
            if btn.is_active() && stc.borrow().settings.api_key.trim().is_empty() {
                suppress.set(true);
                btn.set_active(false);
                suppress.set(false);
                r.status.set_text(message);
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
        let p = pop.clone();
        menu_settings_btn.connect_clicked(move |_| {
            p.popdown();
            show_settings_dialog(stc.clone(), r.clone());
        });
    }
    {
        let r = refs.clone();
        let p = pop.clone();
        menu_about_btn.connect_clicked(move |_| {
            p.popdown();
            show_about_dialog(&r.window);
        });
    }

    // Keep thumbnails proportional to the window/column count (QML cellHeight = cellWidth * 0.7).
    {
        let stw = st.clone();
        grid.connect_notify_local(Some("width"), move |grid, _| {
            let cols = effective_columns(&stw.borrow().settings);
            update_card_heights(grid, cols);
        });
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

fn merge_ui_search_into(settings: &mut Settings, r: &UiRefs) {
    settings.last_query = r.query.text().to_string();
    settings.cat_general = r.cat_general.is_active();
    settings.cat_anime = r.cat_anime.is_active();
    settings.cat_people = r.cat_people.is_active();
    settings.purity_sfw = r.purity_sfw.is_active();
    settings.purity_sketchy = r.purity_sketchy.is_active();
    settings.purity_nsfw = r.purity_nsfw.is_active();
    settings.sort_index = r.sort_combo.active().unwrap_or(5) as usize;
    settings.resolution_index = r.res_combo.active().unwrap_or(0) as usize;
    settings.ratio_index = r.ratio_combo.active().unwrap_or(0) as usize;
}

fn sync_settings_from_ui(st: &AppRef, r: &UiRefs) {
    let mut s = st.borrow_mut();
    merge_ui_search_into(&mut s.settings, r);
    settings::save_settings(&s.settings);
}

fn trigger_search(st: AppRef, r: UiRefs, reset: bool) {
    sync_settings_from_ui(&st, &r);
    let (downloaded_mode, query, token, tx, settings_snap, page) = {
        let mut s = st.borrow_mut();
        if s.loading && !reset {
            return;
        }
        if reset {
            s.page = 1;
            s.has_more = true;
            s.items.clear();
            clear_grid(&r.grid);
            s.cards.clear();
        }
        s.loading = true;
        s.search_token += 1;
        let token = s.search_token;
        let page = if reset { 1 } else { s.page };
        (
            s.downloaded_mode,
            r.query.text().to_string().trim().to_string(),
            token,
            s.tx.clone(),
            s.settings.clone(),
            page,
        )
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
                Msg::SearchDone {
                    reset,
                    items,
                    has_more,
                    token,
                    notify_empty: reset,
                }
            }
            None => Msg::SearchError { token },
        };
        let _ = tx.send(msg);
    });
}

fn maybe_load_more(st: AppRef, r: UiRefs) {
    let can = {
        let s = st.borrow();
        !s.loading && s.has_more && !s.downloaded_mode && !s.items.is_empty()
    };
    if !can {
        return;
    }
    {
        let mut s = st.borrow_mut();
        s.page += 1;
    }
    // load next page (append)
    sync_settings_from_ui(&st, &r);
    let (query, token, tx, settings_snap, page) = {
        let mut s = st.borrow_mut();
        if s.loading {
            return;
        }
        s.loading = true;
        s.search_token += 1;
        (
            r.query.text().to_string().trim().to_string(),
            s.search_token,
            s.tx.clone(),
            s.settings.clone(),
            s.page,
        )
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
                Msg::SearchDone {
                    reset: false,
                    items,
                    has_more,
                    token,
                    notify_empty: false,
                }
            }
            None => Msg::SearchError { token },
        };
        let _ = tx.send(msg);
    });
}

fn refresh_cards_state(state: &mut State) {
    let downloaded: BTreeMap<String, String> = state.downloaded_files.clone();
    for item in state.items.iter_mut() {
        item.local_path = downloaded.get(&item.wallpaper_id).cloned();
    }
    for (id, cw) in state.cards.iter() {
        let is_dl = downloaded.contains_key(id);
        cw.badge.set_visible(is_dl);
        if is_dl {
            cw.button.add_css_class("downloaded");
        } else {
            cw.button.remove_css_class("downloaded");
        }
    }
}

fn scan_downloaded(state: &mut State) {
    state.downloaded_files.clear();
    let raw = settings::normalize_path(&state.settings.download_path);
    let download_path = if raw.is_empty() {
        cache::default_download_dir()
    } else {
        PathBuf::from(raw)
    };
    if let Ok(rd) = std::fs::read_dir(&download_path) {
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort_by_key(|p| {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let group = match ext.as_str() {
                "jpg" => 0u8,
                "jpeg" => 1,
                "png" => 2,
                _ => 3,
            };
            (group, p.clone())
        });
        for path in entries {
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !cache::is_image_ext(&ext) {
                continue;
            }
            let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let w_id = cache::extract_wallpaper_id(fname);
            if !w_id.is_empty() {
                state
                    .downloaded_files
                    .insert(w_id, path.to_string_lossy().to_string());
            }
        }
    }
    refresh_cards_state(state);
}

fn load_downloaded_items(st: AppRef, r: UiRefs) {
    let items = {
        let mut s = st.borrow_mut();
        scan_downloaded(&mut s);
        let mut items: Vec<WallpaperItem> = Vec::new();
        for (w_id, local_path) in s.downloaded_files.iter() {
            let full_url = api::build_wallpaper_url(w_id, api::WALLPAPER_URL_DEFAULT_EXTENSION);
            items.push(WallpaperItem {
                wallpaper_id: w_id.clone(),
                thumb_url: local_path.clone(),
                full_url,
                path: String::new(),
                extension: Path::new(local_path)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase(),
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
    refresh_cards_state(&mut st.borrow_mut());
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
        st.borrow_mut().cards.clear();
    }
    for item in items {
        let (child, cw) = make_card(st, r, item);
        st.borrow_mut()
            .cards
            .insert(item.wallpaper_id.clone(), cw);
        r.grid.insert(&child, -1);
    }
    let cols = effective_columns(&st.borrow().settings);
    update_card_heights(&r.grid, cols);
}

fn make_card(st: &AppRef, r: &UiRefs, item: &WallpaperItem) -> (FlowBoxChild, CardWidgets) {
    let overlay = Overlay::new();
    overlay.set_hexpand(true);

    let picture = Picture::new();
    let cols = effective_columns(&st.borrow().settings);
    picture.set_height_request(card_height_for(&r.grid, cols));
    picture.set_hexpand(true);
    picture.set_can_shrink(true);
    picture.set_content_fit(gtk4::ContentFit::Cover);
    overlay.set_child(Some(&picture));

    let id_label = Label::new(Some(&item.wallpaper_id));
    id_label.set_halign(Align::Start);
    id_label.set_valign(Align::End);
    id_label.set_margin_start(6);
    id_label.set_margin_bottom(6);
    id_label.add_css_class("card-id");
    id_label.set_visible(false);
    overlay.add_overlay(&id_label);

    let badge = Label::new(Some("✓"));
    badge.set_halign(Align::End);
    badge.set_valign(Align::End);
    badge.set_margin_end(10);
    badge.set_margin_bottom(10);
    badge.add_css_class("downloaded-badge");
    badge.set_size_request(18, 18);
    let downloaded = item.is_downloaded();
    badge.set_visible(downloaded);
    overlay.add_overlay(&badge);

    let btn = Button::new();
    btn.set_child(Some(&overlay));
    btn.add_css_class("thumbnail");
    btn.set_has_frame(false);
    btn.set_hexpand(true);
    if downloaded {
        btn.add_css_class("downloaded");
    }

    let motion = EventControllerMotion::new();
    let hover_show = id_label.clone();
    motion.connect_enter(move |_, _, _| hover_show.set_visible(true));
    let hover_hide = id_label.clone();
    motion.connect_leave(move |_| hover_hide.set_visible(false));
    btn.add_controller(motion);

    let stc = st.clone();
    let rc = r.clone();
    let itemc = item.clone();
    btn.connect_clicked(move |_| open_full_view(stc.clone(), rc.clone(), itemc.clone()));

    let child = FlowBoxChild::new();
    child.set_child(Some(&btn));
    child.set_hexpand(true);

    // async thumb load
    let source = item.image_source();
    let tx = st.borrow().tx.clone();
    if !source.is_empty() {
        let src2 = source.clone();
        std::thread::spawn(move || {
            if let Some(bytes) = images::load_image_bytes(&src2) {
                let _ = tx.send(Msg::ThumbLoaded {
                    url: src2,
                    bytes,
                });
            }
        });
    }

    let cw = CardWidgets {
        button: btn,
        badge,
        picture: picture.clone(),
        source,
    };
    (child, cw)
}

fn apply_texture_to_cards(st: &AppRef, url: &str, bytes: &[u8]) {
    let bytes_g = Bytes::from(bytes);
    let texture = match gdk4::Texture::from_bytes(&bytes_g) {
        Ok(t) => t,
        Err(_) => return,
    };
    let s = st.borrow();
    for cw in s.cards.values() {
        if cw.source == url {
            cw.picture.set_paintable(Some(&texture));
        }
    }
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
            Msg::SearchDone {
                reset,
                items,
                has_more,
                token,
                notify_empty,
            } => {
                let current = st.borrow().search_token;
                if token != current {
                    continue;
                }
                {
                    let mut s = st.borrow_mut();
                    s.loading = false;
                    s.has_more = has_more;
                    if reset {
                        s.items = items.clone();
                    } else {
                        s.items.extend(items.iter().cloned());
                    }
                    let downloaded = s.downloaded_files.clone();
                    for it in s.items.iter_mut() {
                        it.local_path = downloaded.get(&it.wallpaper_id).cloned();
                    }
                }
                let render_list = if reset {
                    st.borrow().items.clone()
                } else {
                    items
                };
                render_items(&st, &r, &render_list, reset);
                refresh_cards_state(&mut st.borrow_mut());
                let count = st.borrow().items.len();
                if count == 0 && notify_empty {
                    r.status.set_text("Ничего не найдено");
                } else {
                    r.status.set_text(&format!("Найдено: {}", count));
                }

                // Original check_if_can_load_next_page: if the first page does
                // not fill the viewport, immediately request the next page.
                {
                    let stc = st.clone();
                    let rc = r.clone();
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(80),
                        move || {
                            let need = {
                                let s = stc.borrow();
                                if s.loading
                                    || !s.has_more
                                    || s.downloaded_mode
                                    || s.items.is_empty()
                                {
                                    false
                                } else {
                                    let adj = rc.scrolled.vadjustment();
                                    adj.upper() <= adj.page_size() + 200.0
                                }
                            };
                            if need {
                                maybe_load_more(stc, rc);
                            }
                        },
                    );
                }
            }
            Msg::SearchError { token } => {
                if token != st.borrow().search_token {
                    continue;
                }
                st.borrow_mut().loading = false;
                r.status
                    .set_text("Ошибка загрузки: проверьте подключение к интернету");
            }
            Msg::ThumbLoaded { url, bytes } => {
                apply_texture_to_cards(&st, &url, &bytes);
            }
            Msg::Saved { wallpaper_id, path } => {
                {
                    let mut s = st.borrow_mut();
                    s.downloaded_files.insert(wallpaper_id.clone(), path.clone());
                    refresh_cards_state(&mut s);
                }
                r.status.set_text(&format!("Сохранено: {path}"));
            }
            Msg::SaveError(err) => {
                r.status.set_text(&format!("Ошибка сохранения: {err}"));
            }
            Msg::WallpaperSet(msg) => {
                r.status.set_text(&msg);
            }
        }
    }
}

fn download_basename(url: &str, wallpaper_id: &str) -> String {
    let url_path = url.split('?').next().unwrap_or(url);
    let raw = url_path.rsplit('/').next().unwrap_or("");
    if !raw.is_empty() && raw.contains('.') {
        return raw.to_string();
    }
    let mut ext = if url_path.contains('.') {
        url_path
            .rsplit('.')
            .next()
            .unwrap_or("jpg")
            .to_ascii_lowercase()
    } else {
        "jpg".to_string()
    };
    if !cache::is_image_ext(&ext) {
        ext = "jpg".to_string();
    }
    format!("{wallpaper_id}.{ext}")
}

fn copy_to_gnome_backgrounds(image_path: &Path) -> Result<(), String> {
    let base = if std::env::var_os("FLATPAK_ID").is_some() {
        settings::home_dir().join(".local").join("share")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| settings::home_dir().join(".local").join("share"))
    };
    let bg_dir = base.join("backgrounds");
    std::fs::create_dir_all(&bg_dir).map_err(|e| e.to_string())?;
    if let Some(name) = image_path.file_name() {
        std::fs::copy(image_path, bg_dir.join(name)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn read_sidecar_info(path: &Path) -> Option<(String, Vec<String>)> {
    let sidecar = cache::sidecar_path_for_image(path)?;
    let text = std::fs::read_to_string(sidecar).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let meta = v.get("meta")?;
    let mut parts = Vec::new();
    if let Some(s) = meta
        .get("size")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("Размер: {s}"));
    }
    if let Some(s) = meta
        .get("uploader")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("Автор: {s}"));
    }
    if let Some(x) = meta.get("views").filter(|x| !x.is_null()) {
        parts.push(format!("Просмотры: {x}"));
    }
    if let Some(x) = meta.get("favorites").filter(|x| !x.is_null()) {
        parts.push(format!("Лайки: {x}"));
    }
    if let Some(s) = meta
        .get("resolution")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("Разрешение: {s}"));
    }
    let tags = v
        .get("tags")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|t| match t {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Object(o) => {
                        o.get("name").and_then(|n| n.as_str()).map(|s| s.to_string())
                    }
                    _ => None,
                })
                .filter(|s| !s.trim().is_empty())
                .collect()
        })
        .unwrap_or_default();
    let meta_text = if parts.is_empty() {
        "Информация недоступна".to_string()
    } else {
        parts.join(" | ")
    };
    Some((meta_text, tags))
}

fn format_info_meta(info: &WallpaperInfo) -> String {
    let mut parts = Vec::new();
    if info.file_size > 0 {
        parts.push(format!("Размер: {:.2} MB", info.file_size as f64 / 1_048_576.0));
    }
    if !info.uploader.is_empty() {
        parts.push(format!("Автор: {}", info.uploader));
    }
    parts.push(format!("Просмотры: {}", info.views));
    parts.push(format!("Лайки: {}", info.favorites));
    if !info.resolution.is_empty() {
        parts.push(format!("Разрешение: {}", info.resolution));
    }
    parts.join(" | ")
}

fn open_full_view(st: AppRef, r: UiRefs, item: WallpaperItem) {
    let initial_local = {
        let s = st.borrow();
        item.local_path
            .clone()
            .filter(|p| !p.is_empty() && Path::new(p).exists())
            .or_else(|| {
                s.downloaded_files
                    .get(&item.wallpaper_id)
                    .cloned()
                    .filter(|p| Path::new(p).exists())
            })
    };
    let local_state: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(initial_local.clone()));

    let win = ApplicationWindow::builder()
        .transient_for(&r.window)
        .title(&format!("Wallhaven — ID: {}", item.wallpaper_id))
        .default_width(1000)
        .default_height(700)
        .build();
    win.set_icon_name(Some("cc.wallhaven.Viewer"));

    let color = icon_color(&r.window);
    let root = GtkBox::new(Orientation::Vertical, 8);
    root.set_margin_top(10);
    root.set_margin_bottom(10);
    root.set_margin_start(10);
    root.set_margin_end(10);

    let picture = Picture::new();
    picture.set_hexpand(true);
    picture.set_vexpand(true);
    picture.set_can_shrink(true);
    picture.set_content_fit(gtk4::ContentFit::Contain);

    let image_area = GtkBox::new(Orientation::Vertical, 0);
    image_area.add_css_class("full-image-area");
    image_area.set_hexpand(true);
    image_area.set_vexpand(true);
    image_area.append(&picture);
    let scrolled = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&image_area)
        .build();

    let meta_label = Label::new(Some(if item.resolution.is_empty() {
        "Загрузка информации..."
    } else {
        "Разрешение:"
    }));
    if !item.resolution.is_empty() {
        meta_label.set_text(&format!("Разрешение: {}", item.resolution));
    }
    meta_label.set_wrap(true);
    meta_label.set_xalign(0.0);
    meta_label.add_css_class("dim-label");

    let tags_flow = FlowBox::new();
    tags_flow.set_valign(Align::Start);
    tags_flow.set_halign(Align::Fill);
    tags_flow.set_selection_mode(SelectionMode::None);
    tags_flow.set_column_spacing(6);
    tags_flow.set_row_spacing(6);
    tags_flow.set_min_children_per_line(1);
    tags_flow.set_max_children_per_line(8);
    let tags_scrolled = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .min_content_height(36)
        .max_content_height(140)
        .hexpand(true)
        .child(&tags_flow)
        .build();
    tags_scrolled.set_size_request(-1, 84);
    tags_scrolled.set_visible(false);

    let actions = GtkBox::new(Orientation::Horizontal, 8);
    let (save_btn, save_label) = labeled_icon_button(
        Icon::Download.svg(),
        if initial_local.is_some() { "Скачано" } else { "Сохранить" },
        ICON_COLOR_ON_ACCENT,
        Some("Сохранить обои"),
    );
    save_btn.add_css_class("suggested-action");
    let (set_wp_btn, set_label) = labeled_icon_button(
        ICON_WALLPAPER,
        "Установить обои",
        color,
        Some("Установить как обои"),
    );
    set_label.set_text("Установить обои");
    let (open_btn, _) = labeled_icon_button(
        ICON_EXTERNAL,
        "Открыть на сайте",
        color,
        Some("Открыть страницу обоев на wallhaven.cc"),
    );
    let close_btn = Button::with_label("Закрыть");
    let action_spacer = GtkBox::new(Orientation::Horizontal, 0);
    action_spacer.set_hexpand(true);
    actions.append(&save_btn);
    actions.append(&set_wp_btn);
    actions.append(&open_btn);
    actions.append(&action_spacer);
    actions.append(&close_btn);

    let status = Label::new(Some(
        &initial_local
            .as_ref()
            .map(|p| format!("Скачано: {p}"))
            .unwrap_or_default(),
    ));
    status.set_xalign(0.0);
    status.set_selectable(true);

    root.append(&scrolled);
    root.append(&meta_label);
    root.append(&tags_scrolled);
    root.append(&actions);
    root.append(&status);
    win.set_child(Some(&root));

    if initial_local.is_some() {
        save_btn.set_sensitive(false);
    }
    // Keep the wallpaper action clickable before saving (like the original
    // viewers) so it can explain that a local file is required.
    set_wp_btn.set_sensitive(true);

    // Load full image (local file if downloaded, otherwise full_url).
    let full_source = initial_local
        .clone()
        .unwrap_or_else(|| item.full_url.clone());
    let full_bytes: Arc<Mutex<Option<Result<Vec<u8>, String>>>> = Arc::new(Mutex::new(None));
    let full_bytes2 = full_bytes.clone();
    std::thread::spawn(move || {
        let res = images::load_image_bytes(&full_source)
            .ok_or_else(|| "Не удалось загрузить изображение".to_string());
        *full_bytes2.lock().unwrap() = Some(res);
    });
    {
        let pic_clone = picture.clone();
        let status_clone = status.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
            let bytes_opt = full_bytes.lock().unwrap().take();
            match bytes_opt {
                None => glib::ControlFlow::Continue,
                Some(Ok(bytes)) => {
                    let bytes_g = Bytes::from(bytes.as_slice());
                    if let Ok(tex) = gdk4::Texture::from_bytes(&bytes_g) {
                        pic_clone.set_paintable(Some(&tex));
                    } else {
                        status_clone.set_text("Не удалось загрузить изображение");
                    }
                    glib::ControlFlow::Break
                }
                Some(Err(_)) => {
                    status_clone.set_text("Не удалось загрузить изображение");
                    glib::ControlFlow::Break
                }
            }
        });
    }

    // Tags + metadata: local sidecar first, otherwise wallpaper API.
    let initial_tags: Vec<String> = item
        .tags
        .iter()
        .map(|t| t.name.clone())
        .filter(|n| !n.is_empty())
        .collect();
    let mut sidecar_done = false;
    if let Some(local) = initial_local.as_ref() {
        if let Some((meta_text, names)) = read_sidecar_info(Path::new(local)) {
            meta_label.set_text(&meta_text);
            if !names.is_empty() {
                populate_tags(&tags_flow, &tags_scrolled, &st, &r, names);
            } else {
                tags_scrolled.set_visible(true);
                let placeholder = Label::new(Some("Теги отсутствуют"));
                placeholder.add_css_class("dim-label");
                tags_flow.append(&placeholder);
            }
            sidecar_done = true;
        }
    }
    if !initial_tags.is_empty() {
        populate_tags(&tags_flow, &tags_scrolled, &st, &r, initial_tags);
    } else if !sidecar_done {
        let wid = item.wallpaper_id.clone();
        let info_shared: Arc<Mutex<Option<Option<WallpaperInfo>>>> =
            Arc::new(Mutex::new(None));
        let info_shared2 = info_shared.clone();
        std::thread::spawn(move || {
            let info = api::get_wallpaper_info(&wid, INFO_LOAD_TIMEOUT_SECS);
            *info_shared2.lock().unwrap() = Some(info);
        });
        let tags_flow_clone = tags_flow.clone();
        let tags_scrolled_clone = tags_scrolled.clone();
        let meta_clone = meta_label.clone();
        let st_clone = st.clone();
        let r_clone = r.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
            let info_opt = info_shared.lock().unwrap().take();
            match info_opt {
                None => glib::ControlFlow::Continue,
                Some(Some(info)) => {
                    meta_clone.set_text(&format_info_meta(&info));
                    let names: Vec<String> = info
                        .tags
                        .into_iter()
                        .map(|t| t.name)
                        .filter(|n| !n.trim().is_empty())
                        .collect();
                    if names.is_empty() {
                        tags_scrolled_clone.set_visible(true);
                        let placeholder = Label::new(Some("Теги отсутствуют"));
                        placeholder.add_css_class("dim-label");
                        tags_flow_clone.append(&placeholder);
                    } else {
                        populate_tags(
                            &tags_flow_clone,
                            &tags_scrolled_clone,
                            &st_clone,
                            &r_clone,
                            names,
                        );
                    }
                    glib::ControlFlow::Break
                }
                Some(None) => {
                    meta_clone.set_text("Информация недоступна");
                    glib::ControlFlow::Break
                }
            }
        });
    }

    // Save button: after success update preview state/buttons as well as main grid.
    {
        let wid = item.wallpaper_id.clone();
        let furl = item.full_url.clone();
        let local_state_save = local_state.clone();
        let save_label2 = save_label.clone();
        let save_btn2 = save_btn.clone();
        let set_btn2 = set_wp_btn.clone();
        let status_clone = status.clone();
        let st_save = st.clone();
        save_btn.connect_clicked(move |btn| {
            if local_state_save.borrow().is_some() {
                return;
            }
            btn.set_sensitive(false);
            save_label2.set_text("Сохранение...");
            status_clone.set_text("Сохранение...");
            let tx = st_save.borrow().tx.clone();
            let settings_snap = st_save.borrow().settings.clone();
            let wid2 = wid.clone();
            let furl2 = furl.clone();
            let result_slot: Arc<Mutex<Option<Result<String, String>>>> =
                Arc::new(Mutex::new(None));
            let result_slot2 = result_slot.clone();
            std::thread::spawn(move || {
                let res = (|| -> Result<String, String> {
                    let raw = settings::normalize_path(&settings_snap.download_path);
                    let download_dir = if raw.is_empty() {
                        cache::default_download_dir()
                    } else {
                        PathBuf::from(raw)
                    };
                    std::fs::create_dir_all(&download_dir).map_err(|e| e.to_string())?;
                    let name = download_basename(&furl2, &wid2);
                    let dest = download_dir.join(name);
                    wallpaper::download_to(&furl2, &dest, DOWNLOAD_TIMEOUT_SECS)?;
                    wallpaper::write_sidecar(&dest, &wid2);
                    if settings_snap.copy_to_gnome_backgrounds {
                        let _ = copy_to_gnome_backgrounds(&dest);
                    }
                    Ok(dest.to_string_lossy().to_string())
                })();
                match &res {
                    Ok(path) => {
                        let _ = tx.send(Msg::Saved {
                            wallpaper_id: wid2.clone(),
                            path: path.clone(),
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(Msg::SaveError(e.clone()));
                    }
                }
                *result_slot2.lock().unwrap() = Some(res);
            });
            let local_state_p = local_state_save.clone();
            let btn_p = save_btn2.clone();
            let label_p = save_label2.clone();
            let set_btn_p = set_btn2.clone();
            let status_p = status_clone.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
                let res_opt = result_slot.lock().unwrap().take();
                match res_opt {
                    None => glib::ControlFlow::Continue,
                    Some(Ok(path)) => {
                        *local_state_p.borrow_mut() = Some(path.clone());
                        label_p.set_text("Скачано");
                        btn_p.set_sensitive(false);
                        set_btn_p.set_sensitive(true);
                        status_p.set_text(&format!("Скачано: {path}"));
                        glib::ControlFlow::Break
                    }
                    Some(Err(e)) => {
                        label_p.set_text("Сохранить");
                        btn_p.set_sensitive(true);
                        status_p.set_text(&format!("Ошибка сохранения: {e}"));
                        glib::ControlFlow::Break
                    }
                }
            });
        });
    }

    // Set wallpaper button: read the live preview height state, not the snapshot
    // captured when the window opened (fixes "not downloaded" after saving).
    {
        let local_state_set = local_state.clone();
        let status_set = status.clone();
        let st_set = st.clone();
        set_wp_btn.connect_clicked(move |_| {
            let path_opt = local_state_set
                .borrow()
                .clone()
                .filter(|p| !p.is_empty() && Path::new(p).exists());
            let Some(path) = path_opt else {
                status_set.set_text("Нет локального файла — сначала сохраните обои");
                return;
            };
            let tx = st_set.borrow().tx.clone();
            let status_set2 = status_set.clone();
            let result_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
            let result_slot2 = result_slot.clone();
            status_set.set_text("Установка обоев...");
            std::thread::spawn(move || {
                let msg = match std::panic::catch_unwind(|| {
                    wallpaper::set_desktop_wallpaper(&path)
                }) {
                    Ok(true) => "Установлено успешно".to_string(),
                    Ok(false) => {
                        "Не удалось установить обои: нет портала или поддерживаемого окружения"
                            .to_string()
                    }
                    Err(payload) => {
                        let e = payload
                            .downcast_ref::<&str>()
                            .map(|s| s.to_string())
                            .or_else(|| payload.downcast_ref::<String>().cloned())
                            .unwrap_or_default();
                        format!("Ошибка установки обоев: {e}")
                    }
                };
                let _ = tx.send(Msg::WallpaperSet(msg.clone()));
                *result_slot2.lock().unwrap() = Some(msg);
            });
            glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
                let msg_opt = result_slot.lock().unwrap().take();
                if let Some(msg) = msg_opt {
                    status_set2.set_text(&msg);
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            });
        });
    }

    {
        let wid_open = item.wallpaper_id.clone();
        open_btn.connect_clicked(move |_| {
            wallpaper::open_in_browser(&wid_open);
        });
    }
    {
        let win_close = win.clone();
        close_btn.connect_clicked(move |_| win_close.close());
    }

    win.present();
}

fn populate_tags(
    tags_flow: &FlowBox,
    tags_scrolled: &ScrolledWindow,
    st: &AppRef,
    r: &UiRefs,
    names: Vec<String>,
) {
    while let Some(child) = tags_flow.first_child() {
        tags_flow.remove(&child);
    }
    let mut added = 0usize;
    for name in names {
        let name_trim = name.trim().to_string();
        if name_trim.is_empty() {
            continue;
        }
        let b = Button::with_label(&name_trim);
        b.add_css_class("pill");
        let stc = st.clone();
        let rc = r.clone();
        let q = name_trim.clone();
        b.connect_clicked(move |_| {
            rc.query.set_text(&q);
            trigger_search(stc.clone(), rc.clone(), true);
            rc.window.present();
        });
        let fbc = FlowBoxChild::new();
        fbc.set_child(Some(&b));
        tags_flow.append(&fbc);
        added += 1;
    }
    if added > 0 {
        tags_scrolled.set_visible(true);
    }
}

fn show_settings_dialog(st: AppRef, r: UiRefs) {
    let win = ApplicationWindow::builder()
        .transient_for(&r.window)
        .modal(true)
        .title("Настройки")
        .default_width(480)
        .default_height(430)
        .build();

    let root = GtkBox::new(Orientation::Vertical, 14);
    root.set_margin_top(20);
    root.set_margin_bottom(20);
    root.set_margin_start(20);
    root.set_margin_end(20);

    let settings_snap = st.borrow().settings.clone();

    let api_label = Label::new(Some("API Ключ (для NSFW/Sketchy):"));
    api_label.set_xalign(0.0);
    let api_entry = Entry::builder().hexpand(true).build();
    api_entry.set_text(&settings_snap.api_key);
    api_entry.set_placeholder_text(Some("Вставьте ключ из wallhaven.cc"));

    let path_label = Label::new(Some("Папка для сохранения:"));
    path_label.set_xalign(0.0);
    let path_row = GtkBox::new(Orientation::Horizontal, 8);
    let path_entry = Entry::builder().hexpand(true).build();
    path_entry.set_text(&settings_snap.download_path);
    path_entry.set_placeholder_text(Some("Не выбрана (по умолчанию: Загрузки/Wallhaven)"));
    let browse = Button::new();
    browse.set_child(Some(&themed_svg_image(ICON_FOLDER, 16, icon_color(&r.window))));
    browse.set_tooltip_text(Some("Выбрать папку"));
    let clear_path = Button::new();
    clear_path.set_child(Some(&themed_svg_image(ICON_TRASH, 16, icon_color(&r.window))));
    clear_path.set_tooltip_text(Some("Очистить"));
    path_row.append(&path_entry);
    path_row.append(&browse);
    path_row.append(&clear_path);

    let cols_row = GtkBox::new(Orientation::Horizontal, 12);
    let cols_label = Label::new(Some("Колонок в сетке:"));
    let cols_spin = SpinButton::with_range(
        MIN_SETTING_COLUMNS as f64,
        MAX_SETTING_COLUMNS as f64,
        1.0,
    );
    cols_spin.set_digits(0);
    cols_spin.set_numeric(true);
    cols_spin.set_increments(1.0, 1.0);
    let initial_cols = (settings_snap.columns_num() as i64)
        .clamp(MIN_SETTING_COLUMNS, MAX_SETTING_COLUMNS);
    cols_spin.set_value(initial_cols as f64);
    cols_row.append(&cols_label);
    cols_row.append(&cols_spin);

    let gnome_row = GtkBox::new(Orientation::Horizontal, 12);
    let gnome_label = Label::new(Some("Копировать в меню обоев GNOME при сохранении:"));
    gnome_label.set_xalign(0.0);
    gnome_label.set_hexpand(true);
    gnome_label.set_wrap(true);
    let gnome_switch = Switch::new();
    gnome_switch.set_active(settings_snap.copy_to_gnome_backgrounds);
    gnome_switch.set_valign(Align::Center);
    gnome_row.append(&gnome_label);
    gnome_row.append(&gnome_switch);

    let actions = GtkBox::new(Orientation::Horizontal, 8);
    actions.set_halign(Align::End);
    let cancel = Button::with_label("Отмена");
    let save = Button::with_label("Сохранить");
    save.add_css_class("suggested-action");
    actions.append(&cancel);
    actions.append(&save);

    root.append(&api_label);
    root.append(&api_entry);
    root.append(&path_label);
    root.append(&path_row);
    root.append(&cols_row);
    root.append(&gnome_row);
    root.append(&actions);
    win.set_child(Some(&root));

    {
        let win2 = win.clone();
        let path_entry2 = path_entry.clone();
        browse.connect_clicked(move |_| {
            let dialog = gtk4::FileDialog::builder()
                .title("Выберите папку для сохранения")
                .modal(true)
                .build();
            let win3 = win2.clone();
            let path_entry3 = path_entry2.clone();
            dialog.select_folder(
                Some(&win2),
                gtk4::gio::Cancellable::NONE,
                move |res| {
                    if let Ok(file) = res {
                        if let Some(path) = file.path() {
                            path_entry3.set_text(&path.to_string_lossy());
                        }
                    }
                    let _ = &win3;
                },
            );
        });
    }
    {
        let pe = path_entry.clone();
        clear_path.connect_clicked(move |_| pe.set_text(""));
    }
    {
        let win2 = win.clone();
        cancel.connect_clicked(move |_| win2.close());
    }
    {
        let win2 = win.clone();
        let stc = st.clone();
        let rc = r.clone();
        let api_entry2 = api_entry.clone();
        let path_entry2 = path_entry.clone();
        let cols_spin2 = cols_spin.clone();
        let gnome_switch2 = gnome_switch.clone();
        save.connect_clicked(move |_| {
            let new_api = api_entry2.text().trim().to_string();
            let new_path = path_entry2.text().trim().to_string();
            let new_cols = (cols_spin2.value_as_int() as i64)
                .clamp(MIN_SETTING_COLUMNS, MAX_SETTING_COLUMNS) as u32;
            let new_gnome = gnome_switch2.is_active();
            let (old_cols, old_key, old_path) = {
                let s = stc.borrow();
                (
                    effective_columns(&s.settings),
                    s.settings.api_key.clone(),
                    s.settings.download_path.clone(),
                )
            };
            {
                let mut s = stc.borrow_mut();
                merge_ui_search_into(&mut s.settings, &rc);
                s.settings.api_key = new_api.clone();
                s.settings.download_path = new_path.clone();
                s.settings.columns = new_cols.to_string();
                s.settings.copy_to_gnome_backgrounds = new_gnome;
                settings::save_settings(&s.settings);
                scan_downloaded(&mut s);
            }
            // Apply column count immediately to both bounds of the FlowBox,
            // not just max_children_per_line, so N columns always take effect.
            apply_grid_columns(&rc.grid, new_cols);
            update_card_heights(&rc.grid, new_cols);

            let path_changed = old_path.trim() != new_path.trim();
            let needs_search = old_cols != new_cols || old_key != new_api;
            if needs_search {
                trigger_search(stc.clone(), rc.clone(), true);
            } else {
                if path_changed {
                    refresh_cards_state(&mut stc.borrow_mut());
                    if stc.borrow().downloaded_mode {
                        load_downloaded_items(stc.clone(), rc.clone());
                    }
                }
                rc.status.set_text("Настройки сохранены");
            }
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
        .default_height(280)
        .build();
    let root = GtkBox::new(Orientation::Vertical, 16);
    root.set_margin_top(24);
    root.set_margin_bottom(24);
    root.set_margin_start(24);
    root.set_margin_end(24);

    let icon_bytes: &[u8] = include_bytes!("../assets/app-icon.png");
    let gbytes = Bytes::from(icon_bytes);
    if let Ok(tex) = gdk4::Texture::from_bytes(&gbytes) {
        let pic = Picture::new();
        pic.set_paintable(Some(&tex));
        pic.set_content_fit(gtk4::ContentFit::Contain);
        pic.set_halign(Align::Center);
        pic.set_size_request(96, 96);
        root.append(&pic);
    }

    let title = Label::new(Some("Wallhaven Viewer"));
    title.add_css_class("about-title");
    title.set_halign(Align::Center);
    let desc = Label::new(Some("Просмотр и скачивание обоев с wallhaven.cc"));
    desc.add_css_class("dim-label");
    desc.set_wrap(true);
    desc.set_xalign(0.5);

    let spacer = GtkBox::new(Orientation::Vertical, 0);
    spacer.set_vexpand(true);

    let version = Label::new(Some("Версия 5.0.0"));
    version.set_xalign(0.0);
    let copyright = Label::new(Some("© 2026 Wallhaven Viewer"));
    copyright.add_css_class("dim-label");
    copyright.set_xalign(0.0);

    let close_row = GtkBox::new(Orientation::Horizontal, 8);
    let close_spacer = GtkBox::new(Orientation::Horizontal, 0);
    close_spacer.set_hexpand(true);
    let close = Button::with_label("Закрыть");
    close.set_size_request(100, 36);
    let win2 = win.clone();
    close.connect_clicked(move |_| win2.close());
    close_row.append(&close_spacer);
    close_row.append(&close);

    root.append(&title);
    root.append(&desc);
    root.append(&spacer);
    root.append(&version);
    root.append(&copyright);
    root.append(&close_row);
    win.set_child(Some(&root));
    win.present();
}
