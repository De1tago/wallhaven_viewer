# wallhaven-viewer (Rust port)

Rust/egui rewrite of [De1tago/wallhaven_viewer](https://github.com/De1tago/wallhaven_viewer) (original Python/PySide6 QML app for browsing and downloading wallpapers from wallhaven.cc).

## Build

```bash
cargo build --release -p wallhaven-viewer
```

Binary: `target/release/wallhaven-viewer` (or `target/release/wallhaven-viewer.exe` on Windows).

## Run

```bash
cargo run -p wallhaven-viewer --release
```

Options (matching the original app model):

- `--ui gtk|qt` — force UI selection.
- `--screenshot <path>` — render a screenshot and exit (used for checks).

UI auto-selection follows the original logic: Windows -> Qt-path UI; Linux + `XDG_CURRENT_DESKTOP=KDE` -> Qt-path UI; otherwise GTK. The current Rust build ships the cross-platform egui frontend as the Qt-path UI; the `ui-gtk` feature is reserved for a native GTK4 Linux frontend.

## Project layout

- `app/` — Rust crate (`wallhaven-viewer`)
  - `src/main.rs` — entrypoint, CLI/auto-select
  - `src/app.rs` — UI/state
  - `src/api.rs`, `src/models.rs`, `src/settings.rs`, `src/cache.rs`, `src/wallpaper.rs` — core logic
  - `src/theme.rs`, `src/widgets.rs`, `src/icons.rs`, `src/images.rs` — rendering
- `app/MECHANICS.md` / `app/mechanics.json` — reverse-engineered mechanics map
- `craft.json` — Craft Anything project state

## Notes

- Windows release builds disable the console window (`windows_subsystem = "windows"`).
- Settings/cache paths follow the original XDG layout (`~/.config/wallhaven-viewer/config.ini`, `~/.cache/wallhaven_viewer_cache`).
