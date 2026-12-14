#!/usr/bin/env bash
set -euo pipefail

# Build all targets that make sense for the current OS.
# - Windows host: builds Windows binary (PowerShell script)
# - Linux host: builds Linux binary + Flatpak bundle

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

case "$(uname -s)" in
  Linux)
    "$ROOT/scripts/build-linux.sh"
    "$ROOT/scripts/build-flatpak.sh"
    ;;
  MINGW*|MSYS*|CYGWIN*)
    powershell.exe -ExecutionPolicy Bypass -File "$ROOT/scripts/build-windows.ps1"
    ;;
  *)
    echo "Unsupported host OS: $(uname -s)" >&2
    echo "Use scripts/build-windows.ps1 on Windows or scripts/build-linux.sh on Linux." >&2
    exit 1
    ;;
esac