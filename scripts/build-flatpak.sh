#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

DIST="$ROOT/dist/flatpak"
mkdir -p "$DIST"

echo "==> Building Flatpak (offline, vendored crates)"
if ! command -v flatpak-builder >/dev/null 2>&1; then
  echo "flatpak-builder not found." >&2
  echo "Install it first, e.g.:" >&2
  echo "  Debian/Ubuntu: sudo apt-get install -y flatpak-builder" >&2
  echo "  Fedora:        sudo dnf install flatpak-builder" >&2
  echo "  Arch:          sudo pacman -S flatpak-builder" >&2
  exit 1
fi

if ! command -v flatpak >/dev/null 2>&1; then
  echo "flatpak not found." >&2
  exit 1
fi

#flatpak --user remote-add --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
if ! flatpak info org.gnome.Platform//50 >/dev/null 2>&1 \
  || ! flatpak info org.gnome.Sdk//50 >/dev/null 2>&1 \
  || ! flatpak info org.freedesktop.Sdk.Extension.rust-stable//25.08 >/dev/null 2>&1; then
  flatpak --user install -y flathub \
    org.gnome.Platform//50 \
    org.gnome.Sdk//50 \
    org.freedesktop.Sdk.Extension.rust-stable//25.08
fi

flatpak-builder --force-clean --disable-rofiles-fuse --user --install build-dir ./flatpak/cc.wallhaven.Viewer.yml
flatpak build-bundle "$HOME/.local/share/flatpak/repo" "$DIST/wallhaven-viewer.flatpak" cc.wallhaven.Viewer

echo "Built: dist/flatpak/wallhaven-viewer.flatpak"