@echo off
setlocal enabledelayedexpansion

echo ============================================================
echo   NetWatch Pro - Step 1: Build Application EXE
echo   (Run build_installer.bat afterwards to make the setup EXE)
echo ============================================================
echo.

:: ── Check Python ──────────────────────────────────────────────────────────
python --version >nul 2>&1
if errorlevel 1 (
    echo [ERROR] Python not found on PATH.
    echo         Install Python 3.10+ from https://python.org
    pause & exit /b 1
)
for /f "tokens=2 delims= " %%v in ('python --version 2^>^&1') do set PYVER=%%v
echo [OK] Python %PYVER%

:: ── Install / upgrade PyInstaller and dependencies ────────────────────────
echo.
echo Installing build dependencies...
pip install pyinstaller pystray pillow requests ping3 pywin32 --quiet
if errorlevel 1 (echo [ERROR] pip install failed. & pause & exit /b 1)
echo [OK] Dependencies ready.

:: ── Clean previous build ──────────────────────────────────────────────────
echo.
echo Cleaning previous build output...
if exist "dist\NetWatchPro.exe" del /q "dist\NetWatchPro.exe"
if exist "build" rmdir /s /q "build"

:: ── Run PyInstaller ───────────────────────────────────────────────────────
echo.
echo Building application EXE (this takes 1-3 minutes)...
echo.

pyinstaller ^
    --onefile ^
    --windowed ^
    --name "NetWatchPro" ^
    --hidden-import pystray._win32 ^
    --hidden-import PIL._tkinter_finder ^
    --hidden-import ping3 ^
    --hidden-import requests ^
    --hidden-import win32api ^
    --hidden-import win32con ^
    --hidden-import win32gui ^
    --hidden-import winsound ^
    --hidden-import winreg ^
    --hidden-import logging.handlers ^
    --collect-all pystray ^
    --collect-all PIL ^
    --distpath dist ^
    NetWatchPro.py

if errorlevel 1 (
    echo.
    echo [ERROR] PyInstaller build failed. See output above.
    pause & exit /b 1
)

if not exist "dist\NetWatchPro.exe" (
    echo [ERROR] EXE not found after build.
    pause & exit /b 1
)

for %%f in ("dist\NetWatchPro.exe") do set SIZE=%%~zf
set /a SIZEMB=!SIZE! / 1048576

:: ── Generate .ico file ─────────────────────────────────────────────────
echo.
echo Generating application icon (NetWatchPro.ico)...
python -c "import sys; sys.path.insert(0,'.'); from NetWatchPro import _make_app_ico_path; p=_make_app_ico_path(); print('  Icon:',p) if p else print('  Icon generation skipped')"
if exist "NetWatchPro.ico" (
    echo [OK] NetWatchPro.ico created
    copy /y "NetWatchPro.ico" "dist\NetWatchPro.ico" >nul
) else (
    echo [WARN] Icon generation failed - installer will use default icon
)

echo.
echo ============================================================
echo   App EXE built:  dist\NetWatchPro.exe  (~!SIZEMB! MB)
echo   Now run build_installer.bat to create the setup package.
echo ============================================================

endlocal
