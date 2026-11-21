@echo off
setlocal enabledelayedexpansion

echo ============================================================
echo   NetWatch Pro - Installer
echo ============================================================
echo.

:: ── Check Python ──────────────────────────────────────────────────────────
python --version >nul 2>&1
if errorlevel 1 (
    echo [ERROR] Python not found on PATH.
    echo         Install Python 3.10+ from https://python.org
    echo         Check "Add Python to PATH" during install.
    pause & exit /b 1
)
for /f "tokens=2 delims= " %%v in ('python --version 2^>^&1') do set PYVER=%%v
echo [OK] Python %PYVER%

:: ── Install dependencies ──────────────────────────────────────────────────
echo.
echo Installing Python dependencies...
pip install -r requirements.txt --quiet
if errorlevel 1 (
    echo [ERROR] pip install failed. Check your internet connection.
    pause & exit /b 1
)
echo [OK] Dependencies installed.

:: ── Locate pythonw.exe (no console window launcher) ──────────────────────
for /f "tokens=*" %%p in ('python -c "import sys,pathlib; print(pathlib.Path(sys.executable).parent / 'pythonw.exe')"') do set PYTHONW=%%p
if not exist "!PYTHONW!" (
    echo [WARN] pythonw.exe not found, will use python.exe (console window will show)
    set PYTHONW=python
)
echo [OK] Silent launcher: !PYTHONW!

set "SCRIPT_DIR=%~dp0"
set "SCRIPT_DIR=%SCRIPT_DIR:~0,-1%"
set "PYW=%SCRIPT_DIR%\NetWatchPro.pyw"

:: ── Start Menu shortcut ───────────────────────────────────────────────────
echo.
echo Creating shortcuts...
set "START_MENU=%APPDATA%\Microsoft\Windows\Start Menu\Programs"
set "LNK=%START_MENU%\NetWatch Pro.lnk"
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$WS=$([Runtime.InteropServices.Marshal]::GetActiveObject('WScript.Shell') 2>$null); ^
   $WS=New-Object -ComObject WScript.Shell; ^
   $SC=$WS.CreateShortcut('%LNK%'); ^
   $SC.TargetPath='!PYTHONW!'; ^
   $SC.Arguments='\"'%PYW%\"''; ^
   $SC.WorkingDirectory='%SCRIPT_DIR%'; ^
   $SC.Description='NetWatch Pro Internet Monitor'; ^
   $SC.Save()"
if exist "%LNK%" (echo [OK] Start Menu shortcut) else (echo [WARN] Start Menu shortcut failed ^(non-critical^))

set "DESK=%USERPROFILE%\Desktop\NetWatch Pro.lnk"
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
  "$WS=New-Object -ComObject WScript.Shell; ^
   $SC=$WS.CreateShortcut('%DESK%'); ^
   $SC.TargetPath='!PYTHONW!'; ^
   $SC.Arguments='\"'%PYW%\"''; ^
   $SC.WorkingDirectory='%SCRIPT_DIR%'; ^
   $SC.Description='NetWatch Pro Internet Monitor'; ^
   $SC.Save()"
echo [OK] Desktop shortcut created.

:: ── Optional autostart ────────────────────────────────────────────────────
echo.
set /p AUTOSTART="Add NetWatch Pro to Windows startup (no console window)? [y/N]: "
if /i "!AUTOSTART!"=="y" (
    reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" ^
        /v "NetWatchPro" ^
        /t REG_SZ ^
        /d "\"!PYTHONW!\" \"!PYW!\"" ^
        /f >nul 2>&1
    if errorlevel 1 (echo [WARN] Registry write failed.) else (echo [OK] Autostart enabled.)
) else (
    echo [--] Autostart skipped ^(enable later in Settings ^> Startup^).
)

echo.
echo ============================================================
echo   Done!  Config and logs will be stored in sub-folders
echo   next to NetWatchPro.py:
echo     %SCRIPT_DIR%\config\
echo     %SCRIPT_DIR%\logs\
echo ============================================================
set /p LAUNCH="Launch NetWatch Pro now? [Y/n]: "
if /i not "!LAUNCH!"=="n" (
    start "" "!PYTHONW!" "!PYW!"
)
endlocal
