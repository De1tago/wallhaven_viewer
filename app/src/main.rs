// Wallhaven Desktop Viewer — rewritten in Rust (eframe/egui).
//
// Clean-room rebuild of the original PySide6/QML app's Qt frontend.
// Feature parity reconstructed from the original sources + bytecode
// (see MECHANICS.md / mechanics.json). No code copied from original.
//
// Code is split into focused modules (see src/*.rs):
//   api, models, settings, cache, wallpaper, images, theme, widgets,
//   events, app, layout — not one literal file.

// Release GUI build: don't allocate a console window on Windows.
// (Debug builds keep the console for logs.)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod api;
mod cache;
mod events;
mod icons;
mod images;
mod layout;
mod models;
mod settings;
mod theme;
mod wallpaper;
mod widgets;

use std::path::PathBuf;

use app::WallhavenApp;
use layout::{DEFAULT_WINDOW_H, DEFAULT_WINDOW_W};

#[derive(Default)]
struct Args {
    ui: Option<String>,
    screenshot: Option<PathBuf>,
}

fn parse_args() -> Args {
    let mut out = Args::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--screenshot" {
            out.screenshot = args.next().map(PathBuf::from);
        } else if let Some(rest) = a.strip_prefix("--screenshot=") {
            out.screenshot = Some(PathBuf::from(rest));
        } else if a == "--ui" {
            out.ui = args.next();
        } else if let Some(rest) = a.strip_prefix("--ui=") {
            out.ui = Some(rest.to_string());
        } else if a == "-h" || a == "--help" {
            println!("Wallhaven Desktop Viewer");
            println!();
            println!("Options:");
            println!("  --ui gtk|qt        Принудительно выбрать интерфейс (gtk/qt).");
            println!("  --screenshot PATH  Сохранить скриншот окна и выйти.");
            std::process::exit(0);
        }
        // unknown args ignored (like original passes UI args through)
    }
    out
}

/// Original `choose_ui()`:
/// 1) explicit --ui; 2) Windows -> qt; 3) KDE Plasma -> qt; 4) otherwise -> gtk.
fn choose_ui(ui_flag: Option<&str>) -> &'static str {
    if let Some(flag) = ui_flag {
        return match flag {
            "gtk" => "gtk",
            "qt" => "qt",
            _ => "qt",
        };
    }
    if cfg!(target_os = "windows") {
        return "qt";
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_uppercase();
    if desktop.contains("KDE") {
        return "qt";
    }
    "gtk"
}

fn run_egui(screenshot: Option<PathBuf>) -> eframe::Result<()> {
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Wallhaven Viewer")
        .with_inner_size([DEFAULT_WINDOW_W, DEFAULT_WINDOW_H])
        .with_app_id("cc.wallhaven.Viewer");

    if screenshot.is_some() {
        // open without taking focus; keep drawing while not focused
        viewport = viewport.with_active(false); // ViewportBuilder::with_active(false)
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom); // Windows: behind other windows
        }
    }

    let mut native_options = eframe::NativeOptions { viewport, ..Default::default() };

    if screenshot.is_some() {
        // macOS: don't activate ignoring other apps
        #[cfg(target_os = "macos")]
        {
            native_options.event_loop_builder = Some(Box::new(|builder| {
                builder.with_activate_ignoring_other_apps(false);
            }));
        }
        let _ = &mut native_options;
    }

    let shot = screenshot.clone();
    eframe::run_native(
        "Wallhaven Viewer",
        native_options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            ctx.request_repaint();
            Ok(Box::new(WallhavenApp::new(shot.clone())))
        }),
    )
}

#[cfg(all(target_os = "linux", feature = "ui-gtk"))]
fn run_gtk(_screenshot: Option<PathBuf>) -> Result<(), String> {
    // Native GTK4 frontend is intentionally feature-gated. The shared core logic
    // (api/models/settings/cache/wallpaper) is reusable; a GTK UI can be added
    // here without changing the original-style --ui selection model.
    Err("GTK frontend not implemented yet (ui-gtk feature is reserved)".to_string())
}

#[cfg(not(all(target_os = "linux", feature = "ui-gtk")))]
fn run_gtk(_screenshot: Option<PathBuf>) -> Result<(), String> {
    Err("GTK frontend not available in this build (build on Linux with --features ui-gtk)".to_string())
}

fn main() -> eframe::Result<()> {
    let args = parse_args();
    let forced = args.ui.clone();
    let ui_type = choose_ui(forced.as_deref());

    let order: Vec<&str> = if forced.is_some() {
        vec![ui_type]
    } else if ui_type == "gtk" {
        vec!["gtk", "qt"]
    } else {
        vec!["qt", "gtk"]
    };

    for attempt in order {
        match attempt {
            "gtk" => match run_gtk(args.screenshot.clone()) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    eprintln!("[Warning] Не удалось запустить gtk-интерфейс ({e}), пробуем следующий...");
                }
            },
            _ => return run_egui(args.screenshot.clone()),
        }
    }

    eprintln!("Ошибка: не удалось запустить интерфейс.");
    std::process::exit(1);
}
