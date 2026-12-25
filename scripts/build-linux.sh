#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

DIST="$ROOT/dist/linux"
mkdir -p "$DIST"

echo "==> Building Linux binary (release, GTK4 UI)"
if ! command -v cargo >/dev/null 2>&1; then
  echo "cargo not found. Install Rust: https://rustup.rs" >&2
  exit 1
fi

if ! pkg-config --exists gtk4; then
  echo "gtk4 development files not found." >&2
  echo "Install them first, e.g.:" >&2
  echo "  Debian/Ubuntu: sudo apt-get install -y build-essential pkg-config libgtk-4-dev" >&2
  echo "  Fedora:        sudo dnf install gcc pkg-config gtk4-devel" >&2
  echo "  Arch:          sudo pacman -S base-devel pkgconf gtk4" >&2
  exit 1
fi

if ! pkg-config --exists libadwaita-1; then
  echo "libadwaita development files not found." >&2
  echo "Install them first, e.g.:" >&2
  echo "  Debian/Ubuntu: sudo apt-get install -y libadwaita-1-dev" >&2
  echo "  Fedora:        sudo dnf install libadwaita-devel" >&2
  echo "  Arch:          sudo pacman -S libadwaita" >&2
  exit 1
fi

CARGO_TARGET_DIR_VALUE="${CARGO_TARGET_DIR:-$ROOT/target}"
CARGO_TARGET_DIR="$CARGO_TARGET_DIR_VALUE" cargo build --release -p wallhaven-viewer --features ui-gtk

BIN="$CARGO_TARGET_DIR_VALUE/release/wallhaven-viewer"
if [[ ! -f "$BIN" ]]; then
  echo "Build output not found: $BIN" >&2
  exit 1
fi

install -m755 "$BIN" "$DIST/wallhaven-viewer"
echo "Built: dist/linux/wallhaven-viewer"