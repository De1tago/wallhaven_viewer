param(
  [string]$Distro = "Ubuntu"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

# Runs Linux + Flatpak build inside WSL. Requires Rust/GTK/flatpak-builder deps in WSL.
$wslPath = wsl.exe -d $Distro -e bash -lc "wslpath -a '$($root -replace "\\","/")'"
if (-not $wslPath) { throw "Failed to resolve WSL path" }
$wslPath = $wslPath.Trim()

wsl.exe -d $Distro -e bash -lc "cd '$wslPath' && chmod +x scripts/build-linux.sh scripts/build-flatpak.sh scripts/build-all.sh && ./scripts/build-all.sh"
