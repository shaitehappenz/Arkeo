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

# Replace only the version field via regex so file formatting (and single-element
# JSON arrays like "targets": ["nsis"]) are left untouched.
# UTF-8 WITHOUT BOM — Windows PowerShell's `Set-Content -Encoding utf8` writes a
# BOM, which breaks Cargo's TOML parser and some JSON loaders. Use .NET directly.
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

function Set-VersionInFile($path, $pattern, $version) {
  $text = [System.IO.File]::ReadAllText($path)
  $new = [regex]::Replace($text, $pattern, "`${1}$version`$2", 1)
  [System.IO.File]::WriteAllText($path, $new, $Utf8NoBom)
}

$jsonPat = '("version"\s*:\s*")[0-9]+\.[0-9]+\.[0-9]+(")'
Set-VersionInFile (Join-Path $root "src-tauri/tauri.conf.json") $jsonPat $Version
Set-VersionInFile (Join-Path $root "package.json") $jsonPat $Version
# Cargo.toml: the first `version = "..."` (the one under [package]).
Set-VersionInFile (Join-Path $root "src-tauri/Cargo.toml") '(?m)^(version\s*=\s*")[0-9]+\.[0-9]+\.[0-9]+(")' $Version

Write-Host "Updated version to $Version in config files." -ForegroundColor Green

# --- commit, tag, push ---
git -C $root add src-tauri/tauri.conf.json package.json src-tauri/Cargo.toml
git -C $root commit -m "release: v$Version"
git -C $root tag "v$Version"
git -C $root push origin HEAD
git -C $root push origin "v$Version"

Write-Host "Pushed tag v$Version. GitHub Actions is now building the release." -ForegroundColor Cyan
Write-Host "Watch it at: https://github.com/shaitehappenz/Arkeo/actions" -ForegroundColor Cyan
