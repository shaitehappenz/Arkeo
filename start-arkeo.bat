@echo off
REM ============================================================
REM  Arkeo - one-click launcher (development mode)
REM  Double-click this file to start the app.
REM ============================================================
title Arkeo - Records ^& Budget Management (dev server)
cd /d "%~dp0"

echo.
echo   ============================================
echo     Arkeo - Records ^& Budget Management
echo     Office of the Provincial Administrator
echo   ============================================
echo.

REM --- Make sure Rust/Cargo is on PATH for this session ---
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

REM --- Check Rust is installed (needed to build the backend) ---
where cargo >nul 2>nul
if errorlevel 1 (
  echo   [ERROR] Rust/Cargo was not found.
  echo   Install Rust from https://rustup.rs then run this again.
  echo.
  pause
  exit /b 1
)

REM --- Check Node is installed ---
where node >nul 2>nul
if errorlevel 1 (
  echo   [ERROR] Node.js was not found.
  echo   Install Node.js from https://nodejs.org then run this again.
  echo.
  pause
  exit /b 1
)

REM --- Install frontend dependencies on first run ---
if not exist "node_modules" (
  echo   First run detected. Installing dependencies...
  echo   This can take a few minutes. Please wait.
  echo.
  call npm.cmd install
  if errorlevel 1 (
    echo.
    echo   [ERROR] Dependency install failed. See messages above.
    pause
    exit /b 1
  )
)

echo   Starting Arkeo... the app window will open shortly.
echo   (The first launch compiles the backend and may take a minute.)
echo.
echo   Keep this window open while using Arkeo.
echo   Close it or press Ctrl+C to stop the app.
echo.

call npm.cmd run tauri dev

echo.
echo   Arkeo has stopped.
pause
