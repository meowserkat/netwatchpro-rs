@echo off
setlocal enabledelayedexpansion
cd /d "%~dp0"

echo ============================================================
echo   NetWatch Pro (Rust) - Step 1: Build Application EXE
echo   (Run build_installer.bat afterwards to make the setup EXE)
echo ============================================================
echo.

where cargo >nul 2>&1
if errorlevel 1 (
    echo [ERROR] cargo not found on PATH.
    echo         Install Rust from https://rustup.rs  ^(choose the MSVC toolchain;
    echo         it needs "Visual Studio Build Tools - Desktop development with C++"^).
    pause & exit /b 1
)
for /f "tokens=*" %%v in ('rustc --version') do echo [OK] %%v

echo.
echo Building release EXE (first build downloads crates, ~1-3 minutes)...
cargo build --release
if errorlevel 1 (
    echo.
    echo [ERROR] cargo build failed. See output above.
    pause & exit /b 1
)

if not exist dist mkdir dist
copy /y "target\release\NetWatchPro.exe" "dist\NetWatchPro.exe" >nul
if errorlevel 1 (
    echo [ERROR] Could not copy the new EXE to dist\. Close NetWatch Pro if it is
    echo         running from there, then run this again.
    pause & exit /b 1
)
for %%f in ("dist\NetWatchPro.exe") do set SIZE=%%~zf
set /a SIZEKB=!SIZE! / 1024

echo.
echo ============================================================
echo   App EXE built:  dist\NetWatchPro.exe  (~!SIZEKB! KB)
echo   Now run build_installer.bat to create the setup package.
echo ============================================================
endlocal
exit /b 0
