@echo off
setlocal
echo ==================================================
echo   VeloNotch - Windows 11 Release Executable Builder
echo ==================================================
echo.

where cargo >nul 2>nul
if %errorlevel% neq 0 (
  echo [!] Rust / Cargo was not found on this PC.
  echo     Installing Rust via winget, or download from https://rustup.rs
  winget install -e --id Rustlang.Rustup
  echo.
  echo Please restart this script after Rust finishes installing.
  pause
  exit /b 1
)

echo [*] Compiling LTO-optimized native release binary...
cargo build --release
if %errorlevel% neq 0 (
  echo.
  echo [!] Build failed. Make sure Visual Studio Build Tools C++ workload is installed.
  pause
  exit /b 1
)

copy /Y "target\release\velonotch.exe" "velonotch.exe" >nul
if %errorlevel% neq 0 (
  echo.
  echo [!] Could not overwrite velonotch.exe — exit any running VeloNotch in the system tray and re-run.
  pause
  exit /b 1
)
if exist "velonotch.toml" if not exist "target\release\velonotch.toml" (
  copy /Y "velonotch.toml" "target\release\velonotch.toml" >nul
)
echo.
echo [OK] Built velonotch.exe successfully!
echo      Location: %cd%\velonotch.exe
echo      Config:   %cd%\velonotch.toml (also auto-created on first run if missing)
echo.
pause
