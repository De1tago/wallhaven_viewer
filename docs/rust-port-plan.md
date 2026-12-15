# Порт Wallhaven Viewer на Rust: анализ, стек, архитектура и план миграции

> **Статус документа.** Это проектный документ для ветки `rust-port`: анализ оригинала
> `De1tago/wallhaven_viewer`, выбор стека, целевая структура workspace, полный код ядра
> (проверен `cargo test` — 16 тестов), код GTK4/libadwaita-интерфейса и пошаговый план
> миграции без потери визуального и функционального паритета с Python-версией.
>
> **Про текущее содержимое ветки.** В `rust-port` уже лежит рабочий порт в `app/`:
> egui-интерфейс по умолчанию и опциональный `ui-gtk` (feature `ui-gtk`) на синхронном
> `ureq`. Этот документ не переписывает существующий код: он описывает целевую
> архитектуру с асинхронным ядром на `reqwest + tokio` и нативным GTK4/libadwaita-
> интерфейсом, а существующий порт стоит использовать как справочник (константы,
> `MECHANICS.md`, иконки, Flatpak-упаковка).

---

## 1. Анализ оригинала и выбор стека

### 1.1. Как устроен оригинал

Python-приложение состоит из двух слоёв:

| Слой | Файлы оригинала | Ответственность |
|---|---|---|
| Ядро | `core/api.py`, `core/config.py`, `core/cache.py`, `core/wallpaper_setter.py` | HTTP-клиент Wallhaven API, модель обоев, INI-настройки, кэш миниатюр и sidecar-метаданных, установка обоев в окружении рабочего стола |
| GTK-фронтенд | `ui_gtk/app.py`, `main_window.py`, `image_loader.py`, `settings_window.py`, `full_image_window.py`, `data/ui/mainwindow.ui`, `data/css/style.css` | `Adw.ApplicationWindow` 1200×850, `AdwHeaderBar` с меню, панель поиска и фильтров, `GtkFlowBox` карточек, окно предпросмотра, настройки, info-bar с автозакрытием через 5 с |
| Qt/QML-фронтенд | `ui_qt/backend.py`, `ui_qt/qml/*.qml` | Второй фронтенд с тем же ядром: `Chip`, `Segmented`, `WallpaperCard`, `FullImageView`, `SettingsDialog` |

Ключевые механики, которые нужно сохранить 1-в-1 (подробности — в `MECHANICS.md`):

* **API:** `https://wallhaven.cc/api/v1/search` и `/api/v1/w/{id}`; параметры `q`,
  `categories` (3 бита `general/anime/people`), `purity` (3 бита `sfw/sketchy/nsfw`),
  `sorting`, `page`, `resolutions`, `ratios`, `apikey`. Без API-ключа биты `sketchy` и
  `nsfw` принудительно обнуляются, а сам параметр `apikey` не отправляется.
* **Сортировка:** подписи `Relevance, Random, Date Added, Views, Favorites, Toplist, Hot`
  ↔ значения `relevance, random, date_added, views, favorites, toplist, hot`; индекс по
  умолчанию `5` (`toplist`), при выходе за границы — fallback `views`.
* **Разрешения и соотношения:** `Любое, 1024x768 (XGA), …, 7680x4320 (8K)` и
  `Любое, 16:9, 16:10, 4:3, 5:4, 21:9, 32:9` → API `16x9`, `21x9`, `32x9` и т. д.
* **Полный URL изображения:** `https://w.wallhaven.cc/full/<первые 2 символа id>/wallhaven-<id>.<ext>`;
  страница — `https://wallhaven.cc/w/<id>`.
* **Таймауты:** поиск 10 с, информация об обоях 5 с, теги 10 с, скачивание 60 с.
* **Настройки:** INI-файл `~/.config/wallhaven-viewer/config.ini` (с учётом
  `XDG_CONFIG_HOME`), секция `[Settings]`, 14 ключей: `api_key`, `download_path`,
  `columns` (`'4'`, диапазон 2..10), `last_query`, `cat_general`, `cat_anime`,
  `cat_people`, `purity_sfw`, `purity_sketchy`, `purity_nsfw`, `sort_index`,
  `resolution_index`, `ratio_index`, `copy_to_gnome_backgrounds`.
* **Кэш:** `~/.cache/wallhaven_viewer_cache` (имя файла миниатюры — последний сегмент
  URL), sidecar-метаданные в `meta/<sha256(abs_path)>.json`, чистка старше 7 дней и
  свыше 300 МБ.
* **Скачивание:** автоимя `wallhaven-<id>.<ext>` в папку из настроек, иначе в
  `Downloads/Wallhaven` (или `Загрузки`, `Documents`, `Документы`, `~/Wallhaven`).
  После скачивания пишется sidecar `{meta: {size, uploader, views, favorites,
  resolution}, tags: [...]}`. Вкладка «Скачанные» сканирует папку и показывает зелёную
  галочку `#2ecc71` у уже сохранённых обоев.
* **Установка обоев:** Linux — `xdg-desktop-portal` (`org.freedesktop.portal.Wallpaper`),
  KDE (`plasma-apply-wallpaperimage` / `org.kde.PlasmaShell.evaluateScript`), GNOME/Cinnamon
  (`gsettings picture-uri` и `picture-uri-dark`), XFCE (`xfconf-query`); Windows —
  `SystemParametersInfoW(SPI_SETDESKWALLPAPER)`.
* **Тема:** Breeze light/dark, акцент `#3daee9`, радиусы 4 (чипы, кнопки) и 12
  (карточки), высота чипа 34 px, шрифт чипа 12 px, кнопки 13 px, сетка `columns`
  колонок (2..10), пропорция ячейки `width × 0.7`.

### 1.2. Критерии выбора стека

1. **1:1 с GTK-оригиналом:** те же виджеты (`AdwHeaderBar`, `GtkFlowBox`,
   `GtkSearchEntry`, `AdwSpinner`), та же CSS-модель, поведение и доступность.
2. **Строгое разделение ядра и UI:** UI не содержит сетевой логики и не знает про
   `reqwest`; ядро не знает про GTK и может быть переиспользовано для Windows/KDE.
3. **Асинхронность без блокировки UI-потока:** сеть, диск и запуск внешних команд —
   только в tokio; GTK-поток никогда не ждёт сеть.
4. **Сборка и поставка:** воспроизводимая сборка в Flatpak (GNOME runtime уже содержит
   GTK4/libadwaita), статическая линковка TLS (rustls) без системного OpenSSL.

### 1.3. Сравнение вариантов

| Вариант | Ядро | UI | Паритет с GTK-оригиналом | Плюсы | Минусы |
|---|---|---|---|---|---|
| **A. `gtk4-rs` + `libadwaita-rs`** | `tokio` + `reqwest` | Нативные GTK4/libadwaita виджеты и CSS | **Максимальный (1-в-1)** | Те же виджеты, `.ui`/CSS переносятся почти дословно; Flatpak GNOME runtime уже содержит GTK; зрелые биндинги | Только Linux/BSD; под Windows нужен отдельный фронтенд |
| B. Tauri 2 | `tokio` + `reqwest` | WebView + HTML/CSS/JS | Средний/низкий | Кроссплатформенность (Windows), маленькое ядро на Rust | Другой UI-стек: виджеты, фокус, доступность и тема будут отличаться; нужен WebView2/WebKitGTK; два языка в проекте |
| C. Slint | `tokio` + `reqwest` | Собственный декларативный UI | Средний | Лёгкий, быстрый, хорошо для Windows; QML-подобный синтаксис | Не GTK-виджеты; лицензионные условия для коммерческих desktop-приложений (GPLv3 / коммерческая); меньше готовых виджетов |
| D. egui/eframe | `tokio` + `reqwest` | Immediate-mode | Низкий | Уже есть в ветке (`app/`), простой в освоении | Не нативные виджеты, свой рендер, слабее доступность/IME; сложно повторить Breeze-стиль и поведение GTK |
| E. Relm4 | `tokio` + `reqwest` | Обёртка над `gtk4-rs` | Высокий | Компонентная модель, меньше шаблонного кода | Дополнительная абстракция и свой «язык»; меньше примеров, чем у чистого `gtk4-rs` |
| F. Qt (CXX / qmetaobject) | `tokio` + `reqwest` | Qt Widgets/QML | Высокий (как `ui_qt`) | Повторяет Qt-ветку оригинала | Тяжёлые зависимости и лицензирование; не совпадает с GTK-версией визуально |

### 1.4. Рекомендация

**Основной вариант — A: workspace из двух крейтов.**

* `wallhaven-core` — библиотека без единой зависимости от GUI: `tokio`,
  `reqwest` (rustls), `serde`/`serde_json`, `thiserror`, `sha2`, `url`,
  `directories`; на Windows — `windows-sys`. Внутри: `config`, `models`, `api`,
  `cache`, `download`, `wallpaper`.
* `wallhaven-gtk` — нативный фронтенд: `gtk4` 0.9, `libadwaita` 0.7, `glib` 0.20;
  один tokio-runtime и мост сообщений в GTK-поток.

**Почему так:**

* Оригинальный GTK-интерфейс построен на GTK4 + libadwaita; `gtk4-rs`/`libadwaita-rs`
  дают те же самые GObject-виджеты. `mainwindow.ui` можно либо подключить через
  `gtk::Builder` + `<template>`/ресурсы, либо собрать программно — результат и CSS
  идентичны.
* `reqwest` + `tokio` закрывают требование асинхронного ядра: поиск, миниатюры, теги,
  полное изображение, скачивание и запуск системных утилит идут в фоновых задачах, а
  GTK-поток получает готовые сообщения. `rustls-tls` убирает зависимость от системного
  OpenSSL и упрощает Flatpak-сборку.
* Ядро не зависит от GTK: его можно подключить к Tauri- или Slint-фронтенду для
  Windows, не переписывая API-клиент, настройки, кэш и установку обоев (Win32-ветка
  уже в `wallpaper.rs`).
* `ureq` из текущего `app/` — синхронный: его легко случайно вызвать из GTK-колбэка и
  заморозить интерфейс. Переход на `async` API ядра делает такую ошибку ошибкой
  компиляции: чтобы получить результат, нужно явно `await` в tokio-задаче.

---

## 2. Структура проекта

```
wallhaven-viewer/
├── Cargo.toml                       # workspace: members = ["crates/core", "crates/ui-gtk"]
├── Cargo.lock
├── rust-toolchain.toml              # при желании: channel = "stable"
├── docs/
│   └── rust-port-plan.md            # этот документ
├── crates/
│   ├── core/                        # wallhaven-core — lib, ноль зависимостей от GUI
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs               # pub mod api, cache, config, download, models, wallpaper
│   │       ├── config.rs            # Settings, INI [Settings], XDG-пути, normalize_path
│   │       ├── models.rs            # Tag, Thumbs, RawWallpaper, Wallpaper, SearchMeta, RawInfo, WallpaperInfo
│   │       ├── api.rs               # WallhavenClient(reqwest), SearchQuery, константы API, таймауты
│   │       ├── cache.rs             # кэш миниатюр, meta/<sha256>.json, default_download_dir, clean_cache
│   │       ├── download.rs          # DownloadManager, resolve_local_path, sidecar, scan_downloaded
│   │       └── wallpaper.rs         # portal / KDE / GNOME / XFCE / Win32 SystemParametersInfoW
│   └── ui-gtk/                      # wallhaven-gtk — бинарник GTK4 + libadwaita
│       ├── Cargo.toml
│       ├── resources/
│       │   └── style.css            # Breeze-тема, .card, .chip, .segmented, .downloaded, .pill
│       └── src/
│           ├── main.rs              # tokio runtime + adw::Application + один activate
│           ├── app.rs               # activate(), загрузка CSS, единственное окно
│           ├── bridge.rs            # UiMsg + Backend: spawn в tokio, отправка в std::sync::mpsc
│           ├── window.rs            # MainWindow: headerbar, фильтры, FlowBox, бесконечный скролл, info-bar
│           ├── preview.rs           # окно предпросмотра: полное изображение, кликабельные теги, скачать/установить
│           ├── settings_dialog.rs   # окно настроек: API-ключ, папка, колонки 2..10, GNOME-фон
│           └── widgets/
│               ├── mod.rs
│               ├── card.rs          # WallpaperCard: FlowBoxChild + Overlay (Picture, spinner, hover, ✓)
│               ├── chip.rs          # Chip: ToggleButton с CSS-классом chip
│               └── segmented.rs     # Segmented: связанная группа Chip (General/Anime/People, SFW/Sketchy/NSFW)
└── (опционально, позже)
    └── crates/ui-windows/           # Tauri/Slint-фронтенд для Windows поверх wallhaven-core
```

Правила зависимостей:

* `ui-gtk` зависит от `core`, но не наоборот;
* в `ui-gtk` нет ни одного обращения к `reqwest`, `serde_json` или файловым путям
  кэша — только вызовы `Backend` и обработка `UiMsg`;
* `core` ничего не знает о `glib`, `gtk4`, `libadwaita` и не создаёт потоков/рантаймов
  сам: `tokio` используется только как библиотека асинхронных примитивов и `fs/process`.
  Рантайм создаёт приложение (`main.rs`).

---

## 3. Cargo.toml

### 3.1. Корневой workspace

```toml
[workspace]
resolver = "2"
members = ["crates/core", "crates/ui-gtk"]

[workspace.package]
version = "5.0.0"
edition = "2021"
license = "MIT"
repository = "https://github.com/De1tago/wallhaven_viewer"

[workspace.dependencies]
tokio = { version = "1", default-features = false }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
thiserror = "2"
sha2 = "0.10"
url = "2"
directories = "6"
reqwest = { version = "0.12", default-features = false, features = ["json", "rustls-tls"] }

gtk4 = { version = "0.9", features = ["v4_10"] }
libadwaita = { version = "0.7", features = ["v1_5"] }
glib = "0.20"

[profile.release]
opt-level = 2
lto = "thin"
strip = "symbols"
```

**Почему так:**

* `resolver = "2"` — корректное разрешение фич для target-specific зависимостей
  (например, `windows-sys` не тянется в Linux-сборку).
* Версия `5.0.0` совпадает с версией оригинала из окна «О программе».
* `[workspace.dependencies]` — единые версии для всех крейтов, чтобы `reqwest`/`tokio`
  и GTK-биндинги не дублировались.
* `rustls-tls` вместо `native-tls`: не требуется `openssl-dev`/`pkg-config` при
  сборке и в Flatpak; TLS-сессии живут в общем пуле `reqwest::Client`.
* `gtk4` с фичей `v4_10` — минимальный разумный уровень API для GTK 4.10+ (есть в
  актуальных GNOME runtime); `libadwaita` `v1_5` — для `AdwToolbarView`, `AdwSpinner`,
  `AdwPreferencesWindow` и т. д.
* `profile.release` с `lto = "thin"` и `strip = "symbols"` уменьшает итоговый бинарник
  Flatpak (в `app/Cargo.toml` уже используется такой профиль).

### 3.2. `crates/core/Cargo.toml`

```toml
[package]
name = "wallhaven-core"
version.workspace = true
edition.workspace = true
license.workspace = true
repository.workspace = true
description = "Асинхронное ядро Wallhaven Viewer: API, настройки, кэш, загрузка, установка обоев"

[dependencies]
tokio = { workspace = true, features = ["rt-multi-thread", "macros", "sync", "time", "fs", "process"] }
reqwest = { workspace = true }
serde = { workspace = true }
serde_json = { workspace = true }
thiserror = { workspace = true }
sha2 = { workspace = true }
url = { workspace = true }
directories = { workspace = true }

[target.'cfg(target_os = "windows")'.dependencies]
windows-sys = { version = "0.52", features = ["Win32_UI_WindowsAndMessaging"] }
```

**Почему так:**

* `tokio`: `rt-multi-thread` и `sync` — рантайм и каналы/семафоры; `time` — таймауты
  запросов и внешних команд; `fs` — асинхронная запись файлов и sidecar; `process` —
  запуск `gdbus`/`gsettings`/`plasma-apply-wallpaperimage`/`xfconf-query` без блокировки
  потока; `macros` — `#[tokio::test]`. Фичи `net` не нужны: сеть закрыта `reqwest`.
* `reqwest` с `json` и `rustls-tls` — JSON-десериализация и TLS без OpenSSL;
  `default-features = false` отключает лишние бэкенды (gzip, cookies и т. п.).
* `serde`/`serde_json` — строгий разбор ответов API и запись sidecar; кастомный
  десериализатор `json_int` повторяет Python-поведение `int(v or 0)` для полей, где
  API иногда присылает строки.
