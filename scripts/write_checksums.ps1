<#
.SYNOPSIS
  Writes <asset>.sha256 for each release asset and SHA256SUMS.txt in the same folder.
.PARAMETER Dir
  Folder holding LumenFaces-setup.exe and LumenFaces-portable.zip (default: dist).
#>
param([string]$Dir = "dist")

$ErrorActionPreference = "Stop"
$out = Resolve-Path $Dir
$sums = @()
foreach ($asset in "LumenFaces-setup.exe", "LumenFaces-portable.zip") {
  $hash = (Get-FileHash (Join-Path $out $asset) -Algorithm SHA256).Hash.ToLower()
  $line = "$hash  $asset"
  # No BOM and LF endings, so `sha256sum -c` accepts the files.
  [System.IO.File]::WriteAllText((Join-Path $out "$asset.sha256"), "$line`n")
  $sums += $line
  Write-Host $line
}
[System.IO.File]::WriteAllText((Join-Path $out "SHA256SUMS.txt"), (($sums -join "`n") + "`n"))
