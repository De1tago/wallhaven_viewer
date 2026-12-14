param(
  [string]$Configuration = "release"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if ($Configuration -ne "release") {
  throw "Only release is supported by this script (got: $Configuration)"
}

$dist = Join-Path $root "dist\windows"
New-Item -ItemType Directory -Force -Path $dist | Out-Null

cargo build --release -p wallhaven-viewer

$exe = Join-Path $root "target\release\wallhaven-viewer.exe"
if (-not (Test-Path $exe)) { throw "Build output not found: $exe" }

Copy-Item $exe (Join-Path $dist "wallhaven-viewer.exe") -Force
Write-Host "Built: dist\windows\wallhaven-viewer.exe"