* `thiserror` — один тип `ApiError` с человекочитаемыми сообщениями; UI получает
  ошибку как факт, а не как панику.
* `sha2` — имя sidecar-файла `sha256(abs_path)`, как в оригинальном `core/cache.py`.
* `url` — сборка `file://`-URI для портала, gsettings и GTK.
* `directories` — только `BaseDirs` для надёжного определения домашнего каталога
  (включая Windows); пути конфигурации и кэша строятся вручную, чтобы сохранить
  оригинальные `~/.config/wallhaven-viewer/config.ini` и
  `~/.cache/wallhaven_viewer_cache`, а не `ProjectDirs` с другим именем.
* `windows-sys` 0.52 с минимальной фичей `Win32_UI_WindowsAndMessaging` — только
  `SystemParametersInfoW`/`SPI_SETDESKWALLPAPER`; компилируется лишь под Windows.

### 3.3. `crates/ui-gtk/Cargo.toml`

```toml
[package]
name = "wallhaven-gtk"
version.workspace = true
edition.workspace = true
license.workspace = true
repository.workspace = true
description = "Нативный GTK4/libadwaita интерфейс Wallhaven Viewer"

[dependencies]
wallhaven-core = { path = "../core" }
tokio = { workspace = true, features = ["rt-multi-thread"] }

[target.'cfg(target_os = "linux")'.dependencies]
gtk4 = { workspace = true }
libadwaita = { workspace = true }
glib = { workspace = true }
```

**Почему так:**

* В `ui-gtk` из tokio нужна только возможность создать `Builder::new_multi_thread()`
  и получить `Handle::spawn`; все сетевые и файловые фичи уже включены в `wallhaven-core`.
* `gtk4` реэкспортирует `gdk4`, `gio`, `glib`, поэтому отдельные `gdk4`/`gio` не нужны
  (в коде используются `gtk::gdk`, `gtk::gio`, `gtk::glib`).
* `glib` указан явно, т. к. `glib::spawn_future_local`, `glib::timeout_add_local` и
  `glib::Bytes` активно используются в мосте и карточках.
* `libadwaita` даёт `AdwApplication`, `AdwApplicationWindow`, `AdwHeaderBar`,
  `AdwSpinner`, `AdwWindow` для предпросмотра и настроек — визуальный паритет с
  оригиналом.

---

## 4. Код ядра (`wallhaven-core`)

Ядро ниже собрано и проверено в черновом окружении: `cargo check -p wallhaven-core --tests`
и `cargo test -p wallhaven-core` — **16 тестов, 0 ошибок**. Тесты фиксируют паритет
параметров поиска, фолбэков, путей и имён файлов с оригиналом.

### 4.1. `crates/core/src/lib.rs`

```rust
//! wallhaven-core — ядро приложения без зависимостей от GUI.

pub mod api;
pub mod cache;
pub mod config;
pub mod download;
pub mod models;
pub mod wallpaper;
```

### 4.2. `crates/core/src/config.rs`

```rust
//! Настройки и пути (оригинал: `wallhaven_viewer/core/config.py`).
//!
//! Формат INI и расположение файлов сохранены 1-в-1 с оригиналом:
//! `$XDG_CONFIG_HOME` (или `~/.config`) `/wallhaven-viewer/config.ini`, секция `[Settings]`.

use std::env;
use std::fs;
use std::path::PathBuf;

use directories::BaseDirs;

pub const SETTINGS_SECTION: &str = "Settings";
pub const CONFIG_DIR_NAME: &str = "wallhaven-viewer";
pub const CONFIG_FILE_NAME: &str = "config.ini";

pub const DEFAULT_SORT_INDEX: usize = 5;
pub const DEFAULT_COLUMNS: usize = 4;
pub const MIN_COLUMNS: usize = 2;
pub const MAX_COLUMNS: usize = 10;

/// Типизированный аналог `DEFAULT_SETTINGS` + `Backend`-свойств из оригинала.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub api_key: String,
    pub download_path: String,
    pub columns: usize,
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
        Self {
            api_key: String::new(),
            download_path: String::new(),
            columns: DEFAULT_COLUMNS,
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
    pub fn columns_clamped(&self) -> usize {
        self.columns.clamp(MIN_COLUMNS, MAX_COLUMNS)
    }

    /// Оригинал: `apiKey` setter делает `value.strip()`.
    pub fn set_api_key(&mut self, value: &str) {
        self.api_key = value.trim().to_string();
    }

    /// Оригинал: `downloadPath` setter вызывает `_normalize_path`.
    pub fn set_download_path(&mut self, value: &str) {
        self.download_path = normalize_path(value);
    }

    pub fn has_api_key(&self) -> bool {
        !self.api_key.is_empty()
    }
}

pub fn home_dir() -> PathBuf {
    if let Some(home) = BaseDirs::new().map(|b| b.home_dir().to_path_buf()) {
        return home;
    }
    env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn xdg_base(env_key: &str, fallback: &str) -> PathBuf {
    env::var_os(env_key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(fallback))
}

pub fn config_dir() -> PathBuf {
    let dir = xdg_base("XDG_CONFIG_HOME", ".config").join(CONFIG_DIR_NAME);
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn config_path() -> PathBuf {
    config_dir().join(CONFIG_FILE_NAME)
}

/// Оригинал: `Backend._normalize_path` (обрезка пробелов, `file://`, `/C:/` -> `C:/`).
pub fn normalize_path(path: &str) -> String {
    let mut p = path.trim().to_string();
    if p.is_empty() {
        return p;
    }
    if let Some(rest) = p.strip_prefix("file://") {
        p = rest.to_string();
    }
    let bytes = p.as_bytes();
    if bytes.len() > 2 && bytes[0] == b'/' && bytes[2] == b':' {
        p.remove(0);
    }
    p
}

/// Разбор INI-файла (совместим с тем, что пишет Python `configparser`).
fn parse_ini(text: &str) -> Vec<(String, String)> {
    let mut section = String::new();
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        if section != SETTINGS_SECTION {
            continue;
        }
        if let Some((key, value)) = line.split_once('=').or_else(|| line.split_once(':')) {
            out.push((key.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    out
}

pub fn load_settings_from(path: &std::path::Path) -> Settings {
    let mut s = Settings::default();
    let Ok(text) = fs::read_to_string(path) else {
        return s;
    };
    for (key, value) in parse_ini(&text) {
        let bool_val = || value.eq_ignore_ascii_case("true");
        match key.as_str() {
            "api_key" => s.api_key = value,
            "download_path" => s.download_path = value,
            "columns" => {
                s.columns = value
                    .parse::<usize>()
                    .unwrap_or(DEFAULT_COLUMNS)
                    .clamp(MIN_COLUMNS, MAX_COLUMNS)
            }
            "last_query" => s.last_query = value,
            "cat_general" => s.cat_general = bool_val(),
            "cat_anime" => s.cat_anime = bool_val(),
            "cat_people" => s.cat_people = bool_val(),
            "purity_sfw" => s.purity_sfw = bool_val(),
            "purity_sketchy" => s.purity_sketchy = bool_val(),
            "purity_nsfw" => s.purity_nsfw = bool_val(),
            "sort_index" => s.sort_index = value.parse().unwrap_or(DEFAULT_SORT_INDEX),
            "resolution_index" => s.resolution_index = value.parse().unwrap_or(0),
            "ratio_index" => s.ratio_index = value.parse().unwrap_or(0),
            "copy_to_gnome_backgrounds" => s.copy_to_gnome_backgrounds = bool_val(),
            _ => {}
        }
    }
    s
}

pub fn load_settings() -> Settings {
    load_settings_from(&config_path())
}

pub fn save_settings_to(path: &std::path::Path, s: &Settings) -> std::io::Result<()> {
    let b = |v: bool| if v { "true" } else { "false" };
    let mut out = String::new();
    out.push_str(&format!("[{SETTINGS_SECTION}]\n"));
    let mut push = |k: &str, v: &str| {
        // Переносы строк в значении сломали бы INI — заменяем на пробел.
        out.push_str(&format!("{k} = {}\n", v.replace(['\n', '\r'], " ")));
    };
    push("api_key", &s.api_key);
    push("download_path", &s.download_path);
    push("columns", &s.columns.to_string());
    push("last_query", &s.last_query);
    push("cat_general", b(s.cat_general));
    push("cat_anime", b(s.cat_anime));
    push("cat_people", b(s.cat_people));
    push("purity_sfw", b(s.purity_sfw));
    push("purity_sketchy", b(s.purity_sketchy));
    push("purity_nsfw", b(s.purity_nsfw));
    push("sort_index", &s.sort_index.to_string());
    push("resolution_index", &s.resolution_index.to_string());
    push("ratio_index", &s.ratio_index.to_string());
    push("copy_to_gnome_backgrounds", b(s.copy_to_gnome_backgrounds));
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, out)
}

pub fn save_settings(s: &Settings) -> std::io::Result<()> {
    save_settings_to(&config_path(), s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_original() {
        let s = Settings::default();
        assert_eq!(s.columns, 4);
        assert_eq!(s.sort_index, 5);
        assert!(s.cat_general && s.cat_anime && s.cat_people);
        assert!(s.purity_sfw && !s.purity_sketchy && !s.purity_nsfw);
        assert!(!s.copy_to_gnome_backgrounds);
    }

    #[test]
    fn normalize_path_matches_original() {
        assert_eq!(normalize_path("  C:\\x  "), "C:\\x");
        assert_eq!(normalize_path("file://C:/y"), "C:/y");
        assert_eq!(normalize_path("/C:/z"), "C:/z");
        assert_eq!(normalize_path("   "), "");
        assert_eq!(normalize_path("/home/user/Pictures"), "/home/user/Pictures");
    }

    #[test]
    fn ini_roundtrip() {
        let dir = std::env::temp_dir().join(format!("wh-test-{}", std::process::id()));
        let path = dir.join("config.ini");
        let mut s = Settings::default();
        s.api_key = "abc123".into();
        s.purity_nsfw = true;
        s.sort_index = 3;
        s.columns = 6;
        s.last_query = "cyberpunk".into();
        save_settings_to(&path, &s).unwrap();
        let loaded = load_settings_from(&path);
        assert_eq!(loaded, s);
        let _ = fs::remove_dir_all(&dir);
    }
}
```

### 4.3. `crates/core/src/models.rs` — модели `Wallpaper`, `Tag`, `WallpaperInfo`

```rust
//! Модели данных (оригинал: `wallhaven_viewer/core/models.py`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// Python-подобное `int(v or 0)`: число, числовая строка, bool; иначе 0.
pub fn json_int(v: &Value) -> i64 {
    match v {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f.trunc() as i64))
            .unwrap_or(0),
        Value::String(s) => s
            .trim()
            .parse::<i64>()
            .ok()
            .or_else(|| s.trim().parse::<f64>().ok().map(|f| f.trunc() as i64))
            .unwrap_or(0),
        Value::Bool(b) => i64::from(*b),
        _ => 0,
    }
}

fn de_int<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(json_int(&v))
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Tag {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub namespace: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Thumbs {
    pub large: String,
    pub original: String,
    pub small: String,
}

/// Сырой элемент `data[]` из `/search`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RawWallpaper {
    pub id: String,
    pub url: String,
    pub path: String,
    pub file_type: String,
    pub resolution: String,
    #[serde(deserialize_with = "de_int")]
    pub dimension_x: i64,
    #[serde(deserialize_with = "de_int")]
    pub dimension_y: i64,
    pub thumbs: Thumbs,
    pub colors: Vec<String>,
    pub tags: Vec<Tag>,
}

/// Обои в том виде, в каком их использует UI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wallpaper {
    pub id: String,
    pub thumb_url: String,
    pub full_url: String,
    /// Страница обоев на сайте (`https://wallhaven.cc/w/<id>`).
    pub page_url: String,
    pub extension: String,
    pub resolution: String,
    pub width: i64,
    pub height: i64,
    pub colors: Vec<String>,
    pub tags: Vec<Tag>,
    /// Локальный файл, если обои уже скачаны.
    pub local_path: Option<PathBuf>,
}

impl Wallpaper {
    /// Оригинал `WallpaperItem.from_api`: id, thumb (`large` или `original`) и `path` обязательны.
    pub fn from_raw(raw: RawWallpaper) -> Option<Self> {
        if raw.id.is_empty() {
            return None;
        }
        let thumb_url = if !raw.thumbs.large.is_empty() {
            raw.thumbs.large
        } else {
            raw.thumbs.original
        };
        if thumb_url.is_empty() || raw.path.is_empty() {
            return None;
        }
        Some(Self {
            id: raw.id,
            thumb_url,
            full_url: raw.path,
            page_url: raw.url,
            extension: raw.file_type.replace("image/", ""),
            resolution: raw.resolution,
            width: raw.dimension_x,
            height: raw.dimension_y,
            colors: raw.colors,
            tags: raw.tags,
            local_path: None,
        })
    }

    pub fn is_downloaded(&self) -> bool {
        self.local_path.as_deref().is_some_and(Path::exists)
    }

    /// `file://`-URI локального файла для показа в GTK (`gdk::FileList`/`Picture`).
    pub fn local_uri(&self) -> Option<String> {
        let path = self.local_path.as_deref()?;
        url::Url::from_file_path(path).ok().map(|u| u.into())
    }

    /// Что показывать в карточке: локальный файл важнее удалённой миниатюры.
    pub fn image_source(&self) -> String {
        self.local_uri().unwrap_or_else(|| self.thumb_url.clone())
    }
}

/// `meta` ответа `/search`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct SearchMeta {
    #[serde(deserialize_with = "de_int")]
    pub current_page: i64,
    #[serde(deserialize_with = "de_int")]
    pub last_page: i64,
    #[serde(deserialize_with = "de_int")]
    pub total: i64,
    pub seed: Option<String>,
}

impl Default for SearchMeta {
    fn default() -> Self {
        Self { current_page: 1, last_page: 1, total: 0, seed: None }
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct SearchResponse {
    #[serde(default)]
    pub data: Vec<RawWallpaper>,
    #[serde(default)]
    pub meta: SearchMeta,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawUser {
    #[serde(default)]
    pub username: String,
}

/// Сырые данные `/w/<id>` (оригинал `get_wallpaper_info` возвращает raw `data`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RawInfo {
    pub id: String,
    pub resolution: String,
    #[serde(deserialize_with = "de_int")]
    pub file_size: i64,
    #[serde(deserialize_with = "de_int")]
    pub views: i64,
    #[serde(deserialize_with = "de_int")]
    pub favorites: i64,
    #[serde(deserialize_with = "de_int")]
    pub favourites: i64,
    pub uploaded_by: Option<String>,
    pub uploader: Option<String>,
    pub user: Option<RawUser>,
    pub tags: Vec<Tag>,
}

impl RawInfo {
    /// `uploaded_by or uploader or user.username or ''`.
    pub fn uploader_name(&self) -> String {
        self.uploaded_by
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.uploader.as_deref().filter(|s| !s.is_empty()))
            .or_else(|| self.user.as_ref().map(|u| u.username.as_str()).filter(|s| !s.is_empty()))
            .unwrap_or("")
            .to_string()
    }

    /// `favorites or favourites`.
    pub fn favorite_count(&self) -> i64 {
        if self.favorites != 0 {
            self.favorites
        } else {
            self.favourites
        }
    }

    pub fn tag_names(&self) -> Vec<String> {
        self.tags.iter().map(|t| t.name.clone()).filter(|n| !n.is_empty()).collect()
    }
}

/// Типизированное представление `/w/<id>` для UI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WallpaperInfo {
    pub id: String,
    pub resolution: String,
    pub file_size: i64,
    pub views: i64,
    pub favorites: i64,
    pub uploader: String,
    pub tags: Vec<Tag>,
}

