@echo off
REM One-click bulk import. Double-click, or DRAG the folder of bundles onto this file.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0import-all-bundles.ps1" -BundlesDir "%~1"
