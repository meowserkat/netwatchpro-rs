@echo off
setlocal enabledelayedexpansion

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

:: ── Extract version from NetWatchPro.py via helper script ─────────────────
echo.
echo [2/6] Reading version from NetWatchPro.py...

if not exist "NetWatchPro.py" (
    echo  ERROR: NetWatchPro.py not found in current folder.
    goto :fail
)
if not exist "get_version.py" (
    echo  ERROR: get_version.py not found in current folder.
    goto :fail
)

for /f "tokens=* delims=" %%v in ('python get_version.py') do set "APP_VERSION=%%v"

if "!APP_VERSION!"=="" (
    echo  ERROR: Could not read VERSION from NetWatchPro.py.
    echo  Make sure it contains a line like:  VERSION = "2.6.0"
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
if exist "NetWatchPro.ico" (
    echo       FOUND: NetWatchPro.ico - embedding in installer
    set "NSIS_FLAGS=!NSIS_FLAGS! /DHAVE_ICO"
) else (
    echo       NOT FOUND: NetWatchPro.ico - run build.bat first to generate it
)

if not exist "dist" mkdir dist

:: ── Run NSIS ──────────────────────────────────────────────────────────────
echo.
echo [6/6] Building installer for version !APP_VERSION!...
echo.
echo ---- NSIS OUTPUT START ----
"!MAKENSIS!" !NSIS_FLAGS! NetWatchProInstaller.nsi
echo ---- NSIS OUTPUT END ----
echo.

if errorlevel 1 (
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
goto :end

:fail
echo.
echo ============================================================
echo   BUILD FAILED
echo ============================================================

:end
echo.
pause
endlocal