impl WallpaperInfo {
    pub fn from_raw(raw: RawInfo) -> Self {
        let favorites = raw.favorite_count();
        let uploader = raw.uploader_name();
        Self {
            id: raw.id,
            resolution: raw.resolution,
            file_size: raw.file_size,
            views: raw.views,
            favorites,
            uploader,
            tags: raw.tags,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_search_item_like_original() {
        let v: RawWallpaper = serde_json::from_str(
            r##"{
                "id": "abc123",
                "url": "https://wallhaven.cc/w/abc123",
                "short_url": "https://whvn.cc/abc123",
                "thumbs": { "large": "https://th.wallhaven.cc/lg/ab/abc123.jpg", "original": "x", "small": "s" },
                "path": "https://w.wallhaven.cc/full/ab/wallhaven-abc123.jpg",
                "resolution": "1920x1080",
                "dimension_x": 1920,
                "dimension_y": "1080",
                "file_type": "image/jpeg",
                "colors": ["#000000"],
                "tags": [{ "name": "cyberpunk", "slug": "cyberpunk", "namespace": "genre" }]
            }"##,
        )
        .unwrap();
        let w = Wallpaper::from_raw(v).unwrap();
        assert_eq!(w.id, "abc123");
        assert_eq!(w.extension, "jpeg");
        assert_eq!((w.width, w.height), (1920, 1080));
        assert_eq!(w.thumb_url, "https://th.wallhaven.cc/lg/ab/abc123.jpg");
        assert_eq!(w.tags[0].name, "cyberpunk");
    }

    #[test]
    fn skips_item_without_thumb_or_full() {
        let no_thumb: RawWallpaper = serde_json::from_str(r#"{"id":"a","path":"p","thumbs":{}}"#).unwrap();
        assert!(Wallpaper::from_raw(no_thumb).is_none());
        let no_full: RawWallpaper =
            serde_json::from_str(r#"{"id":"a","thumbs":{"large":"t"}}"#).unwrap();
        assert!(Wallpaper::from_raw(no_full).is_none());
    }

    #[test]
    fn info_fallbacks() {
        let info: RawInfo = serde_json::from_str(
            r#"{"resolution":"3840x2160","file_size":1234567,"views":10,"favourites":7,
                "user":{"username":"someone"},"tags":[{"name":"space"}]}"#,
        )
        .unwrap();
        let i = WallpaperInfo::from_raw(info);
        assert_eq!(i.favorites, 7);
        assert_eq!(i.uploader, "someone");
        assert_eq!(i.tags[0].name, "space");
    }
}
```

### 4.4. `crates/core/src/api.rs` — асинхронный клиент `reqwest` и `SearchQuery`

```rust
//! Асинхронный клиент Wallhaven API (оригинал: `wallhaven_viewer/core/api.py`).

use std::time::Duration;

use serde_json::Value;

use crate::config::Settings;
use crate::models::{RawInfo, SearchMeta, SearchResponse, Wallpaper, WallpaperInfo};

pub const API_URL: &str = "https://wallhaven.cc/api/v1/search";
pub const WALLPAPER_API_URL: &str = "https://wallhaven.cc/api/v1/w";
pub const PAGE_URL_PREFIX: &str = "https://wallhaven.cc/w/";
pub const FULL_IMAGE_URL_PREFIX: &str = "https://w.wallhaven.cc/full/";

pub const SEARCH_TIMEOUT: Duration = Duration::from_secs(10);
pub const INFO_TIMEOUT: Duration = Duration::from_secs(5);
pub const TAGS_TIMEOUT: Duration = Duration::from_secs(10);
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);

/// Подписи для комбобокса сортировки (как в оригинале).
pub const SORT_LABELS: [&str; 7] = [
    "Relevance", "Random", "Date Added", "Views", "Favorites", "Toplist", "Hot",
];
/// Значения параметра `sorting` API.
pub const SORT_MODES: [&str; 7] = [
    "relevance", "random", "date_added", "views", "favorites", "toplist", "hot",
];
pub const SORT_FALLBACK: &str = "views";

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Categories {
    pub general: bool,
    pub anime: bool,
    pub people: bool,
}

impl Default for Categories {
    fn default() -> Self {
        Self { general: true, anime: true, people: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Purity {
    pub sfw: bool,
    pub sketchy: bool,
    pub nsfw: bool,
}

impl Default for Purity {
    fn default() -> Self {
        Self { sfw: true, sketchy: false, nsfw: false }
    }
}

/// Снимок одного поискового запроса. UI не строит URL и параметры сам —
/// он лишь заполняет эту структуру.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    pub text: String,
    pub page: u32,
    pub api_key: String,
    pub categories: Categories,
    pub purity: Purity,
    pub sort_index: usize,
    pub resolution_index: usize,
    pub ratio_index: usize,
}

impl SearchQuery {
    pub fn from_settings(settings: &Settings, text: &str, page: u32) -> Self {
        Self {
            text: text.trim().to_string(),
            page,
            api_key: settings.api_key.clone(),
            categories: Categories {
                general: settings.cat_general,
                anime: settings.cat_anime,
                people: settings.cat_people,
            },
            purity: Purity {
                sfw: settings.purity_sfw,
                sketchy: settings.purity_sketchy,
                nsfw: settings.purity_nsfw,
            },
            sort_index: settings.sort_index,
            resolution_index: settings.resolution_index,
            ratio_index: settings.ratio_index,
        }
    }

    /// Оригинал `WallhavenAPI.build_search_params`: без API-ключа Sketchy/NSFW
    /// принудительно выключаются, даже если в настройках стоят `true`.
    pub fn params(&self) -> Vec<(&'static str, String)> {
        let flag = |b: bool| if b { "1" } else { "0" };
        let has_key = !self.api_key.is_empty();

        let categories = format!(
            "{}{}{}",
            flag(self.categories.general),
            flag(self.categories.anime),
            flag(self.categories.people)
        );
        let purity = format!(
            "{}{}{}",
            flag(self.purity.sfw),
            flag(has_key && self.purity.sketchy),
            flag(has_key && self.purity.nsfw)
        );
        let sorting = SORT_MODES.get(self.sort_index).copied().unwrap_or(SORT_FALLBACK);
        let resolution = RESOLUTION_OPTIONS
            .get(self.resolution_index)
            .map(|(_, v)| *v)
            .unwrap_or("");
        let ratio = RATIO_OPTIONS.get(self.ratio_index).map(|(_, v)| *v).unwrap_or("");

        let mut params: Vec<(&'static str, String)> = vec![
            ("q", self.text.clone()),
            ("categories", categories),
            ("purity", purity),
            ("sorting", sorting.to_string()),
            ("page", self.page.to_string()),
        ];
        if !resolution.is_empty() {
            params.push(("resolutions", resolution.to_string()));
        }
        if !ratio.is_empty() {
            params.push(("ratios", ratio.to_string()));
        }
        if has_key {
            params.push(("apikey", self.api_key.clone()));
        }
        params
    }
}

/// `https://w.wallhaven.cc/full/<id[0..2]>/wallhaven-<id>.<ext>`.
/// Берём два символа (не байта), как Python-срез `id[0:2]`.
pub fn full_image_url(id: &str, extension: &str) -> String {
    let prefix: String = id.chars().take(2).collect();
    format!("{FULL_IMAGE_URL_PREFIX}{prefix}/wallhaven-{id}.{extension}")
}

pub fn page_url(id: &str) -> String {
    format!("{PAGE_URL_PREFIX}{id}")
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("сетевая ошибка: {0}")]
    Network(#[from] reqwest::Error),
    #[error("некорректный ответ API: {0}")]
    Json(#[from] serde_json::Error),
    #[error("ошибка ввода-вывода: {0}")]
    Io(#[from] std::io::Error),
}

/// Результат поиска: элементы текущей страницы + метаданные пагинации.
#[derive(Debug, Clone)]
pub struct SearchPage {
    pub items: Vec<Wallpaper>,
    pub meta: SearchMeta,
}

impl SearchPage {
    /// Оригинал: `has_more = bool(items) and page < last_page`.
    pub fn has_more(&self, page: u32) -> bool {
        !self.items.is_empty() && i64::from(page) < self.meta.last_page
    }
}

#[derive(Clone)]
pub struct WallhavenClient {
    http: reqwest::Client,
}

impl WallhavenClient {
    pub fn new() -> Result<Self, ApiError> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("wallhaven-viewer/", env!("CARGO_PKG_VERSION")))
            .pool_idle_timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self { http })
    }

    /// Доступ к общему `reqwest::Client` (пул соединений, TLS-сессии).
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub async fn search(&self, query: &SearchQuery) -> Result<SearchPage, ApiError> {
        let params = query.params();
        let body = self
            .http
            .get(API_URL)
            .query(&params)
            .timeout(SEARCH_TIMEOUT)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        let parsed: SearchResponse = serde_json::from_slice(&body)?;
        let items = parsed.data.into_iter().filter_map(Wallpaper::from_raw).collect();
        Ok(SearchPage { items, meta: parsed.meta })
    }

    /// `GET /w/<id>` с ограничением времени; `Ok(None)` — нет данных/не 2xx.
    pub async fn wallpaper_info_raw(
        &self,
        wallpaper_id: &str,
        timeout: Duration,
    ) -> Result<Option<RawInfo>, ApiError> {
        let url = format!("{WALLPAPER_API_URL}/{wallpaper_id}");
        let resp = self.http.get(url).timeout(timeout).send().await?;
        if !resp.status().is_success() {
            return Ok(None);
        }
        let value: Value = resp.json().await?;
        let Some(data) = value.get("data").filter(|d| d.as_object().is_some_and(|o| !o.is_empty()))
        else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_value(data.clone())?))
    }

    pub async fn wallpaper_info(&self, wallpaper_id: &str) -> Option<WallpaperInfo> {
        match self.wallpaper_info_raw(wallpaper_id, INFO_TIMEOUT).await {
            Ok(Some(raw)) => Some(WallpaperInfo::from_raw(raw)),
            _ => None,
        }
    }

    /// Теги для окна предпросмотра.
    pub async fn wallpaper_tags(&self, wallpaper_id: &str) -> Vec<String> {
        match self.wallpaper_info_raw(wallpaper_id, TAGS_TIMEOUT).await {
            Ok(Some(raw)) => raw.tag_names(),
            _ => Vec::new(),
        }
    }

    /// Скачать изображение целиком в память (полноразмерное превью).
    pub async fn fetch_bytes(&self, url: &str, timeout: Duration) -> Result<Vec<u8>, ApiError> {
        let bytes = self
            .http
            .get(url)
            .timeout(timeout)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        Ok(bytes.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(settings: &Settings) -> SearchQuery {
        SearchQuery::from_settings(settings, " cyberpunk ", 2)
    }

    #[test]
    fn params_defaults_match_original() {
        let q = query(&Settings::default());
        let p = q.params();
        assert_eq!(p.iter().find(|(k, _)| *k == "q").unwrap().1, "cyberpunk");
        assert_eq!(p.iter().find(|(k, _)| *k == "categories").unwrap().1, "111");
        assert_eq!(p.iter().find(|(k, _)| *k == "purity").unwrap().1, "100");
        assert_eq!(p.iter().find(|(k, _)| *k == "sorting").unwrap().1, "toplist");
        assert_eq!(p.iter().find(|(k, _)| *k == "page").unwrap().1, "2");
        assert!(!p.iter().any(|(k, _)| *k == "apikey"));
        assert!(!p.iter().any(|(k, _)| *k == "resolutions"));
        assert!(!p.iter().any(|(k, _)| *k == "ratios"));
    }

    #[test]
    fn sketchy_and_nsfw_require_api_key() {
        let mut s = Settings::default();
        s.purity_sketchy = true;
        s.purity_nsfw = true;
        let without = query(&s).params();
        assert_eq!(without.iter().find(|(k, _)| *k == "purity").unwrap().1, "100");

        s.api_key = "secret".into();
        s.resolution_index = 3; // 1920x1080
        s.ratio_index = 1; // 16x9
        let with = query(&s).params();
        assert_eq!(with.iter().find(|(k, _)| *k == "purity").unwrap().1, "111");
        assert_eq!(with.iter().find(|(k, _)| *k == "apikey").unwrap().1, "secret");
        assert_eq!(with.iter().find(|(k, _)| *k == "resolutions").unwrap().1, "1920x1080");
        assert_eq!(with.iter().find(|(k, _)| *k == "ratios").unwrap().1, "16x9");
    }

    #[test]
    fn out_of_range_sort_falls_back_to_views() {
        let mut s = Settings::default();
        s.sort_index = 99;
        let p = query(&s).params();
        assert_eq!(p.iter().find(|(k, _)| *k == "sorting").unwrap().1, "views");
    }

    #[test]
    fn full_image_url_uses_two_chars_prefix() {
        assert_eq!(
            full_image_url("abc123", "jpg"),
            "https://w.wallhaven.cc/full/ab/wallhaven-abc123.jpg"
        );
        assert_eq!(full_image_url("x", "png"), "https://w.wallhaven.cc/full/x/wallhaven-x.png");
    }
}
```

### 4.5. `crates/core/src/cache.rs`

```rust
//! Кэш, sidecar-метаданные и пути загрузок (оригинал: `core/cache.py` + `ui_qt/backend.py`).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

use crate::config::{home_dir, xdg_base};

pub const CACHE_DIR_NAME: &str = "wallhaven_viewer_cache";
pub const CACHE_MAX_AGE_DAYS: u64 = 7;
pub const CACHE_MAX_TOTAL_MB: u64 = 300;
const ID_PREFIXES: [&str; 4] = ["wallhaven-", "full-", "w-", "wh-"];

/// `$XDG_CACHE_HOME` или `~/.cache` + `wallhaven_viewer_cache`.
pub fn cache_dir() -> Option<PathBuf> {
    let dir = xdg_base("XDG_CACHE_HOME", ".cache").join(CACHE_DIR_NAME);
    match fs::create_dir_all(&dir) {
        Ok(()) => Some(dir),
        Err(e) => {
            eprintln!("Ошибка создания папки кэша: {e}");
            None
        }
    }
}

pub fn meta_dir() -> Option<PathBuf> {
    let dir = cache_dir()?.join("meta");
    match fs::create_dir_all(&dir) {
        Ok(()) => Some(dir),
        Err(e) => {
            eprintln!("Ошибка создания папки метаданных: {e}");
            None
        }
    }
}

/// Путь кэша миниатюры: имя файла = последний сегмент URL.
pub fn thumbnail_cache_path(thumb_url: &str, cache_dir: &Path) -> Option<PathBuf> {
    let name = thumb_url.rsplit('/').next().filter(|s| !s.is_empty())?;
    Some(cache_dir.join(name))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Sidecar: `meta/<sha256(abspath)>.json`.
pub fn sidecar_path_for_image(image_path: &Path) -> Option<PathBuf> {
    let meta = meta_dir()?;
    let abs = std::path::absolute(image_path).unwrap_or_else(|_| image_path.to_path_buf());
    let key = sha256_hex(abs.to_string_lossy().as_bytes());
    Some(meta.join(format!("{key}.json")))
}

/// `wallhaven-abc.jpg` -> `abc`; префиксы снимаются цепочкой, как в оригинале.
pub fn extract_wallpaper_id(filename: &str) -> String {
    let mut name = filename.split('.').next().unwrap_or("").to_string();
    for prefix in ID_PREFIXES {
        if let Some(rest) = name.strip_prefix(prefix) {
            name = rest.to_string();
        }
    }
    name
}

pub fn is_image_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png"))
}

/// Папка по умолчанию: `$XDG_DOWNLOAD_DIR`, `~/Downloads`, `~/Загрузки`,
/// `~/Documents`, `~/Документы` (первая существующая) + `/Wallhaven`, иначе `~/Wallhaven`.
pub fn default_download_dir() -> PathBuf {
    let home = home_dir();
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = env::var_os("XDG_DOWNLOAD_DIR").filter(|v| !v.is_empty()) {
        candidates.push(PathBuf::from(dir));
    }
    candidates.extend([
        home.join("Downloads"),
        home.join("Загрузки"),
        home.join("Documents"),
        home.join("Документы"),
    ]);
    for candidate in candidates {
        if candidate.is_dir() {
            return candidate.join("Wallhaven");
        }
    }
    home.join("Wallhaven")
}

/// Чистка кэша: сначала файлы старше `max_age_days`, затем самые старые,
/// пока суммарный размер не станет <= `max_total_mb`. Только верхний уровень.
pub fn clean_cache(max_age_days: u64, max_total_mb: Option<u64>) {
    let Some(cache) = cache_dir() else { return };
    let now = SystemTime::now();
    let max_age = Duration::from_secs(max_age_days * 24 * 60 * 60);

    struct Entry {
        path: PathBuf,
        modified: SystemTime,
        size: u64,
    }

    let mut files: Vec<Entry> = fs::read_dir(&cache)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let meta = fs::metadata(&path).ok()?;
            meta.is_file().then(|| Entry {
                path,
                modified: meta.modified().unwrap_or(now),
                size: meta.len(),
            })
        })
        .collect();

    files.retain(|f| {
        let expired = now.duration_since(f.modified).unwrap_or_default() > max_age;
        !(expired && fs::remove_file(&f.path).is_ok())
    });

