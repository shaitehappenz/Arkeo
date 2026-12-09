<#
.SYNOPSIS
  One-click bulk import of all PC backup bundles into the central store.

.DESCRIPTION
  On server-arrival day: collect every PC's migration bundle (folders and/or
  .zip files) into one folder, then run this. It imports them all into a central
  store (central.db + blobs), de-duplicating documents by PDF hash. Idempotent.

  Easiest use: drag the folder of bundles onto import-all-bundles.bat.

.EXAMPLE
  ./import-all-bundles.ps1 -BundlesDir "D:\usb\bundles"
  ./import-all-bundles.ps1 -BundlesDir "D:\usb\bundles" -CentralDir "C:\Arkeo-Central"
#>
param(
  [string]$BundlesDir,
  [string]$CentralDir = (Join-Path $env:USERPROFILE "Arkeo-Central")
)

$ErrorActionPreference = "Stop"
$syncDir = Split-Path -Parent $PSScriptRoot          # ...\sync
$script  = Join-Path $syncDir "migrate_import.py"

if (-not $BundlesDir) {
  $BundlesDir = Read-Host "Folder containing the PC backup bundles (folders and/or .zip)"
}
if (-not (Test-Path $BundlesDir)) {
  Write-Host "Folder not found: $BundlesDir" -ForegroundColor Red
  Read-Host "Press Enter to close"; exit 1
}

# Locate Python.
$python = $null
foreach ($c in @("py", "python")) {
  $cmd = Get-Command $c -ErrorAction SilentlyContinue
  if ($cmd) { $python = $cmd.Source; break }
}
if (-not $python) {
  $fb = Join-Path $env:LOCALAPPDATA "Programs\Python\Python312\python.exe"
  if (Test-Path $fb) { $python = $fb }
}
if (-not $python) {
  Write-Host "Python 3 not found. Install it and re-run." -ForegroundColor Red
  Read-Host "Press Enter to close"; exit 1
}

$centralDb = Join-Path $CentralDir "central.db"
$blobDir   = Join-Path $CentralDir "blobs"
New-Item -ItemType Directory -Force -Path $CentralDir | Out-Null

Write-Host ""
Write-Host "Importing bundles from : $BundlesDir" -ForegroundColor Cyan
Write-Host "Into central store     : $CentralDir" -ForegroundColor Cyan
Write-Host ""
& $python $script --central-db $centralDb --blob-dir $blobDir --bundles-dir $BundlesDir
$code = $LASTEXITCODE

Write-Host ""
if ($code -eq 0) {
  Write-Host "Central store ready at: $CentralDir" -ForegroundColor Green
  Write-Host "Next: run the sync server against this folder (see SERVER.md), then point the clients at it."
} else {
  Write-Host "Import finished with errors (exit $code). See messages above." -ForegroundColor Yellow
}
Read-Host "Press Enter to close"
