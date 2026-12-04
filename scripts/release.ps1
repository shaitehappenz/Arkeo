<#
.SYNOPSIS
  Cut a new Arkeo release so installed copies auto-update.

.DESCRIPTION
  Bumps the version in tauri.conf.json, package.json and Cargo.toml, commits the
  bump, creates a matching git tag (vX.Y.Z), and pushes. The push triggers the
  GitHub Actions release workflow, which builds + signs the installer and
  publishes a Release. Running copies of Arkeo then update themselves.

.EXAMPLE
  ./scripts/release.ps1 0.2.0
#>
param(
  [Parameter(Mandatory = $true)]
  [ValidatePattern('^\d+\.\d+\.\d+$')]
  [string]$Version
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

Write-Host "Releasing Arkeo v$Version" -ForegroundColor Cyan

# --- tauri.conf.json ---
$confPath = Join-Path $root "src-tauri/tauri.conf.json"
$conf = Get-Content $confPath -Raw | ConvertFrom-Json
$conf.version = $Version
($conf | ConvertTo-Json -Depth 50) | Set-Content $confPath -Encoding utf8

# --- package.json ---
$pkgPath = Join-Path $root "package.json"
$pkg = Get-Content $pkgPath -Raw | ConvertFrom-Json
$pkg.version = $Version
($pkg | ConvertTo-Json -Depth 50) | Set-Content $pkgPath -Encoding utf8

# --- Cargo.toml (first version = line under [package]) ---
$cargoPath = Join-Path $root "src-tauri/Cargo.toml"
$cargo = Get-Content $cargoPath
$done = $false
$cargo = $cargo | ForEach-Object {
  if (-not $done -and $_ -match '^\s*version\s*=\s*".*"\s*$') {
    $done = $true
    "version = `"$Version`""
  } else { $_ }
}
$cargo | Set-Content $cargoPath -Encoding utf8

Write-Host "Updated version to $Version in config files." -ForegroundColor Green

# --- commit, tag, push ---
git -C $root add src-tauri/tauri.conf.json package.json src-tauri/Cargo.toml
git -C $root commit -m "release: v$Version"
git -C $root tag "v$Version"
git -C $root push origin HEAD
git -C $root push origin "v$Version"

Write-Host "Pushed tag v$Version. GitHub Actions is now building the release." -ForegroundColor Cyan
Write-Host "Watch it at: https://github.com/shaitehappenz/Arkeo/actions" -ForegroundColor Cyan