    let Some(limit) = max_total_mb.map(|mb| mb * 1024 * 1024) else { return };
    let mut total: u64 = files.iter().map(|f| f.size).sum();
    if total <= limit {
        return;
    }
    files.sort_by_key(|f| f.modified);
    for f in files {
        if fs::remove_file(&f.path).is_ok() {
            total = total.saturating_sub(f.size);
        }
        if total <= limit {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_ids_like_original() {
        assert_eq!(extract_wallpaper_id("wallhaven-abc123.jpg"), "abc123");
        assert_eq!(extract_wallpaper_id("full-w-wh-x9.png"), "x9");
        assert_eq!(extract_wallpaper_id("abc123.jpeg"), "abc123");
        assert_eq!(extract_wallpaper_id("plain"), "plain");
    }

    #[test]
    fn thumbnail_name_is_last_url_segment() {
        let p = thumbnail_cache_path("https://th.wallhaven.cc/lg/ab/abc.jpg?x=1", Path::new("/c"));
        assert_eq!(p, Some(PathBuf::from("/c/abc.jpg?x=1")));
    }
}
```

### 4.6. `crates/core/src/download.rs` — `DownloadManager`

```rust
//! Загрузка файлов, sidecar-метаданные и учёт скачанных обоев.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::api::{full_image_url, ApiError, WallhavenClient, DOWNLOAD_TIMEOUT, INFO_TIMEOUT};
use crate::cache;
use crate::config::{normalize_path, Settings};
use crate::models::{RawInfo, Wallpaper};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downloaded {
    pub wallpaper_id: String,
    pub path: PathBuf,
}

#[derive(Clone)]
pub struct DownloadManager {
    client: WallhavenClient,
}

impl DownloadManager {
    pub fn new(client: WallhavenClient) -> Self {
        Self { client }
    }

    /// Полный сценарий сохранения: путь -> скачивание -> sidecar.
    ///
    /// * `destination = Some(path)` — пользователь явно выбрал файл (диалог «Сохранить»);
    /// * `destination = None` — автоимя `wallhaven-<id>.<ext>` в папке из настроек
    ///   или в папке по умолчанию (`Downloads/Wallhaven`).
    pub async fn save(
        &self,
        url: &str,
        wallpaper_id: &str,
        destination: Option<&Path>,
        settings: &Settings,
    ) -> Result<Downloaded, ApiError> {
        let local_path = resolve_local_path(url, wallpaper_id, destination, settings);
        if let Some(parent) = local_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            tokio::fs::create_dir_all(parent).await?;
        }
        self.download_file(url, &local_path).await?;

        // Метаданные не обязательны: сбой API не должен отменять скачивание.
        if let Ok(Some(info)) = self.client.wallpaper_info_raw(wallpaper_id, INFO_TIMEOUT).await {
            let _ = write_sidecar(&local_path, &info).await;
        }
        Ok(Downloaded { wallpaper_id: wallpaper_id.to_string(), path: local_path })
    }

    async fn download_file(&self, url: &str, dest: &Path) -> Result<(), ApiError> {
        let bytes = self
            .client
            .http()
            .get(url)
            .timeout(DOWNLOAD_TIMEOUT)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        // Пишем во временный файл и переименовываем: недокачанный файл не попадёт в «Скачанные».
        let file_name = dest.file_name().and_then(|n| n.to_str()).unwrap_or("wallpaper");
        let tmp = dest.with_file_name(format!(".{file_name}.part"));
        tokio::fs::write(&tmp, &bytes).await?;
        tokio::fs::rename(&tmp, dest).await?;
        Ok(())
    }
}

/// Правила имени файла из оригинального `Backend.saveTo`.
pub fn resolve_local_path(
    url: &str,
    wallpaper_id: &str,
    destination: Option<&Path>,
    settings: &Settings,
) -> PathBuf {
    if let Some(dest) = destination.filter(|p| !p.as_os_str().is_empty()) {
        return PathBuf::from(normalize_path(&dest.to_string_lossy()));
    }

    let url_without_query = url.split(['?', '#']).next().unwrap_or(url);
    let mut basename = url_without_query.rsplit('/').next().unwrap_or("").to_string();
    if basename.is_empty() || !basename.contains('.') {
        let ext = url_without_query
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "jpg" | "jpeg" | "png"))
            .unwrap_or_else(|| "jpg".to_string());
        basename = format!("{wallpaper_id}.{ext}");
    }

    let configured = normalize_path(&settings.download_path);
    let dir = if configured.is_empty() {
        cache::default_download_dir()
    } else {
        PathBuf::from(configured)
    };
    dir.join(basename)
}

/// Sidecar-файл с метаданными и тегами (оригинальный `_write_sidecar`).
pub async fn write_sidecar(image_path: &Path, info: &RawInfo) -> std::io::Result<()> {
    let Some(sidecar) = cache::sidecar_path_for_image(image_path) else {
        return Ok(());
    };
    let meta = serde_json::json!({
        "size": format!("{:.2} MB", info.file_size as f64 / 1_048_576.0),
        "uploader": info.uploader_name(),
        "views": info.views,
        "favorites": info.favorite_count(),
        "resolution": info.resolution,
    });
    let document = serde_json::json!({ "meta": meta, "tags": info.tag_names() });
    if let Some(parent) = sidecar.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(sidecar, serde_json::to_string_pretty(&document)?).await
}

/// Сканирует папку загрузок: `{id: путь}` (как `scan_downloaded` в оригинале).
pub fn scan_downloaded(settings: &Settings) -> BTreeMap<String, PathBuf> {
    let configured = normalize_path(&settings.download_path);
    let dir = if configured.is_empty() {
        cache::default_download_dir()
    } else {
        PathBuf::from(configured)
    };
    let mut found = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !cache::is_image_ext(&path) {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let id = cache::extract_wallpaper_id(name);
        if !id.is_empty() {
            found.insert(id, path);
        }
    }
    found
}

/// Список для вкладки «Скачанные»: локальные файлы как `Wallpaper` с локальной миниатюрой.
pub fn downloaded_wallpapers(settings: &Settings) -> Vec<Wallpaper> {
    scan_downloaded(settings)
        .into_iter()
        .map(|(id, path)| {
            let local_uri = url::Url::from_file_path(&path).map(|u| u.into()).unwrap_or_default();
            Wallpaper {
                full_url: full_image_url(&id, "jpg"),
                page_url: crate::api::page_url(&id),
                thumb_url: local_uri,
                id,
                local_path: Some(path),
                ..Wallpaper::default()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_name_uses_url_basename() {
        let s = Settings { download_path: "/tmp/wallpapers".into(), ..Settings::default() };
        let p = resolve_local_path(
            "https://w.wallhaven.cc/full/ab/wallhaven-abc123.jpg",
            "abc123",
            None,
            &s,
        );
        assert_eq!(p, PathBuf::from("/tmp/wallpapers/wallhaven-abc123.jpg"));
    }

    #[test]
    fn explicit_destination_wins() {
        let s = Settings::default();
        let dest = Path::new("/tmp/my.jpg");
        let p = resolve_local_path("https://x/y.jpg", "abc", Some(dest), &s);
        assert_eq!(p, PathBuf::from("/tmp/my.jpg"));
    }

    #[test]
    fn fallback_name_without_extension() {
        let s = Settings { download_path: "/tmp/wp".into(), ..Settings::default() };
        let p = resolve_local_path("https://example.com/download/abc123", "abc123", None, &s);
        assert_eq!(p, PathBuf::from("/tmp/wp/abc123.jpg"));
    }
}
```

### 4.7. `crates/core/src/wallpaper.rs` — установка обоев

```rust
//! Установка обоев рабочего стола (оригинал: `core/wallpaper_setter.py`).

use std::path::Path;

/// Устанавливает обои. `true` — хотя бы один метод среды завершился успешно.
pub async fn set_desktop_wallpaper(image_path: &Path) -> bool {
    let Ok(abs) = std::path::absolute(image_path) else {
        return false;
    };
    if !abs.exists() {
        return false;
    }

    #[cfg(target_os = "windows")]
    {
        set_windows(&abs)
    }

    #[cfg(target_os = "linux")]
    {
        use linux::{set_gnome, set_kde, set_via_portal, set_xfce};

        let desktop = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_ascii_uppercase();

        if desktop.contains("KDE") {
            // Как в оригинале: на KDE сначала нативные методы, портал — запасной.
            return if set_kde(&abs).await { true } else { set_via_portal(&abs).await };
        }
        if set_via_portal(&abs).await {
            return true;
        }
        if desktop.contains("GNOME") || desktop.contains("CINNAMON") {
            return set_gnome(&abs).await;
        }
        if desktop.contains("XFCE") {
            return set_xfce(&abs).await;
        }
        false
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        false
    }
}

#[cfg(target_os = "windows")]
fn set_windows(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
    };
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            wide.as_mut_ptr().cast(),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        ) != 0
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::Path;
    use std::process::Stdio;
    use std::time::Duration;

    use tokio::process::Command;

    pub(super) async fn set_via_portal(path: &Path) -> bool {
        let uri = file_uri(path);
        run_ok(
            "gdbus",
            &[
                "call",
                "--session",
                "--dest",
                "org.freedesktop.portal.Desktop",
                "--object-path",
                "/org/freedesktop/portal/desktop",
                "--method",
                "org.freedesktop.portal.Wallpaper.SetWallpaperURI",
                "",
                &uri,
                "{}",
            ],
            Duration::from_secs(10),
        )
        .await
    }

    pub(super) async fn set_gnome(path: &Path) -> bool {
        let uri = file_uri(path);
        let light = run_ok(
            "gsettings",
            &["set", "org.gnome.desktop.background", "picture-uri", &uri],
            Duration::from_secs(10),
        )
        .await;
        let _ = run_ok(
            "gsettings",
            &["set", "org.gnome.desktop.background", "picture-uri-dark", &uri],
            Duration::from_secs(10),
        )
        .await;
        light
    }

    pub(super) async fn set_kde(path: &Path) -> bool {
        let raw_path = path.to_string_lossy().into_owned();
        if run_ok("plasma-apply-wallpaperimage", &[&raw_path], Duration::from_secs(15)).await {
            return true;
        }
        let uri = file_uri(path);
        let script = format!(
            "var allDesktops = desktops();\
             for (var i = 0; i < allDesktops.length; i++) {{\
               var d = allDesktops[i];\
               d.wallpaperPlugin = \"org.kde.image\";\
               d.currentConfigGroup = Array(\"Wallpaper\", \"org.kde.image\", \"General\");\
               d.writeConfig(\"Image\", \"{uri}\");\
             }}"
        );
        run_ok(
            "gdbus",
            &[
                "call",
                "--session",
                "--dest",
                "org.kde.plasmashell",
                "--object-path",
                "/PlasmaShell",
                "--method",
                "org.kde.PlasmaShell.evaluateScript",
                &script,
            ],
            Duration::from_secs(15),
        )
        .await
    }

    pub(super) async fn set_xfce(path: &Path) -> bool {
        let raw_path = path.to_string_lossy().into_owned();
        run_ok(
            "xfconf-query",
            &[
                "-c",
                "xfce4-desktop",
                "-p",
                "/backdrop/screen0/monitor0/workspace0/last-image",
                "-s",
                &raw_path,
            ],
            Duration::from_secs(10),
        )
        .await
    }

    fn file_uri(path: &Path) -> String {
        url::Url::from_file_path(path)
            .map(String::from)
            .unwrap_or_else(|_| format!("file://{}", path.display()))
    }

    async fn run_ok(program: &str, args: &[&str], timeout: Duration) -> bool {
        let fut = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        matches!(tokio::time::timeout(timeout, fut).await, Ok(Ok(status)) if status.success())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn missing_file_is_not_set() {
        assert!(!set_desktop_wallpaper(Path::new("/definitely/not/here.jpg")).await);
    }
}
```

### 4.8. Замечания по ядру

* `SearchQuery::from_settings` — единственное место, где настройки превращаются в
  параметры запроса. UI передаёт `Settings` и текст, но никогда не собирает URL сам.
* `WallpaperClient::http()` отдаёт общий `reqwest::Client` менеджеру загрузок, чтобы
  переиспользовать пул соединений и TLS-сессии.
* `DownloadManager::save` пишет файл во временный `.<name>.part` и переименовывает
  только после успешной загрузки: недокачанный файл не появится во вкладке
  «Скачанные». Ошибка получения метаданных не отменяет скачивание — sidecar пишется
  best-effort, как в оригинале.
* `wallpaper::set_desktop_wallpaper` возвращает `bool`: `true`, если сработал хотя бы
  один способ окружения; строки сообщений об успехе/ошибке формирует UI
  («Установлено успешно» / «Не удалось установить обои: нет портала или поддерживаемого
  окружения» / «Ошибка установки обоев: …»).
* Для Linux-команд используются `tokio::process::Command` и `tokio::time::timeout` —
  зависший `gdbus` или `gsettings` не подвесит приложение.

---

## 5. Код интерфейса (`wallhaven-gtk`, GTK4 + libadwaita)

> **Важно про проверку.** Ядро из раздела 4 скомпилировано и протестировано. GTK-часть
> ниже в окружении подготовки документа не собиралась (нет GTK4/libadwaita dev-пакетов
> и системного линкера). Код написан под `gtk4 = "0.9"`, `libadwaita = "0.7"`,
> `glib = "0.20"`; перед релизом его нужно собрать в CI/Flatpak-сборке. Архитектурные
> решения (единственный tokio-runtime, мост через `std::sync::mpsc` + `glib::timeout_add_local`,
> проверка токена запроса, отсутствие `block_on` в GTK-потоке) — основные для паритета и
> стабильности.

### 5.0. Как устроен мост «tokio → GTK»

1. `main.rs` создаёт **один** `tokio::runtime::MultiThread` и один `reqwest::Client`
   (внутри `WallhavenClient`).
2. `Backend` хранит `Handle`, `Arc<WallhavenClient>`, `DownloadManager`, `mpsc::Sender<UiMsg>`
   и семафор на 8 одновременных миниатюр. Каждый метод `Backend` делает
   `handle.spawn(async move { … tx.send(UiMsg::…) })` и сразу возвращается — GTK-поток
   не блокируется.
3. В `MainWindow` создаётся `std::sync::mpsc::channel::<UiMsg>()`; GTK-поток раз в 16 мс
   (таймер GLib) забирает все накопившиеся сообщения через `try_recv()` и обрабатывает
   их. Никакие данные не мутируют виджеты из tokio-потоков — только из GTK-потока.
4. У каждого поиска есть `token: u64`. Новый поиск (или переключение на «Скачанные»)
   увеличивает токен; ответы с устаревшим токеном отбрасываются — это защита от гонки
   «медленный старый запрос пришёл после нового».
5. `Rc<RefCell<State>>` не удерживается через `.await` (в GTK-части вообще нет `.await`).
   Колбэки, которые могут быть вызваны повторно во время изменения виджетов (скролл,
   переключатели), используют `try_borrow`/`try_borrow_mut`, а сообщения сначала
   собираются в `Vec`, и только потом обрабатываются — без вложенных заимствований.

### 5.1. `crates/ui-gtk/src/main.rs`

```rust
mod app;
mod bridge;
mod preview;
mod settings_dialog;
mod widgets;
mod window;

use std::sync::Arc;

use gtk::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;
use libadwaita as adw;
use wallhaven_core::api::WallhavenClient;

fn main() -> glib::ExitCode {
    // Один tokio-runtime на приложение. Сеть, диск и внешние команды — только здесь.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("wallhaven-net")
        .enable_all()
        .build()
        .expect("не удалось создать tokio runtime");

    let client = Arc::new(WallhavenClient::new().expect("не удалось создать HTTP-клиент"));

    let app = adw::Application::builder()
        .application_id("cc.wallhaven.Viewer")
        .flags(gio::ApplicationFlags::empty())
        .build();

    let handle = runtime.handle().clone();
    app.connect_activate(move |app| app::activate(app, handle.clone(), Arc::clone(&client)));

    let code = app.run();
    drop(runtime); // после выхода из GTK-цикла фоновые задачи больше не нужны
    code
}
```

### 5.2. `crates/ui-gtk/src/app.rs`

```rust
use std::sync::Arc;

use gtk::prelude::*;
use gtk::gdk;
use gtk4 as gtk;
use libadwaita as adw;
use wallhaven_core::api::WallhavenClient;

use crate::window::MainWindow;

pub fn activate(
    app: &adw::Application,
    handle: tokio::runtime::Handle,
    client: Arc<WallhavenClient>,
) {
    load_css();

    // Как в оригинале: окно одно, повторная активация только показывает его.
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }

    let window = MainWindow::new(app, handle, client);
    window.present();
}

#[allow(deprecated)] // load_from_data доступен с GTK 4.0; load_from_string — только с 4.12
fn load_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(include_str!("../resources/style.css"));
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}
```

### 5.3. `crates/ui-gtk/src/bridge.rs`

```rust
//! Мост между GTK-потоком и tokio: UI отправляет запросы через `Backend`,
//! получает результаты сообщениями `UiMsg` через `std::sync::mpsc`.

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use tokio::runtime::Handle;
use tokio::sync::Semaphore;

