@echo off
setlocal
title ViceLauncher Rust
cd /d "%~dp0..\rust"

rem Stop a running copy so cargo can replace the executable.
taskkill /IM vicelauncher.exe /F >nul 2>&1
if not errorlevel 1 timeout /t 1 /nobreak >nul

echo Building latest Rust code...
cargo +stable-x86_64-pc-windows-gnu build -p vicelauncher
if errorlevel 1 (
    echo.
    echo Build failed. Press any key to close.
    pause >nul
    exit /b 1
)

echo.
echo Launching ViceLauncher...
".\target\debug\vicelauncher.exe" %*
set "code=%errorlevel%"
if not "%code%"=="0" (
    echo.
    echo ViceLauncher exited with code %code%. Press any key to close.
    pause >nul
)
exit /b %code%
