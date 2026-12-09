<#
.SYNOPSIS
  Merge multiple PCs' backup bundles into ONE de-duplicated Arkeo database.

.DESCRIPTION
  Collect each PC's migration bundle (folders and/or .zip) into one folder, then
  run this. It merges them into a single clean bundle with duplicates removed
  (documents by PDF hash, users by username, offices by name), and prints a
  report of what was kept vs skipped. The result works standalone (restore it
  into a PC) and is also ready to import into the server later.

  Easiest use: drag the folder of bundles onto merge-bundles.bat.

.EXAMPLE
  ./merge-bundles.ps1 -BundlesDir "D:\usb\bundles"
#>
param(
  [string]$BundlesDir,
  [string]$OutDir = (Join-Path $env:USERPROFILE "Arkeo-Merged")
)

$ErrorActionPreference = "Stop"
$syncDir = Split-Path -Parent $PSScriptRoot
$script  = Join-Path $syncDir "merge_bundles.py"

if (-not $BundlesDir) {
  $BundlesDir = Read-Host "Folder containing the PC backup bundles (folders and/or .zip)"
}
if (-not (Test-Path $BundlesDir)) {
  Write-Host "Folder not found: $BundlesDir" -ForegroundColor Red
  Read-Host "Press Enter to close"; exit 1
}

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

if (Test-Path $OutDir) {
  $ans = Read-Host "Output folder '$OutDir' exists. Overwrite? (y/N)"
  if ($ans -ne "y") { Write-Host "Cancelled."; Read-Host "Press Enter to close"; exit 1 }
  Remove-Item -Recurse -Force $OutDir
}

Write-Host "`nMerging bundles from : $BundlesDir" -ForegroundColor Cyan
Write-Host "Into merged bundle   : $OutDir`n" -ForegroundColor Cyan
& $python $script --out $OutDir --bundles-dir $BundlesDir
$code = $LASTEXITCODE
Write-Host ""
if ($code -eq 0) {
  Write-Host "Merged bundle ready: $OutDir" -ForegroundColor Green
  Write-Host "Use it now: restore a PC from it (Settings -> Backup & migration), or import into the server later."
} else {
  Write-Host "Merge finished with errors (exit $code)." -ForegroundColor Yellow
}
Read-Host "Press Enter to close"