use wallhaven_core::api::{WallhavenClient, DOWNLOAD_TIMEOUT, SEARCH_TIMEOUT};
use wallhaven_core::cache;
use wallhaven_core::config::Settings;
use wallhaven_core::download::DownloadManager;
use wallhaven_core::models::Wallpaper;
use wallhaven_core::wallpaper::set_desktop_wallpaper;

#[derive(Debug)]
pub enum UiMsg {
    SearchDone {
        token: u64,
        reset: bool,
        items: Vec<Wallpaper>,
        has_more: bool,
    },
    SearchFailed {
        token: u64,
    },
    ThumbLoaded {
        id: String,
        bytes: Vec<u8>,
    },
    TagsLoaded {
        id: String,
        tags: Vec<String>,
    },
    FullLoaded {
        id: String,
        bytes: Vec<u8>,
    },
    FullFailed {
        id: String,
    },
    Saved {
        wallpaper: Wallpaper,
        path: PathBuf,
    },
    SaveFailed {
        error: String,
    },
    WallpaperSet {
        ok: bool,
    },
}

#[derive(Clone)]
pub struct Backend {
    handle: Handle,
    client: Arc<WallhavenClient>,
    downloads: DownloadManager,
    tx: Sender<UiMsg>,
    thumb_sem: Arc<Semaphore>,
}

impl Backend {
    pub fn new(handle: Handle, client: Arc<WallhavenClient>, tx: Sender<UiMsg>) -> Self {
        let downloads = DownloadManager::new((*client).clone());
        Self {
            handle,
            client,
            downloads,
            tx,
            thumb_sem: Arc::new(Semaphore::new(8)),
        }
    }

    pub fn clean_cache(&self) {
        self.handle.spawn_blocking(|| {
            cache::clean_cache(
                cache::CACHE_MAX_AGE_DAYS,
                Some(cache::CACHE_MAX_TOTAL_MB),
            );
        });
    }

    /// Запускает поиск. `reset = true` — новая выдача с 1-й страницы,
    /// `reset = false` — догрузка следующей страницы (бесконечный скролл).
    pub fn search(&self, settings: &Settings, text: String, page: u32, reset: bool, token: u64) {
        let query = wallhaven_core::api::SearchQuery::from_settings(settings, &text, page);
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        self.handle.spawn(async move {
            let msg = match client.search(&query).await {
                Ok(found) => {
                    let has_more = found.has_more(page);
                    UiMsg::SearchDone {
                        token,
                        reset,
                        items: found.items,
                        has_more,
                    }
                }
                Err(e) => {
                    eprintln!("Ошибка поиска: {e}");
                    UiMsg::SearchFailed { token }
                }
            };
            let _ = tx.send(msg);
        });
    }

    /// Миниатюра: сначала диск-кэш (`~/.cache/wallhaven_viewer_cache`), затем сеть.
    pub fn load_thumb(&self, id: String, url: String) {
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        let sem = Arc::clone(&self.thumb_sem);
        self.handle.spawn(async move {
            let Ok(_permit) = sem.acquire_owned().await else {
                return;
            };
            let path = cache::cache_dir()
                .and_then(|dir| cache::thumbnail_cache_path(&url, &dir));

            let cached = match path.as_ref().filter(|p| p.is_file()) {
                Some(p) => tokio::fs::read(p).await.ok(),
                None => None,
            };
            let bytes = match cached {
                Some(bytes) => Some(bytes),
                None => match client.fetch_bytes(&url, SEARCH_TIMEOUT).await {
                    Ok(bytes) => {
                        if let Some(p) = path {
                            let _ = tokio::fs::write(p, &bytes).await;
                        }
                        Some(bytes)
                    }
                    Err(_) => None,
                },
            };
            if let Some(bytes) = bytes {
                let _ = tx.send(UiMsg::ThumbLoaded { id, bytes });
            }
        });
    }

    /// Кликабельные теги для окна предпросмотра (`GET /w/{id}`).
    pub fn load_tags(&self, id: String) {
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        self.handle.spawn(async move {
            let tags = client.wallpaper_tags(&id).await;
            let _ = tx.send(UiMsg::TagsLoaded { id, tags });
        });
    }

    /// Полноразмерное изображение для окна предпросмотра (в память, как в оригинале).
    pub fn load_full(&self, id: String, url: String) {
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        self.handle.spawn(async move {
            match client.fetch_bytes(&url, DOWNLOAD_TIMEOUT).await {
                Ok(bytes) => {
                    let _ = tx.send(UiMsg::FullLoaded { id, bytes });
                }
                Err(_) => {
                    let _ = tx.send(UiMsg::FullFailed { id });
                }
            }
        });
    }

    /// Сохранение: `destination = None` — автоимя `wallhaven-<id>.<ext>` в папке настроек.
    pub fn save(&self, wallpaper: Wallpaper, destination: Option<PathBuf>, settings: Settings) {
        let manager = self.downloads.clone();
        let tx = self.tx.clone();
        self.handle.spawn(async move {
            match manager
                .save(
                    &wallpaper.full_url,
                    &wallpaper.id,
                    destination.as_deref(),
                    &settings,
                )
                .await
            {
                Ok(saved) => {
                    let _ = tx.send(UiMsg::Saved {
                        wallpaper,
                        path: saved.path,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::SaveFailed {
                        error: e.to_string(),
                    });
                }
            }
        });
    }

    /// Установка обоев рабочего стола (портал/KDE/GNOME/XFCE/Win32 — внутри ядра).
    pub fn set_wallpaper(&self, path: PathBuf) {
        let tx = self.tx.clone();
        self.handle.spawn(async move {
            let ok = set_desktop_wallpaper(&path).await;
            let _ = tx.send(UiMsg::WallpaperSet { ok });
        });
    }
}
```

### 5.4. `crates/ui-gtk/src/widgets/chip.rs`

```rust
use gtk::prelude::*;
use gtk4 as gtk;

/// Чип в стиле оригинала: `ToggleButton` высотой 34 px, шрифт 12 px.
/// В сегментированной группе дополнительно получает класс `flat`.
pub fn chip(label: &str) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::with_label(label);
    button.add_css_class("chip");
    button
}
```

### 5.5. `crates/ui-gtk/src/widgets/segmented.rs`

```rust
use std::rc::Rc;

use gtk::prelude::*;
use gtk4 as gtk;

use super::chip::chip;

/// Сегментированная группа (аналог QML `Segmented`): общая рамка radius 4,
/// без зазоров, тонкие разделители между чипами. Переключатели независимы,
/// как `GtkToggleButton` в `mainwindow.ui` (General/Anime/People и SFW/Sketchy/NSFW
/// можно включать в любых комбинациях).
#[derive(Clone)]
pub struct Segmented {
    pub widget: gtk::Box,
    buttons: Vec<gtk::ToggleButton>,
}

impl Segmented {
    pub fn new(labels: &[&str], active: &[bool]) -> Self {
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        widget.add_css_class("segmented");
        widget.set_valign(gtk::Align::Center);

        let buttons: Vec<gtk::ToggleButton> = labels.iter().map(|l| chip(l)).collect();
        let last = buttons.len().saturating_sub(1);
        for (i, button) in buttons.iter().enumerate() {
            button.add_css_class("flat");
            if i == 0 {
                button.add_css_class("left-rounded");
            }
            if i == last {
                button.add_css_class("right-rounded");
            }
            if let Some(&on) = active.get(i) {
                button.set_active(on);
            }
            widget.append(button);
        }
        Self { widget, buttons }
    }

    pub fn is_active(&self, index: usize) -> bool {
        self.buttons.get(index).is_some_and(|b| b.is_active())
    }

    pub fn set_active(&self, index: usize, active: bool) {
        if let Some(button) = self.buttons.get(index) {
            button.set_active(active);
        }
    }

    /// Колбэк на переключение: `(индекс, новое состояние)`.
    pub fn connect_changed<F: Fn(usize, bool) + 'static>(&self, f: F) {
        let f = Rc::new(f);
        for (i, button) in self.buttons.iter().enumerate() {
            let f = Rc::clone(&f);
            button.connect_toggled(move |btn| f(i, btn.is_active()));
        }
    }
}
```

### 5.6. `crates/ui-gtk/src/widgets/card.rs` — `WallpaperCard`

```rust
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};
use gtk4 as gtk;

use wallhaven_core::models::Wallpaper;

/// Карточка обоев в `GtkFlowBox` (QML `WallpaperCard`):
/// скруглённая миниатюра, спиннер загрузки, «Нет превью», затемнение с id
/// при наведении и зелёная галочка «скачано» (#2ecc71) в правом нижнем углу.
#[derive(Clone)]
pub struct WallpaperCard {
    pub root: gtk::FlowBoxChild,
    wallpaper: Rc<RefCell<Wallpaper>>,
    picture: gtk::Picture,
    spinner: gtk::Spinner,
    error: gtk::Label,
    badge: gtk::Label,
    thumb_requested: Rc<RefCell<bool>>,
}

impl WallpaperCard {
    pub fn new(wallpaper: Wallpaper) -> Self {
        let overlay = gtk::Overlay::new();
        overlay.add_css_class("card");
        overlay.set_overflow(gtk::Overflow::Hidden);
        overlay.set_margin_top(6);
        overlay.set_margin_bottom(6);
        overlay.set_margin_start(6);
        overlay.set_margin_end(6);
        overlay.set_hexpand(true);
        overlay.set_vexpand(true);

        let picture = gtk::Picture::new();
        picture.set_content_fit(gtk::ContentFit::Cover);
        picture.set_can_shrink(true);
        picture.set_hexpand(true);
        picture.set_vexpand(true);
        overlay.set_child(Some(&picture));

        let spinner = gtk::Spinner::new();
        spinner.set_size_request(28, 28);
        spinner.set_halign(gtk::Align::Center);
        spinner.set_valign(gtk::Align::Center);
        spinner.add_css_class("card-spinner");
        overlay.add_overlay(&spinner);

        let error = gtk::Label::new(Some("Нет превью"));
        error.add_css_class("card-error");
        error.set_halign(gtk::Align::Center);
        error.set_valign(gtk::Align::Center);
        error.set_visible(false);
        overlay.add_overlay(&error);

        // Затемнение + id обоев при наведении (как overlay в WallpaperCard.qml).
        let hover = gtk::Box::new(gtk::Orientation::Vertical, 0);
        hover.add_css_class("card-hover");
        hover.set_halign(gtk::Align::Fill);
        hover.set_valign(gtk::Align::Fill);
        hover.set_hexpand(true);
        hover.set_vexpand(true);
        hover.set_visible(false);
        let id_label = gtk::Label::new(Some(&wallpaper.id));
        id_label.add_css_class("card-id");
        id_label.set_halign(gtk::Align::Start);
        id_label.set_valign(gtk::Align::End);
        id_label.set_hexpand(true);
        id_label.set_vexpand(true);
        id_label.set_ellipsize(glib::pango::EllipsizeMode::End);
        id_label.set_margin_start(10);
        id_label.set_margin_end(10);
        id_label.set_margin_bottom(10);
        hover.append(&id_label);
        overlay.add_overlay(&hover);

        let badge = gtk::Label::new(Some("✓"));
        badge.add_css_class("downloaded-badge");
        badge.set_halign(gtk::Align::End);
        badge.set_valign(gtk::Align::End);
        badge.set_margin_end(10);
        badge.set_margin_bottom(10);
        badge.set_visible(false);
        overlay.add_overlay(&badge);

        let motion = gtk::EventControllerMotion::new();
        let hover_enter = hover.clone();
        motion.connect_enter(move |_, _, _| hover_enter.set_visible(true));
        let hover_leave = hover.clone();
        motion.connect_leave(move |_| hover_leave.set_visible(false));
        overlay.add_controller(motion);

        let root = gtk::FlowBoxChild::new();
        root.add_css_class("card-cell");
        root.set_widget_name(&wallpaper.id);
        root.set_child(Some(&overlay));

        let card = Self {
            root,
            wallpaper: Rc::new(RefCell::new(wallpaper)),
            picture,
            spinner: spinner.clone(),
            error,
            badge,
            thumb_requested: Rc::new(RefCell::new(false)),
        };

        let local = {
            let w = card.wallpaper.borrow();
            w.local_path.clone().filter(|p| p.is_file())
        };
        if let Some(path) = local {
            card.show_local(&path);
        } else {
            card.spinner.start();
            card.spinner.set_visible(true);
        }
        card
    }

    pub fn needs_thumb(&self) -> bool {
        if self.wallpaper.borrow().is_downloaded() {
            return false;
        }
        !*self.thumb_requested.borrow()
    }

    pub fn mark_thumb_requested(&self) {
        *self.thumb_requested.borrow_mut() = true;
    }

    /// Устанавливает миниатюру из байтов (после `UiMsg::ThumbLoaded`).
    pub fn set_thumbnail(&self, bytes: &[u8]) -> bool {
        match gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes.to_vec())) {
            Ok(texture) => {
                self.picture.set_paintable(Some(&texture));
                self.finish_loading();
                true
            }
            Err(_) => {
                self.show_error();
                false
            }
        }
    }

    pub fn show_error(&self) {
        self.spinner.stop();
        self.spinner.set_visible(false);
        self.picture.set_visible(false);
        self.error.set_visible(true);
    }

    fn finish_loading(&self) {
        self.spinner.stop();
        self.spinner.set_visible(false);
        self.error.set_visible(false);
        self.picture.set_visible(true);
    }

    fn show_local(&self, path: &PathBuf) {
        match gdk::Texture::from_filename(path) {
            Ok(texture) => {
                self.picture.set_paintable(Some(&texture));
                self.finish_loading();
            }
            Err(_) => self.show_error(),
        }
    }

    /// После скачивания: локальный файл + зелёная галочка.
    pub fn mark_downloaded(&self, path: PathBuf) {
        self.wallpaper.borrow_mut().local_path = Some(path.clone());
        self.badge.set_visible(true);
        self.show_local(&path);
    }
}
```

### 5.7. `crates/ui-gtk/src/window.rs` — главное окно

```rust
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use tokio::runtime::Handle;

use wallhaven_core::api::{WallhavenClient, RATIO_OPTIONS, RESOLUTION_OPTIONS, SORT_LABELS};
use wallhaven_core::config::{load_settings, save_settings, Settings};
use wallhaven_core::download::{downloaded_wallpapers, scan_downloaded};
use wallhaven_core::models::Wallpaper;

use crate::bridge::{Backend, UiMsg};
use crate::preview::PreviewWindow;
use crate::settings_dialog::SettingsDialog;
use crate::widgets::card::WallpaperCard;
use crate::widgets::segmented::Segmented;

pub struct MainWindow {
    window: adw::ApplicationWindow,
}

struct State {
    window: adw::ApplicationWindow,
    settings: Settings,
    backend: Backend,
    rx: Receiver<UiMsg>,
    search_entry: gtk::SearchEntry,
    downloaded_toggle: gtk::ToggleButton,
    flow: gtk::FlowBox,
    spinner: adw::Spinner,
    status: gtk::Label,
    info: gtk::Revealer,
    info_label: gtk::Label,
    info_generation: u64,
    cat: Segmented,
    purity: Segmented,
    resolution_dd: gtk::DropDown,
    ratio_dd: gtk::DropDown,
    sort_dd: gtk::DropDown,
    cards: HashMap<String, WallpaperCard>,
    items: HashMap<String, Wallpaper>,
    downloaded: HashMap<String, PathBuf>,
    preview: Option<Rc<PreviewWindow>>,
    token: u64,
    page: u32,
    has_more: bool,
    loading: bool,
    downloaded_mode: bool,
}

