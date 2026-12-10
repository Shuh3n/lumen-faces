<#
.SYNOPSIS
  Puts the release assets in dist/ with their final, version-less names and checksums.

.DESCRIPTION
  Run after `corepack pnpm tauri build`. Renames the NSIS installer to
  LumenFaces-setup.exe (so .../releases/latest/download/LumenFaces-setup.exe is stable),
  builds LumenFaces-portable.zip, and writes the checksums (scripts/write_checksums.ps1).

.PARAMETER Installer
  Path to the installer Tauri produced. Default: the newest *-setup.exe in
  target/release/bundle/nsis.
.PARAMETER OutDir
  Output folder (default: dist).
#>
param([string]$Installer = "", [string]$OutDir = "dist")

$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..")
if (-not $Installer) {
  $Installer = Get-ChildItem (Join-Path $root "target/release/bundle/nsis") -Filter "*-setup.exe" |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty FullName
}
if (-not $Installer -or -not (Test-Path $Installer)) { throw "Installer not found. Run: corepack pnpm tauri build" }

New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
$out = Resolve-Path $OutDir
Copy-Item $Installer (Join-Path $out "LumenFaces-setup.exe") -Force
& (Join-Path $PSScriptRoot "package_portable.ps1") -OutDir $out

& (Join-Path $PSScriptRoot "write_checksums.ps1") -Dir $out
