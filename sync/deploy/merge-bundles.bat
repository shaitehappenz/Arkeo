@echo off
REM Merge PCs' bundles into one de-duplicated database.
REM Double-click, or DRAG the folder of bundles onto this file.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0merge-bundles.ps1" -BundlesDir "%~1"