impl MainWindow {
    pub fn new(app: &adw::Application, handle: Handle, client: Arc<WallhavenClient>) -> Self {
        let settings = load_settings();
        let (tx, rx) = mpsc::channel::<UiMsg>();
        let backend = Backend::new(handle, client, tx);

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Wallhaven Viewer")
            .default_width(1200)
            .default_height(850)
            .build();

        // --- Шапка: обновить, поиск, «Скачанные», меню ---
        let header = adw::HeaderBar::new();

        let refresh_btn = gtk::Button::from_icon_name("view-refresh-symbolic");
        refresh_btn.set_tooltip_text(Some("Обновить поиск"));
        header.pack_start(&refresh_btn);

        let search_entry = gtk::SearchEntry::new();
        search_entry.set_placeholder_text(Some("Поиск (оставьте пустым для топа)..."));
        search_entry.set_text(&settings.last_query);
        search_entry.set_hexpand(true);
        header.set_title_widget(Some(&search_entry));

        let downloaded_toggle = gtk::ToggleButton::new();
        downloaded_toggle.set_tooltip_text(Some("Скачанные"));
        let dl_content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        dl_content.append(&gtk::Image::from_icon_name("folder-download-symbolic"));
        dl_content.append(&gtk::Label::new(Some("Скачанные")));
        downloaded_toggle.set_child(Some(&dl_content));
        header.pack_end(&downloaded_toggle);

        let menu = gio::Menu::new();
        menu.append(Some("Настройки"), Some("win.settings"));
        menu.append(Some("О программе"), Some("win.about"));
        let menu_button = gtk::MenuButton::new();
        menu_button.set_icon_name("open-menu-symbolic");
        menu_button.set_menu_model(Some(&menu));
        menu_button.set_tooltip_text(Some("Меню"));
        header.pack_end(&menu_button);

        // --- Панель фильтров ---
        let filters = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        filters.set_margin_top(8);
        filters.set_margin_bottom(8);
        filters.set_margin_start(10);
        filters.set_margin_end(10);

        // Категории независимы (биты categories: general, anime, people).
        let cat = Segmented::new(
            &["General", "Anime", "People"],
            &[settings.cat_general, settings.cat_anime, settings.cat_people],
        );
        // Purity: SFW / Sketchy / NSFW; без API-ключа Sketchy и NSFW запрещены.
        let purity = Segmented::new(
            &["SFW", "Sketchy", "NSFW"],
            &[settings.purity_sfw, settings.purity_sketchy, settings.purity_nsfw],
        );

        let res_labels: Vec<&str> = RESOLUTION_OPTIONS.iter().map(|(l, _)| *l).collect();
        let ratio_labels: Vec<&str> = RATIO_OPTIONS.iter().map(|(l, _)| *l).collect();

        let resolution_dd = gtk::DropDown::from_strings(&res_labels);
        resolution_dd.set_selected(settings.resolution_index.min(res_labels.len() - 1) as u32);
        let ratio_dd = gtk::DropDown::from_strings(&ratio_labels);
        ratio_dd.set_selected(settings.ratio_index.min(ratio_labels.len() - 1) as u32);
        let sort_dd = gtk::DropDown::from_strings(&SORT_LABELS);
        sort_dd.set_selected(settings.sort_index.min(SORT_LABELS.len() - 1) as u32);

        filters.append(&cat.widget);
        filters.append(&purity.widget);
        filters.append(&gtk::Label::new(Some("Разрешение:")));
        filters.append(&resolution_dd);
        filters.append(&gtk::Label::new(Some("Соотношение:")));
        filters.append(&ratio_dd);
        filters.append(&gtk::Label::new(Some("Сортировка:")));
        filters.append(&sort_dd);

        // --- Сетка карточек ---
        let flow = gtk::FlowBox::new();
        flow.set_selection_mode(gtk::SelectionMode::None);
        flow.set_homogeneous(true);
        flow.set_column_spacing(10);
        flow.set_row_spacing(10);
        flow.set_valign(gtk::Align::Start);
        flow.set_margin_top(10);
        flow.set_margin_bottom(10);
        flow.set_margin_start(10);
        flow.set_margin_end(10);
        let cols = settings.columns_clamped() as u32;
        flow.set_min_children_per_line(cols);
        flow.set_max_children_per_line(cols);

        let scrolled = gtk::ScrolledWindow::new();
        scrolled.set_vexpand(true);
        scrolled.set_hexpand(true);
        scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scrolled.set_child(Some(&flow));

        let spinner = adw::Spinner::new();
        spinner.set_size_request(24, 24);
        spinner.set_halign(gtk::Align::Center);
        spinner.set_visible(false);

        let status = gtk::Label::new(None);
        status.add_css_class("dim-label");
        status.set_halign(gtk::Align::Center);

        // Аналог GtkInfoBar: показывается 5 секунд или до нажатия «Закрыть».
        let info_label = gtk::Label::new(None);
        info_label.set_hexpand(true);
        info_label.set_xalign(0.0);
        let info_close = gtk::Button::with_label("Закрыть");
        info_close.add_css_class("flat");
        let info_content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        info_content.add_css_class("info-bar");
        info_content.append(&info_label);
        info_content.append(&info_close);
        let info = gtk::Revealer::new();
        info.set_child(Some(&info_content));
        info.set_reveal_child(false);
        info.set_transition_type(gtk::RevealerTransitionType::SlideUp);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&header);
        root.append(&filters);
        root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        root.append(&scrolled);
        root.append(&spinner);
        root.append(&status);
        root.append(&info);
        window.set_content(Some(&root));

        let downloaded = scan_downloaded(&settings);

        let state = Rc::new(RefCell::new(State {
            window: window.clone(),
            settings,
            backend,
            rx,
            search_entry: search_entry.clone(),
            downloaded_toggle: downloaded_toggle.clone(),
            flow: flow.clone(),
            spinner,
            status,
            info,
            info_label,
            info_generation: 0,
            cat: cat.clone(),
            purity: purity.clone(),
            resolution_dd: resolution_dd.clone(),
            ratio_dd: ratio_dd.clone(),
            sort_dd: sort_dd.clone(),
            cards: HashMap::new(),
            items: HashMap::new(),
            downloaded,
            preview: None,
            token: 0,
            page: 0,
            has_more: true,
            loading: false,
            downloaded_mode: false,
        }));

        // --- Сигналы ---

        // Поиск по Enter и по кнопке «Обновить».
        {
            let st = Rc::clone(&state);
            refresh_btn.connect_clicked(move |_| do_search(&st, true));
        }
        {
            let st = Rc::clone(&state);
            search_entry.connect_activate(move |_| do_search(&st, true));
        }

        // Вкладка «Скачанные».
        {
            let st = Rc::clone(&state);
            downloaded_toggle.connect_toggled(move |btn| {
                if btn.is_active() {
                    enter_downloaded_mode(&st);
                } else {
                    leave_downloaded_mode(&st);
                }
            });
        }

        // Категории.
        {
            let st = Rc::clone(&state);
            let cat_ui = cat.clone();
            cat.connect_changed(move |_, _| {
                let Ok(mut s) = st.try_borrow_mut() else {
                    return;
                };
                s.settings.cat_general = cat_ui.is_active(0);
                s.settings.cat_anime = cat_ui.is_active(1);
                s.settings.cat_people = cat_ui.is_active(2);
                drop(s);
                do_search(&st, true);
            });
        }

        // Purity с проверкой API-ключа (сообщения как в оригинале).
        {
            let st = Rc::clone(&state);
            let purity_ui = purity.clone();
            purity.connect_changed(move |i, on| {
                let has_key = st.borrow().settings.has_api_key();
                if on && i > 0 && !has_key {
                    let msg = if i == 1 {
                        "Для Sketchy-контента нужен API-ключ (Настройки)"
                    } else {
                        "Для NSFW-контента нужен API-ключ (Настройки)"
                    };
                    // Возвращаем переключатель; это вызовет toggled(false) и один поиск.
                    purity_ui.set_active(i, false);
                    show_info(&st, msg);
                    return;
                }
                {
                    let mut s = st.borrow_mut();
                    s.settings.purity_sfw = purity_ui.is_active(0);
                    s.settings.purity_sketchy = purity_ui.is_active(1);
                    s.settings.purity_nsfw = purity_ui.is_active(2);
                }
                do_search(&st, true);
            });
        }

        // Выпадающие списки.
        {
            let st = Rc::clone(&state);
            resolution_dd.connect_selected_notify(move |dd| {
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.settings.resolution_index = dd.selected() as usize;
                }
                do_search(&st, true);
            });
        }
        {
            let st = Rc::clone(&state);
            ratio_dd.connect_selected_notify(move |dd| {
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.settings.ratio_index = dd.selected() as usize;
                }
                do_search(&st, true);
            });
        }
        {
            let st = Rc::clone(&state);
            sort_dd.connect_selected_notify(move |dd| {
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.settings.sort_index = dd.selected() as usize;
                }
                do_search(&st, true);
            });
        }

        // Клик по карточке — окно предпросмотра.
        {
            let st = Rc::clone(&state);
            flow.connect_child_activated(move |_, child| {
                let id = child.widget_name().to_string();
                open_preview(&st, &id);
            });
        }

        // Бесконечный скролл: догрузка за 600 px до конца.
        {
            let st = Rc::clone(&state);
            let vadj = scrolled.vadjustment();
            vadj.connect_value_changed(move |adj| {
                let remaining = adj.upper() - adj.value() - adj.page_size();
                if remaining >= 600.0 {
                    return;
                }
                let should_load = match st.try_borrow() {
                    Ok(s) => {
                        !s.loading && s.has_more && !s.downloaded_mode && !s.items.is_empty()
                    }
                    Err(_) => false,
                };
                if should_load {
                    do_search(&st, false);
                }
            });
        }

        // Закрытие info-bar.
        {
            let st = Rc::clone(&state);
            info_close.connect_clicked(move |_| {
                if let Ok(s) = st.try_borrow() {
                    s.info.set_reveal_child(false);
                }
            });
        }

        // Действия меню.
        {
            let st = Rc::clone(&state);
            let action = gio::SimpleAction::new("settings", None);
            action.connect_activate(move |_, _| open_settings(&st));
            window.add_action(&action);
        }
        {
            let st = Rc::clone(&state);
            let action = gio::SimpleAction::new("about", None);
            action.connect_activate(move |_, _| show_about(&st));
            window.add_action(&action);
        }

        // Сохранение настроек при закрытии окна.
        {
            let st = Rc::clone(&state);
            window.connect_close_request(move |_| {
                if let Ok(s) = st.try_borrow() {
                    let _ = save_settings(&s.settings);
                }
                glib::Propagation::Proceed
            });
        }

        // Насос сообщений из tokio: раз в 16 мс забираем всё, что накопилось.
        {
            let weak = Rc::downgrade(&state);
            glib::timeout_add_local(Duration::from_millis(16), move || {
                let Some(st) = weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let messages: Vec<UiMsg> = {
                    let s = st.borrow();
                    let mut out = Vec::new();
                    while let Ok(msg) = s.rx.try_recv() {
                        out.push(msg);
                    }
                    out
                };
                for msg in messages {
                    handle_msg(&st, msg);
                }
                glib::ControlFlow::Continue
            });
        }

        // Фоновая чистка кэша и первый поиск.
        let backend = state.borrow().backend.clone();
        backend.clean_cache();
        do_search(&state, true);

        Self { window }
    }

    pub fn present(&self) {
        self.window.present();
    }
}

/// Запуск поиска. `reset` — новая выдача с 1-й страницы; иначе — следующая страница.
fn do_search(state: &Rc<RefCell<State>>, reset: bool) {
    let request = {
        let mut st = state.borrow_mut();
        if st.downloaded_mode {
            return;
        }
        if !reset && (st.loading || !st.has_more || st.items.is_empty()) {
            return;
        }
        if reset {
            st.token += 1; // все ответы старых запросов станут неактуальными
            st.page = 1;
            st.has_more = true;
            st.flow.remove_all();
            st.cards.clear();
            st.items.clear();
            st.status.set_text("");
            let text = st.search_entry.text().to_string();
            st.settings.last_query = text;
            let _ = save_settings(&st.settings);
        } else {
            st.page += 1;
        }
        st.loading = true;
        st.spinner.start();
        st.spinner.set_visible(true);
        (
            st.backend.clone(),
            st.settings.clone(),
            st.search_entry.text().to_string(),
            st.page,
            reset,
            st.token,
        )
    };
    let (backend, settings, text, page, reset, token) = request;
    backend.search(&settings, text, page, reset, token);
}

fn enter_downloaded_mode(state: &Rc<RefCell<State>>) {
    let mut st = state.borrow_mut();
    st.downloaded_mode = true;
    st.search_entry.set_sensitive(false);
    st.token += 1;
    st.loading = false;
    st.spinner.stop();
    st.spinner.set_visible(false);
    st.flow.remove_all();
    st.cards.clear();
    st.items.clear();

    st.downloaded = scan_downloaded(&st.settings);
    let list = downloaded_wallpapers(&st.settings);
    for wallpaper in list {
        let card = WallpaperCard::new(wallpaper.clone());
        st.flow.append(&card.root);
        st.cards.insert(wallpaper.id.clone(), card);
        st.items.insert(wallpaper.id.clone(), wallpaper);
    }
    if st.items.is_empty() {
        st.status.set_text("Нет результатов");
    } else {
        st.status.set_text("");
    }
}

fn leave_downloaded_mode(state: &Rc<RefCell<State>>) {
    {
        let mut st = state.borrow_mut();
        st.downloaded_mode = false;
        st.search_entry.set_sensitive(true);
    }
    do_search(state, true);
}

fn handle_msg(state: &Rc<RefCell<State>>, msg: UiMsg) {
    match msg {
        UiMsg::SearchDone {
            token,
            reset: _,
            items,
            has_more,
        } => {
            let mut st = state.borrow_mut();
            if token != st.token || st.downloaded_mode {
                return; // устаревший ответ
            }
            st.loading = false;
            st.spinner.stop();
            st.spinner.set_visible(false);
            st.has_more = has_more;

            for wallpaper in items {
                let card = WallpaperCard::new(wallpaper.clone());
                let local = st.downloaded.get(&wallpaper.id).cloned();
                if let Some(path) = local {
                    card.mark_downloaded(path);
                } else if card.needs_thumb() {
                    card.mark_thumb_requested();
                    st.backend
                        .load_thumb(wallpaper.id.clone(), wallpaper.thumb_url.clone());
                }
                st.flow.append(&card.root);
                st.cards.insert(wallpaper.id.clone(), card);
                st.items.insert(wallpaper.id.clone(), wallpaper);
            }
            if st.items.is_empty() {
                st.status.set_text("Ничего не найдено");
            } else {
                st.status.set_text("");
            }
        }
        UiMsg::SearchFailed { token } => {
            let empty = {
                let mut st = state.borrow_mut();
                if token != st.token {
                    return;
                }
                st.loading = false;
                st.spinner.stop();
                st.spinner.set_visible(false);
                st.items.is_empty()
            };
            if empty {
                show_info(state, "Ошибка загрузки: проверьте подключение к интернету");
            }
        }
        UiMsg::ThumbLoaded { id, bytes } => {
            let card = state.borrow().cards.get(&id).cloned();
            if let Some(card) = card {
                card.set_thumbnail(&bytes);
            }
        }
        UiMsg::TagsLoaded { id, tags } => {
            let preview = state.borrow().preview.clone();
            if let Some(p) = preview {
                if p.wallpaper_id() == id {
                    p.set_tags(&tags);
                }
            }
        }
        UiMsg::FullLoaded { id, bytes } => {
            let preview = state.borrow().preview.clone();
            if let Some(p) = preview {
                if p.wallpaper_id() == id {
                    p.set_full_image(&bytes);
                }
            }
        }
        UiMsg::FullFailed { id } => {
            let preview = state.borrow().preview.clone();
            if let Some(p) = preview {
                if p.wallpaper_id() == id {
                    p.show_error();
                }
            }
        }
        UiMsg::Saved { wallpaper, path } => {
            let card = {
                let mut st = state.borrow_mut();
                st.downloaded.insert(wallpaper.id.clone(), path.clone());
                let card = st.cards.get(&wallpaper.id).cloned();
                if let Some(p) = st.preview.clone() {
                    if p.wallpaper_id() == wallpaper.id {
                        p.mark_saved(path.clone());
                    }
                }
                card
            };
            if let Some(card) = card {
                card.mark_downloaded(path.clone());
            }
            show_info(state, &format!("Скачано: {}", path.display()));
        }
        UiMsg::SaveFailed { error } => {
            show_info(state, &format!("Ошибка сохранения: {error}"));
        }
        UiMsg::WallpaperSet { ok } => {
            let text = if ok {
                "Установлено успешно"
            } else {
                "Не удалось установить обои: нет портала или поддерживаемого окружения"
            };
            show_info(state, text);
        }
    }
}

/// Info-bar с автозакрытием через 5 секунд (поколение защищает от старых таймеров).
fn show_info(state: &Rc<RefCell<State>>, text: &str) {
    let (info, label, generation) = {
        let mut st = state.borrow_mut();
        st.info_generation += 1;
        (
            st.info.clone(),
            st.info_label.clone(),
            st.info_generation,
        )
    };
    label.set_text(text);
    info.set_reveal_child(true);

    let state = Rc::clone(state);
    glib::timeout_add_seconds_local_once(5, move || {
        if let Ok(st) = state.try_borrow() {
            if st.info_generation == generation {
                st.info.set_reveal_child(false);
            }
        }
    });
}

