@echo off
cd /d "%~dp0"

echo [1/2] Baue Release...
where cargo >nul 2>nul
if errorlevel 1 (
  echo FEHLER: cargo wurde nicht gefunden. Rust ist nicht installiert oder nicht im PATH.
  pause & exit /b 1
)
cargo build --release
if errorlevel 1 (
  echo FEHLER: cargo build ist fehlgeschlagen.
  pause & exit /b 1
)
if not exist "target\release\crafter-launcher.exe" (
  echo FEHLER: target\release\crafter-launcher.exe fehlt.
  pause & exit /b 1
)

echo [2/2] Baue Installer...
set "ISCC="
for %%P in (
  "%LOCALAPPDATA%\Programs\Inno Setup 7\ISCC.exe"
  "%ProgramFiles%\Inno Setup 7\ISCC.exe"
  "%ProgramFiles(x86)%\Inno Setup 7\ISCC.exe"
  "%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe"
  "%ProgramFiles%\Inno Setup 6\ISCC.exe"
  "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
) do if exist %%P if not defined ISCC set "ISCC=%%~P"
if not defined ISCC (
  for /f "delims=" %%I in ('where ISCC.exe 2^>nul') do if not defined ISCC set "ISCC=%%I"
)
if not defined ISCC (
  echo FEHLER: Inno Setup wurde nicht gefunden. Bitte installieren: https://jrsoftware.org/isdl.php
  pause & exit /b 1
)
echo Verwende: %ISCC%
"%ISCC%" "installer\crafter-launcher.iss"
if errorlevel 1 (
  echo FEHLER: Inno Setup ist fehlgeschlagen.
  pause & exit /b 1
)

echo.
echo Fertig: installer\output\CrafterLauncher-Setup-0.7.0.exe
pause
