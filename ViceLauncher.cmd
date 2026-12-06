@echo off
rem Runs the launcher from source: builds what is in this folder, then starts it.
rem Nothing to publish, and no exe to copy - the desktop shortcut points here.
setlocal
cd /d "%~dp0"
set "EXE=src\bin\Release\net6.0-windows\ViceLauncher.exe"

where dotnet >nul 2>&1 || goto :nodotnet

dotnet build ViceLauncher.csproj -c Release -v q --nologo >nul 2>&1
if errorlevel 1 (
  if exist "%EXE%" (
    echo Build failed - starting the last build instead.
    echo Run "dotnet build -c Release" in this folder to see why.
    start "" "%EXE%"
    timeout /t 4 >nul
    exit /b 0
  )
  echo Build failed and there is no earlier build.
  echo Run "dotnet build -c Release" in "%CD%" to see why.
  pause
  exit /b 1
)

start "" "%EXE%"
exit /b 0

:nodotnet
echo The .NET SDK is not on PATH, so the source cannot be built here.
echo Install it, or run the published copies in dist\ instead.
pause
exit /b 1