fn open_preview(state: &Rc<RefCell<State>>, id: &str) {
    let (wallpaper, backend, settings, parent, existing) = {
        let st = state.borrow();
        (
            st.items.get(id).cloned(),
            st.backend.clone(),
            st.settings.clone(),
            st.window.clone(),
            st.preview.clone(),
        )
    };
    let Some(wallpaper) = wallpaper else {
        return;
    };
    if let Some(preview) = existing {
        preview.present();
        return;
    }

    // Клик по тегу: подставляем тег в поиск и выходим из режима «Скачанные».
    let state_for_tag = Rc::clone(state);
    let on_tag = Rc::new(move |tag: String| {
        let (entry, toggle, in_downloaded) = {
            let st = state_for_tag.borrow();
            (
                st.search_entry.clone(),
                st.downloaded_toggle.clone(),
                st.downloaded_mode,
            )
        };
        entry.set_text(&tag);
        if in_downloaded {
            // toggled(false) → leave_downloaded_mode() → do_search(true) с новым текстом
            toggle.set_active(false);
        } else {
            do_search(&state_for_tag, true);
        }
    });

    let preview = Rc::new(PreviewWindow::new(
        &parent, &wallpaper, &settings, backend.clone(), on_tag,
    ));
    if wallpaper.local_path.is_none() {
        backend.load_full(wallpaper.id.clone(), wallpaper.full_url.clone());
    }
    backend.load_tags(wallpaper.id.clone());

    {
        let weak_state = Rc::downgrade(state);
        let weak_preview = Rc::downgrade(&preview);
        preview.connect_closed(move || {
            if let (Some(st), Some(p)) = (weak_state.upgrade(), weak_preview.upgrade()) {
                if let Ok(mut s) = st.try_borrow_mut() {
                    if s.preview
                        .as_ref()
                        .is_some_and(|cur| cur.wallpaper_id() == p.wallpaper_id())
                    {
                        s.preview = None;
                    }
                }
            }
        });
    }

    state.borrow_mut().preview = Some(Rc::clone(&preview));
    preview.present();
}

fn open_settings(state: &Rc<RefCell<State>>) {
    let (settings, parent) = {
        let st = state.borrow();
        (st.settings.clone(), st.window.clone())
    };
    let st2 = Rc::clone(state);
    SettingsDialog::present(&parent, &settings, move |new_settings| {
        let _ = save_settings(&new_settings);
        {
            let mut st = st2.borrow_mut();
            st.settings = new_settings;
            let cols = st.settings.columns_clamped() as u32;
            st.flow.set_min_children_per_line(cols);
            st.flow.set_max_children_per_line(cols);
        }
        do_search(&st2, true);
    });
}

fn show_about(state: &Rc<RefCell<State>>) {
    let parent = state.borrow().window.clone();
    let about = adw::AboutWindow::builder()
        .transient_for(&parent)
        .application_name("Wallhaven Viewer")
        .application_icon("cc.wallhaven.Viewer")
        .version("5.0.0")
        .comments("Просмотр и скачивание обоев с wallhaven.cc")
        .copyright("© 2026 Wallhaven Viewer")
        .build();
    about.present();
}
```

### 5.8. `crates/ui-gtk/src/preview.rs` — окно предпросмотра

```rust
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;

use wallhaven_core::config::Settings;
use wallhaven_core::models::Wallpaper;

use crate::bridge::Backend;

/// Окно полного изображения: `AdwWindow`, картинка `ContentFit::Contain` на
/// тёмном фоне `#111`, кликабельные теги (клик запускает новый поиск),
/// кнопки «Скачать» и «Установить».
pub struct PreviewWindow {
    window: adw::Window,
    wallpaper: Rc<RefCell<Wallpaper>>,
    picture: gtk::Picture,
    spinner: gtk::Spinner,
    error: gtk::Label,
    tags_box: gtk::FlowBox,
    hint: gtk::Label,
    on_tag: Rc<dyn Fn(String)>,
}

impl PreviewWindow {
    pub fn new(
        parent: &adw::ApplicationWindow,
        wallpaper: &Wallpaper,
        settings: &Settings,
        backend: Backend,
        on_tag: Rc<dyn Fn(String)>,
    ) -> Self {
        let window = adw::Window::builder()
            .transient_for(parent)
            .title(format!("Wallhaven — {}", wallpaper.id))
            .default_width(1000)
            .default_height(700)
            .build();

        let picture = gtk::Picture::new();
        picture.add_css_class("full-image");
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.set_can_shrink(true);
        picture.set_hexpand(true);
        picture.set_vexpand(true);
        picture.set_visible(false);

        let spinner = gtk::Spinner::new();
        spinner.set_size_request(32, 32);
        spinner.set_halign(gtk::Align::Center);
        spinner.set_valign(gtk::Align::Center);

        let error = gtk::Label::new(Some("Нет превью"));
        error.set_halign(gtk::Align::Center);
        error.set_valign(gtk::Align::Center);
        error.set_visible(false);

        let area = gtk::Overlay::new();
        area.add_css_class("preview-area");
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_child(Some(&picture));
        area.add_overlay(&spinner);
        area.add_overlay(&error);

        // Кликабельные теги.
        let tags_box = gtk::FlowBox::new();
        tags_box.set_selection_mode(gtk::SelectionMode::None);
        tags_box.set_homogeneous(false);
        tags_box.set_column_spacing(6);
        tags_box.set_row_spacing(6);
        tags_box.set_margin_top(4);
        tags_box.set_margin_bottom(4);
        let tags_scroll = gtk::ScrolledWindow::new();
        tags_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        tags_scroll.set_min_content_height(36);
        tags_scroll.set_max_content_height(100);
        tags_scroll.set_child(Some(&tags_box));

        let download_btn = gtk::Button::with_label("Скачать");
        let set_btn = gtk::Button::with_label("Установить");
        set_btn.add_css_class("suggested-action");
        let hint = gtk::Label::new(None);
        hint.add_css_class("dim-label");
        hint.set_hexpand(true);
        hint.set_xalign(0.0);
        hint.set_ellipsize(glib::pango::EllipsizeMode::Middle);

        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        actions.set_margin_top(8);
        actions.set_margin_bottom(8);
        actions.set_margin_start(8);
        actions.set_margin_end(8);
        actions.append(&hint);
        actions.append(&download_btn);
        actions.append(&set_btn);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&area);
        root.append(&tags_scroll);
        root.append(&actions);
        window.set_content(Some(&root));

        let wp = Rc::new(RefCell::new(wallpaper.clone()));

        // Скачать в папку из настроек (или в Downloads/Wallhaven) под именем wallhaven-<id>.<ext>.
        {
            let backend = backend.clone();
            let settings = settings.clone();
            let wp = Rc::clone(&wp);
            download_btn.connect_clicked(move |_| {
                let w = wp.borrow().clone();
                backend.save(w, None, settings.clone());
            });
        }

        // Установить: только если есть локальный файл.
        {
            let backend = backend.clone();
            let wp = Rc::clone(&wp);
            let hint = hint.clone();
            set_btn.connect_clicked(move |_| {
                let local = wp
                    .borrow()
                    .local_path
                    .clone()
                    .filter(|p| p.is_file());
                match local {
                    Some(path) => backend.set_wallpaper(path),
                    None => hint.set_text("Нет локального файла — сначала сохраните обои"),
                }
            });
        }

        let preview = Self {
            window,
            wallpaper: wp,
            picture: picture.clone(),
            spinner: spinner.clone(),
            error: error.clone(),
            tags_box,
            hint,
            on_tag,
        };

        let local = {
            let w = preview.wallpaper.borrow();
            w.local_path.clone().filter(|p| p.is_file())
        };
        if let Some(path) = local {
            preview.show_local(&path);
        } else {
            preview.spinner.start();
        }
        preview
    }

    fn finish_loading(&self) {
        self.spinner.stop();
        self.spinner.set_visible(false);
        self.error.set_visible(false);
        self.picture.set_visible(true);
    }

    fn show_local(&self, path: &Path) {
        match gdk::Texture::from_filename(path) {
            Ok(texture) => {
                self.picture.set_paintable(Some(&texture));
                self.finish_loading();
            }
            Err(_) => self.show_error(),
        }
    }

    pub fn set_full_image(&self, bytes: &[u8]) {
        match gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes.to_vec())) {
            Ok(texture) => {
                self.picture.set_paintable(Some(&texture));
                self.finish_loading();
            }
            Err(_) => self.show_error(),
        }
    }

    pub fn show_error(&self) {
        self.spinner.stop();
        self.spinner.set_visible(false);
        self.error.set_visible(true);
    }

    /// Строит кликабельные чипы тегов. Клик передаёт тег в поиск и закрывает окно.
    pub fn set_tags(&self, tags: &[String]) {
        self.tags_box.remove_all();
        for tag in tags {
            let button = gtk::Button::with_label(tag);
            button.add_css_class("tag");
            button.add_css_class("pill");
            let on_tag = Rc::clone(&self.on_tag);
            let window = self.window.clone();
            let tag = tag.clone();
            button.connect_clicked(move |_| {
                on_tag(tag.clone());
                window.close();
            });
            let child = gtk::FlowBoxChild::new();
            child.set_child(Some(&button));
            self.tags_box.append(&child);
        }
    }

    /// После успешного скачивания обновляет локальный путь для кнопки «Установить».
    pub fn mark_saved(&self, path: PathBuf) {
        self.hint
            .set_text(&format!("Сохранено: {}", path.display()));
        self.wallpaper.borrow_mut().local_path = Some(path);
    }

    pub fn wallpaper_id(&self) -> String {
        self.wallpaper.borrow().id.clone()
    }

    pub fn present(&self) {
        self.window.present();
    }

    pub fn connect_closed<F: Fn() + 'static>(&self, f: F) {
        self.window.connect_close_request(move |_| {
            f();
            glib::Propagation::Proceed
        });
    }
}
```

### 5.9. `crates/ui-gtk/src/settings_dialog.rs` — настройки

```rust
use std::rc::Rc;

use gtk::prelude::*;
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;

use wallhaven_core::config::{normalize_path, Settings};

/// Модальное окно настроек (оригинал 400×300): API-ключ, папка загрузок,
/// число колонок 2..10 и переключатель копирования в GNOME Backgrounds.
pub struct SettingsDialog;

impl SettingsDialog {
    pub fn present<F: Fn(Settings) + 'static>(
        parent: &adw::ApplicationWindow,
        settings: &Settings,
        on_save: F,
    ) {
        let window = adw::Window::builder()
            .transient_for(parent)
            .modal(true)
            .title("Настройки")
            .default_width(460)
            .default_height(320)
            .build();

        let api_entry = gtk::Entry::new();
        api_entry.set_hexpand(true);
        api_entry.set_text(&settings.api_key);
        api_entry.set_placeholder_text(Some("API-ключ Wallhaven"));

        let path_entry = gtk::Entry::new();
        path_entry.set_hexpand(true);
        path_entry.set_text(&settings.download_path);
        path_entry.set_placeholder_text(Some("Папка загрузок (по умолчанию Downloads/Wallhaven)"));

        let columns = gtk::SpinButton::with_range(2.0, 10.0, 1.0);
        columns.set_value(settings.columns_clamped() as f64);

        let copy_switch = gtk::Switch::new();
        copy_switch.set_active(settings.copy_to_gnome_backgrounds);
        copy_switch.set_halign(gtk::Align::End);

        let grid = gtk::Grid::builder()
            .row_spacing(8)
            .column_spacing(10)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();
        grid.attach(&gtk::Label::new(Some("API-ключ:")), 0, 0, 1, 1);
        grid.attach(&api_entry, 1, 0, 1, 1);
        grid.attach(&gtk::Label::new(Some("Папка загрузок:")), 0, 1, 1, 1);
        grid.attach(&path_entry, 1, 1, 1, 1);
        grid.attach(&gtk::Label::new(Some("Колонок:")), 0, 2, 1, 1);
        grid.attach(&columns, 1, 2, 1, 1);
        grid.attach(
            &gtk::Label::new(Some("Копировать в GNOME Backgrounds:")),
            0,
            3,
            1,
            1,
        );
        grid.attach(&copy_switch, 1, 3, 1, 1);

        let cancel = gtk::Button::with_label("Отмена");
        let save = gtk::Button::with_label("Сохранить");
        save.add_css_class("suggested-action");
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.set_halign(gtk::Align::End);
        buttons.set_margin_end(16);
        buttons.set_margin_bottom(16);
        buttons.append(&cancel);
        buttons.append(&save);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&grid);
        root.append(&buttons);
        window.set_content(Some(&root));

        let on_save = Rc::new(on_save);
        let base = settings.clone();
        {
            let window = window.clone();
            let api_entry = api_entry.clone();
            let path_entry = path_entry.clone();
            let columns = columns.clone();
            let copy_switch = copy_switch.clone();
            save.connect_clicked(move |_| {
                let mut s = base.clone();
                s.set_api_key(&api_entry.text());
                s.set_download_path(&normalize_path(&path_entry.text()));
                s.columns = columns.value_as_int().clamp(2, 10) as usize;
                s.copy_to_gnome_backgrounds = copy_switch.is_active();
                on_save(s);
                window.close();
            });
        }
        {
            let window = window.clone();
            cancel.connect_clicked(move |_| window.close());
        }
        window.present();
    }
}
```

### 5.10. `crates/ui-gtk/resources/style.css`

```css
/* Breeze-палитра оригинала + акцент #3daee9.
   Именованные цвета libadwaita автоматически следуют светлой/тёмной теме.
   Для точного Breeze-цвета их можно заменить на:
   light: window #eff0f1, base #fcfcfc, text #31363b, border #c4c8cb;
   dark:  window #31363b, base #1d2023, text #eff0f1, border #54585b. */

flowboxchild.card-cell {
  padding: 0;
  background: none;
  outline: none;
}

.card {
  border-radius: 12px;
  background-color: @card_bg_color;
  min-height: 140px;
}

