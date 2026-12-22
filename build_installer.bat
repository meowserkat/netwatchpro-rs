@echo off
setlocal enabledelayedexpansion
cd /d "%~dp0"

echo ============================================================
echo   NetWatch Pro - Build Installer
echo ============================================================
echo.

:: ── Check dist\NetWatchPro.exe exists ─────────────────────────────────────
echo [1/6] Checking for built application EXE...
if not exist "dist\NetWatchPro.exe" (
    echo.
    echo  ERROR: dist\NetWatchPro.exe not found.
    echo  Run build.bat first, then run this script.
    echo.
    goto :fail
)
echo       FOUND: dist\NetWatchPro.exe
for %%f in ("dist\NetWatchPro.exe") do echo       Size:  %%~zf bytes

:: ── Extract version from Cargo.toml ─────────────────
echo.
echo [2/6] Reading version from Cargo.toml...

if not exist "Cargo.toml" (
    echo  ERROR: Cargo.toml not found in current folder.
    goto :fail
)
set "APP_VERSION="
for /f "usebackq tokens=1,2 delims== " %%a in ("Cargo.toml") do (
    if "%%a"=="version" if not defined APP_VERSION set "APP_VERSION=%%~b"
)

if "!APP_VERSION!"=="" (
    echo  ERROR: Could not read version from Cargo.toml.
    echo  Make sure [package] has a line like:  version = "3.0.0"
    goto :fail
)
echo       Version: !APP_VERSION!

:: ── Search for makensis.exe ───────────────────────────────────────────────
echo.
echo [3/6] Searching for NSIS (makensis.exe)...
set "MAKENSIS="

if exist "C:\Program Files (x86)\NSIS\makensis.exe" set "MAKENSIS=C:\Program Files (x86)\NSIS\makensis.exe"
if exist "C:\Program Files\NSIS\makensis.exe"       set "MAKENSIS=C:\Program Files\NSIS\makensis.exe"
if exist "C:\NSIS\makensis.exe"                     set "MAKENSIS=C:\NSIS\makensis.exe"

if "!MAKENSIS!"=="" (
    where makensis.exe >nul 2>&1
    if not errorlevel 1 (
        for /f "tokens=* delims=" %%p in ('where makensis.exe') do (
            if "!MAKENSIS!"=="" set "MAKENSIS=%%p"
        )
    )
)

if "!MAKENSIS!"=="" (
    echo.
    echo  ERROR: NSIS not found. Install from https://nsis.sourceforge.io/Download
    goto :fail
)
echo       FOUND: !MAKENSIS!

:: ── Check NSI script ─────────────────────────────────────────────────────
echo.
echo [4/6] Checking for installer script...
if not exist "NetWatchProInstaller.nsi" (
    echo  ERROR: NetWatchProInstaller.nsi not found.
    goto :fail
)
echo       FOUND: NetWatchProInstaller.nsi

:: ── Check for icon ────────────────────────────────────────────────────────
echo.
echo [5/6] Checking for icon file...
set "NSIS_FLAGS=/DAPP_VERSION=!APP_VERSION!"
if exist "assets\netwatchpro.ico" (
    echo       FOUND: assets\netwatchpro.ico - embedding in installer
    set "NSIS_FLAGS=!NSIS_FLAGS! /DHAVE_ICO"
) else (
    echo       NOT FOUND: assets\netwatchpro.ico
)

if not exist "dist" mkdir dist

:: ── Run NSIS ──────────────────────────────────────────────────────────────
echo.
echo [6/6] Building installer for version !APP_VERSION!...
echo.
if exist "dist\NetWatchProSetup.exe" del /q "dist\NetWatchProSetup.exe"
echo ---- NSIS OUTPUT START ----
"!MAKENSIS!" !NSIS_FLAGS! NetWatchProInstaller.nsi
set "NSIS_RC=!errorlevel!"
echo ---- NSIS OUTPUT END ----
echo.

if not "!NSIS_RC!"=="0" (
    echo  ERROR: NSIS compilation failed. See output above.
    goto :fail
)

if not exist "dist\NetWatchProSetup.exe" (
    echo  ERROR: dist\NetWatchProSetup.exe was not created.
    goto :fail
)

for %%f in ("dist\NetWatchProSetup.exe") do set SETUP_SIZE=%%~zf
set /a SETUP_MB=!SETUP_SIZE! / 1048576

echo ============================================================
echo   SUCCESS!
echo.
echo   Version:  !APP_VERSION!
echo   Output:   dist\NetWatchProSetup.exe  (~!SETUP_MB! MB)
echo.
echo   Installer will:
echo     * Detect any installed version and show it to the user
echo     * Ask to upgrade (different version) or reinstall (same)
echo     * Let user choose install location
echo     * Create Desktop + Start Menu shortcuts
echo     * Register in Add/Remove Programs with uninstaller
echo ============================================================
echo.
explorer dist
echo.
pause
endlocal
exit /b 0

:fail
echo.
echo ============================================================
echo   BUILD FAILED
echo ============================================================
echo.
pause
endlocal
exit /b 1
