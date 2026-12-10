<#
.SYNOPSIS
  Builds LumenFaces-portable.zip from the release build output.

.DESCRIPTION
  Run after `cargo build --release -p lumen-app` (or `corepack pnpm tauri build`) and
  after scripts/fetch_models.py. The zip holds one folder with the exe, DirectML.dll,
  the models the app loads, LICENSE and THIRD_PARTY_NOTICES.md. The app finds the models
  in the `models` folder next to the exe, exactly as in the installed layout.

.PARAMETER OutDir
  Where the zip is written (default: dist).
#>
param([string]$OutDir = "dist")

$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..")
$release = Join-Path $root "target/release"
# `mainBinaryName` in tauri.conf.json names the built exe "Lumen Faces.exe"; a plain
# `cargo build` leaves lumen-app.exe.
$exe = @((Join-Path $release "Lumen Faces.exe"), (Join-Path $release "lumen-app.exe")) |
  Where-Object { Test-Path $_ } | Select-Object -First 1
$models = @(
  "face_detection_yunet_2023mar.onnx",
  "auraface_glintr100_fp16.onnx",
  "auraface_glintr100_fp16_b8.onnx"
)

# DirectML.dll: the staged copy that the installer uses, else the one ort left next to the exe.
$directml = @((Join-Path $root "src-tauri/bundle/DirectML.dll"), (Join-Path $release "DirectML.dll")) |
  Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $exe) { throw "No release exe in $release. Build first: corepack pnpm tauri build" }
if (-not $directml) { throw "DirectML.dll not found (build lumen-engine in release mode first)" }
foreach ($m in $models) {
  if (-not (Test-Path (Join-Path $root "models/$m"))) { throw "Missing models/$m. Run: python scripts/fetch_models.py" }
}

$name = "LumenFaces-portable"
$stage = Join-Path ([System.IO.Path]::GetTempPath()) ("lumen-portable-" + [guid]::NewGuid().ToString("N"))
$pack = Join-Path $stage $name
New-Item -ItemType Directory -Path (Join-Path $pack "models") -Force | Out-Null
try {
  Copy-Item $exe (Join-Path $pack "Lumen Faces.exe")
  Copy-Item $directml (Join-Path $pack "DirectML.dll")
  foreach ($m in $models) { Copy-Item (Join-Path $root "models/$m") (Join-Path $pack "models/$m") }
  Copy-Item (Join-Path $root "LICENSE") $pack
  Copy-Item (Join-Path $root "THIRD_PARTY_NOTICES.md") $pack
  Set-Content -Path (Join-Path $pack "README.txt") -Encoding ascii -Value @(
    "Lumen Faces (portable)",
    "",
    "Unzip this folder anywhere (not inside a protected folder such as Program Files)",
    "and double-click 'Lumen Faces.exe'. Keep the 'models' folder and DirectML.dll next to it.",
    "Windows 10/11 64-bit with the Microsoft WebView2 runtime (included in Windows 11).",
    "Your projects and photos are never touched when you delete this folder."
  )

  New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
  $zip = Join-Path (Resolve-Path $OutDir) "$name.zip"
  if (Test-Path $zip) { Remove-Item $zip }
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  [System.IO.Compression.ZipFile]::CreateFromDirectory($pack, $zip, [System.IO.Compression.CompressionLevel]::Optimal, $true)
  $size = [math]::Round((Get-Item $zip).Length / 1MB, 1)
  Write-Host "Wrote $zip ($size MB)"
} finally {
  Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
}