.card:hover {
  box-shadow: 0 0 0 1px alpha(#3daee9, 0.35);
}

.card-hover {
  background-color: rgba(0, 0, 0, 0.35);
  border-radius: 12px;
}

.card-id {
  color: #ffffff;
  font-size: 11px;
}

.card-error {
  opacity: 0.7;
}

.card-spinner {
  color: alpha(@window_fg_color, 0.6);
}

.downloaded-badge {
  background-color: #2ecc71;
  color: #ffffff;
  border-radius: 9px;
  min-width: 18px;
  min-height: 18px;
  font-size: 11px;
  font-weight: bold;
  padding: 0;
}

/* Segmented: общая рамка radius 4, разделители — правые границы чипов. */
.segmented {
  border-radius: 4px;
  border: 1px solid alpha(@borders, 0.9);
  background-color: @view_bg_color;
}

button.chip {
  min-height: 34px;
  min-width: 0;
  padding: 0 14px;
  margin: 0;
  font-size: 12px;
  border-radius: 4px;
  border: 1px solid alpha(@borders, 0.9);
  background-color: @view_bg_color;
  background-image: none;
  color: @window_fg_color;
  box-shadow: none;
  text-shadow: none;
}

button.chip:hover {
  background-color: alpha(@window_fg_color, 0.06);
}

button.chip:checked {
  background-color: #3daee9;
  color: #fcfcfc;
  border-color: #2a8cbd;
}

button.chip.flat {
  border: none;
  border-right: 1px solid alpha(@borders, 0.9);
  border-radius: 0;
  background-color: transparent;
}

button.chip.flat:hover {
  background-color: alpha(@window_fg_color, 0.06);
}

button.chip.flat:checked {
  background-color: #3daee9;
  color: #fcfcfc;
}

button.chip.flat.left-rounded {
  border-top-left-radius: 4px;
  border-bottom-left-radius: 4px;
}

button.chip.flat.right-rounded {
  border-top-right-radius: 4px;
  border-bottom-right-radius: 4px;
  border-right: none;
}

/* Кликабельные теги в предпросмотре. */
button.pill {
  border-radius: 999px;
  min-height: 28px;
  padding: 0 12px;
  font-size: 12px;
  box-shadow: none;
}

button.tag {
  background-color: alpha(#3daee9, 0.15);
  border: 1px solid alpha(#3daee9, 0.45);
}

button.tag:hover {
  background-color: alpha(#3daee9, 0.28);
}

/* Info-bar (замена устаревшего GtkInfoBar). */
.info-bar {
  margin: 8px 10px;
  padding: 8px 10px;
  border-radius: 4px;
  background-color: alpha(#3daee9, 0.18);
  border: 1px solid alpha(#3daee9, 0.45);
}

/* Полноразмерный предпросмотр. */
.preview-area {
  background-color: #111111;
  border-radius: 4px;
}

.full-image {
  background-color: #111111;
}
```

### 5.11. Замечания по UI-части и паритету

* **Потоковая модель.** В GTK-части нет ни одного `block_on`, `std::thread::sleep`
  или синхронного сетевого вызова. `Backend::*` только планирует задачу в tokio и
  сразу возвращается; результат приходит в GTK-поток через `mpsc` и таймер GLib.
* **Устаревшие ответы.** `token` увеличивается при каждом новом поиске и при
  переключении на «Скачанные»; `SearchDone`/`SearchFailed` с чужим токеном
  игнорируются. Догрузка следующей страницы (`reset = false`) не сбрасывает сетку.
* **Скачивание и галочка.** После `UiMsg::Saved` карточка получает локальный путь
  (`mark_downloaded`) и зелёную галочку `#2ecc71`; карта `downloaded` обновляется, и
  при последующих поисках уже скачанные обои сразу помечаются галочкой. Если обои
  сохранены через диалог с другим именем файла, `scan_downloaded` подхватит их при
  следующем сканировании/перезапуске (как в оригинале, id извлекается из имени).
* **Вкладка «Скачанные».** Берёт локальные файлы через `downloaded_wallpapers`,
  блокирует поле поиска (`set_sensitive(false)`) и показывает «Нет результатов» при
  пустой папке.
* **Теги.** Клик по тегу в предпросмотре подставляет тег в строку поиска, при
  необходимости выключает режим «Скачанные» и запускает новый поиск; окно
  предпросмотра закрывается.
* **Настройки.** Изменение числа колонок сразу перестраивает `FlowBox`
  (`min/max_children_per_line`); новый API-ключ вступает в силу со следующего поиска.
  `columns` ограничивается 2..10, `api_key` триммится, `download_path` нормализуется
  (`file://`, `/C:/` → `C:/`).
* **Что можно добавить при желании:** выбор папки через `GtkFileDialog` при пустом
  `download_path` (оригинал GTK так делает, Qt — использует папку по умолчанию);
  копирование в GNOME Backgrounds при `copy_to_gnome_backgrounds = true`; LRU-кэш
  текстур в памяти (сейчас кэшируются байты на диске, а `gdk::Texture` создаётся при
  каждом показе); дебаунс поиска при вводе (в оригинале поиск идёт по Enter/кнопке).

---

## 6. Пошаговый план миграции

### Этап 0. Зафиксировать контракт паритета

1. Взять `MECHANICS.md` и `mechanics.json` из ветки как спецификацию (строки,
   константы, параметры API, формат INI, sidecar, пути).
2. Записать эталонные ответы API в `crates/core/tests/fixtures/`: поиск (обычный,
   пустой, с `tags` и без, с числовыми полями-строками), `/w/{id}` (с `uploaded_by`,
   `uploader`, `user.username`, `favourites`), ошибка сети/500.
3. Составить чек-лист строк интерфейса: `Wallhaven Viewer`, `Настройки`,
   `О программе`, `Нет результатов`, `Ничего не найдено`,
   `Ошибка загрузки: проверьте подключение к интернету`,
   `Для Sketchy-контента нужен API-ключ (Настройки)`,
   `Для NSFW-контента нужен API-ключ (Настройки)`, `Установлено успешно`,
   `Не удалось установить обои: нет портала или поддерживаемого окружения`,
   `Ошибка установки обоев: …`, `Нет локального файла — сначала сохраните обои`,
   `Нет превью`, `Скачано: …`, `Ошибка сохранения: …`, `Просмотр и скачивание обоев
   с wallhaven.cc`, `Версия 5.0.0`, `© 2026 Wallhaven Viewer`.

**Критерий готовности:** чек-лист и фикстуры лежат в репозитории; по ним можно
проверять порт без запуска Python-оригинала.

### Этап 1. Workspace и ядро (`wallhaven-core`)

1. Создать workspace `crates/core` + `crates/ui-gtk` (раздел 3).
2. Перенести `config.rs` (14 ключей INI, `normalize_path`, `columns_clamped`,
   `set_api_key` с `trim`), `models.rs` (`json_int`, `Wallpaper::from_raw`,
   `RawInfo` с фолбэками `uploaded_by → uploader → user.username` и
   `favorites → favourites`).
3. Реализовать `api.rs`: `SearchQuery::params`, принудительное обнуление
   `sketchy/nsfw` без ключа, fallback сортировки `views`, таймауты 10/5/10/60 с.
4. Реализовать `cache.rs`, `download.rs`, `wallpaper.rs` по разделу 4.
5. Написать юнит-тесты (как в разделе 4) и прогнать:
   `cargo test -p wallhaven-core`, `cargo clippy -p wallhaven-core -- -D warnings`,
   `cargo check -p wallhaven-core --target x86_64-pc-windows-gnu` (если доступен
   кросс-тулчейн; иначе проверить Windows-ветку в CI на `windows-latest`).

**Критерий готовности:** тесты зелёные; `cargo tree -p wallhaven-core` не содержит
`gtk4`, `libadwaita`, `glib`; `ui-gtk` ещё не существует или пуст.

### Этап 2. Каркас GTK-приложения

1. `main.rs`: один `tokio::runtime` + `adw::Application` с `cc.wallhaven.Viewer`.
2. `app.rs`: загрузка `resources/style.css`, одно окно, повторная активация только
   показывает окно.
3. `window.rs`: `AdwApplicationWindow` 1200×850, `AdwHeaderBar` с кнопкой обновления,
   `GtkSearchEntry` (placeholder `Поиск (оставьте пустым для топа)...`), кнопкой
   «Скачанные» и меню (Настройки / О программе); панель фильтров; `AdwSpinner` и
   info-bar внизу.
4. Собрать в Flatpak/CI с GTK4 4.10+ и libadwaita 1.5+; проверить светлую и тёмную
   тему (Breeze-цвета и акцент `#3daee9`).

**Критерий готовности:** окно запускается, все элементы на местах, CSS применяется,
заглушки карточек рисуются с radius 12 и отступами 6.

### Этап 3. Асинхронный поиск, фильтры и бесконечный скролл

1. `bridge.rs`: `UiMsg`, `Backend::search`, насос сообщений на
   `glib::timeout_add_local(16 ms)`.
2. `window.rs`: `do_search` с токеном; первичный поиск; Enter и кнопка обновления;
   обработка `SearchDone`/`SearchFailed`; пустая выдача — «Ничего не найдено»,
   сетевая ошибка — info-bar «Ошибка загрузки: проверьте подключение к интернету».
3. Фильтры: `Segmented` для категорий и purity (с проверкой API-ключа и сообщениями),
   `DropDown` для разрешения/соотношения/сортировки. Любое изменение — новый поиск
   с `reset = true` и сохранением настроек.
4. Бесконечный скролл: `vadjustment::value-changed`, порог 600 px, `reset = false`,
   `has_more = !items.is_empty() && page < last_page`.

**Критерий готовности:** параметры запросов совпадают с фикстурами; при быстрой смене
запроса на экране только результаты последнего; UI не замирает на медленной сети
(проверить с искусственной задержкой 2–3 с); скролл догружает страницы без дублей.

### Этап 4. Карточки, миниатюры, кэш и вкладка «Скачанные»

1. `WallpaperCard`: `FlowBoxChild` + `Overlay`; `Picture` `ContentFit::Cover`;
   спиннер, «Нет превью», затемнение с id при наведении, зелёная галочка `✓`.
2. `Backend::load_thumb`: семафор на 8 загрузок, дисковый кэш
   `~/.cache/wallhaven_viewer_cache`, запись байтов, `ThumbLoaded` → `set_thumbnail`.
3. Кнопка «Скачанные»: `scan_downloaded` + `downloaded_wallpapers`, блокировка поля
   поиска, пустая папка — «Нет результатов». После `Saved` — `mark_downloaded` и
   обновление карты `downloaded`.
4. При старте — фоновая `cache::clean_cache(7 дней, 300 МБ)` через `spawn_blocking`.

**Критерий готовности:** повторный поиск использует кэш (нет повторных HTTP-запросов
на те же миниатюры — проверить по логам/DevTools-прокси); число одновременных
запросов миниатюр ≤ 8; недокачанный файл `.part` не появляется в «Скачанных».

### Этап 5. Предпросмотр, теги, скачивание, установка, настройки

1. `preview.rs`: окно с полноразмерным изображением на фоне `#111`, спиннер,
   «Нет превью»; кликабельные теги (`/w/{id}`), клик по тегу → новый поиск и закрытие
   окна (с выходом из режима «Скачанные»).
2. Кнопка «Скачать»: `Backend::save`; в `UiMsg::Saved` — `mark_downloaded` и
   «Скачано: <путь>»; ошибка — «Ошибка сохранения: …». Проверить имя
   `wallhaven-<id>.<ext>` и sidecar `meta/<sha256(abs_path)>.json`.
3. Кнопка «Установить»: при отсутствии локального файла — «Нет локального файла —
   сначала сохраните обои»; иначе `Backend::set_wallpaper` и сообщения «Установлено
   успешно» / «Не удалось установить обои: …» / «Ошибка установки обоев: …».
4. `settings_dialog.rs`: API-ключ, папка, колонки 2..10, `copy_to_gnome_backgrounds`;
   сохранение в `config.ini`; применение колонок к `FlowBox`.
5. Диалог «О программе» с текстами оригинала.

**Критерий готовности:** файл сохраняется в выбранную папку, sidecar валиден,
перезапуск приложения видит скачанные обои с галочкой; на KDE/GNOME/XFCE (или в
минимальном окружении с порталом) обои устанавливаются; тексты сообщений совпадают
с чек-листом.

### Этап 6. Установка обоев на разных рабочих столах и Windows

1. Проверить на Linux: GNOME (`gsettings` + `picture-uri-dark`), KDE (`plasma-apply-
   wallpaperimage`, затем `gdbus ... evaluateScript`), XFCE (`xfconf-query`), портал
   (`gdbus ... org.freedesktop.portal.Wallpaper.SetWallpaperURI`), окружение без
   портала — корректная ошибка.
2. Кросс-компиляция/CI для Windows: `SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0,
   wide, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE)`; проверить, что `windows-sys`
   тянется только под `cfg(windows)`.
3. Убедиться, что внешние команды имеют таймауты (10–15 с) и не оставляют зомби-
   процессов.

**Критерий готовности:** на каждой платформе `set_desktop_wallpaper` возвращает
корректный `bool`, а приложение не виснет при отсутствии `gdbus`/`gsettings`.

### Этап 7. Упаковка и регресс

1. Flatpak-манифест: GNOME runtime с GTK4/libadwaita, сборка workspace, доступ к
   сети, `cc.wallhaven.Viewer.desktop` и иконки; проверить запуск в sandbox (портал
   обоев и `~/.config`, `~/.cache`, `~/Downloads`).
2. CI: `cargo fmt --check`, `cargo clippy --workspace -- -D warnings`,
   `cargo test --workspace`, сборка Flatpak, сборка под Windows (для `wallhaven-core`).
3. Ручной регресс по чек-листу паритета: светлая/тёмная тема, все строки, пустой
   поиск, неверный API-ключ, 429/500, офлайн, переключение вкладок, быстрый ввод,
   1000+ карточек (память/скролл), теги, скачивание с кириллицей в пути.

**Критерий готовности:** бинарник Flatpak запускается, проходит smoke-тест и
регресс-чек-лист; `cargo test --workspace` зелёный.

### Этап 8. Переход с текущего порта и выпуск

1. Не удалять существующий `app/` (egui + `ui-gtk` на `ureq`) до полного приёмки:
   новый workspace живёт рядом в `crates/`.
2. После приёмки переключить точку входа сборки/Flatpak на `wallhaven-gtk`,
   удалить неиспользуемые зависимости (`ureq` и т. п.) из активного манифеста.
3. Обновить `README.md` и `MECHANICS.md` (если поменялись детали реализации, но не
   поведение), отметить в ветке `rust-port` релиз `5.0.0`.

### 6.1. Типичные ошибки и как их избежать

| Ошибка | Последствие | Профилактика |
|---|---|---|
| `block_on`/`ureq`/`std::thread::sleep` в GTK-колбэке | Замирание интерфейса на время сети/диска | В GTK-части только `Backend` + сообщения; запрет синхронных сетевых крейтов в `ui-gtk` (проверять `cargo tree`) |
| Вызов методов GTK из tokio-потока | Гонки, падения, случайные дедлоки | GTK-виджеты мутируются только в GTK-потоке (насос сообщений); из tokio — только `tx.send` |
| Держать `RefCell`-заём через `.await` или через вызов виджета, испускающего сигнал | Паника `already borrowed` | В async-коде нет `Rc<RefCell<State>>`; в GTK-колбэках — `try_borrow`, сообщения сначала собирать в `Vec` |
| `Rc`-циклы в замыканиях GLib-таймеров/окон | Утечка окна и состояния | В долгоживущих таймерах и `connect_closed` — `Rc::downgrade`/`Weak` |
| Нет токена запроса | Старые результаты перетирают новые при быстром вводе/смене фильтра | `token += 1` на каждый reset/переключение вкладки; проверка токена в обработчике |
| Забыть API-ключ при purity | API возвращает 401/403 или пустую выдачу | Обнуление `sketchy/nsfw` в `SearchQuery::params` (ядро) + сообщение и откат переключателя в UI |
| `ProjectDirs::from("", "", "wallhaven-viewer")` | Другой путь конфига/кэша — потеря настроек пользователя | Ручные `$XDG_CONFIG_HOME/wallhaven-viewer/config.ini` и `$XDG_CACHE_HOME/wallhaven_viewer_cache`; `directories` только для home |
| Неверный формат INI | Python-версия не читает файл | Секция `[Settings]`, ключи в snake_case, булевы `true`/`false`, запись тем же INI-форматом |
| Срез id по байтам (`&id[..2]`) | Паника на не-ASCII id | `id.chars().take(2)` |
| Соотношения `16:9` вместо `16x9` | Фильтр не работает | Таблица `RATIO_OPTIONS` в ядре, тесты |
| Индекс сортировки не совпадает с подписями | Уходит не тот `sorting` | Единый массив `SORT_LABELS`/`SORT_MODES`, default 5 (`toplist`), fallback `views` |
| Писать итоговый файл сразу | Битые файлы в «Скачанных» при обрыве | Временный `.<name>.part` + `rename` |
| Кэшировать sidecar по имени файла | Несколько файлов с одинаковым именем перезаписывают метаданные | Ключ — `sha256(absolute_path)`, как в оригинале |
| Безлимитный параллельный `load_thumb` | Сотни соединений, 429 от Wallhaven, пик памяти | `Semaphore(8)`, дисковый кэш, отмена по токену/наличию карточки |
| Спавнить новый tokio-runtime/клиент на запрос | Лишние потоки, нет пула соединений | Один runtime и один `reqwest::Client` на приложение |
| Загружать полное 4K/8K изображение в UI-потоке | Фриз при открытии предпросмотра | Байты качает tokio (`load_full`), декодирование текстуры — короткая операция в GTK-потоке; при необходимости — временный файл и `Picture::for_file` |
| Обновлять интерфейс после закрытия окна/диалога | Паника/варнинги GTK | `Weak`-ссылки, проверка `weak.upgrade()`, отключение таймеров при закрытии |
| Не сохранять `last_query`/настройки при закрытии | Потеря состояния между запусками | `save_settings` при поиске/закрытии окна, как в оригинале |

### 6.2. Порядок проверки паритета (упрощённо)

1. **Параметры API:** для 10–15 комбинаций фильтров сравнить `SearchQuery::params()`
   с ожидаемыми строками запроса.
2. **Модели:** фикстуры поиска и `/w/{id}` → `Wallpaper`/`WallpaperInfo`.
3. **Файлы:** `normalize_path`, `extract_wallpaper_id`, `resolve_local_path`,
   `thumbnail_cache_path`, `sidecar_path_for_image`.
4. **Настройки:** чтение INI, записанного Python-версией, и наоборот.
5. **Поведение UI:** сценарии из этапов 3–5 с чек-листом строк.
6. **Установка обоев:** хотя бы одно окружение на каждый способ + сценарий отказа.

---

*Документ подготовлен для ветки `rust-port`. Ядро из раздела 4 проверено `cargo test`
(16 тестов); GTK-часть требует сборки в окружении с GTK4/libadwaita (Flatpak/CI).*
