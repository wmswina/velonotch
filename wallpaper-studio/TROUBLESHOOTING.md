# Troubleshooting & Windows Limitations

## Windows 10 & Windows 11 Desktop Hosting Limitations
- **Windows 10 / Windows 11 22H2–23H2**: `AttachWorkerW.ps1` sends `0x052C` to `Progman` and parents the chromeless wallpaper window to the sibling `WorkerW` behind `SHELLDLL_DefView`.
- **Windows 11 24H2+**: Microsoft replaced the sibling `WorkerW` layering with a raised `Progman` child structure. Our helper checks `SHELLDLL_DefView` as a direct child of `Progman` first and attaches immediately behind it.
- **Fallback Mode**: If group policy, third-party shell replacements, or OS updates prevent `SetParent` from matching the desktop host, the app honestly reports `fallback-desktop` mode and positions a non-focusable `HWND_BOTTOM` window instead of falsely claiming native `WorkerW` integration.

## High GPU Usage
- Switch Quality Preset to **LOW** or **MEDIUM** in **Performance**.
- Cap **FPS Limit** to `30` or `24` for laptops on battery.
- Enable **Pause wallpaper when fullscreen app is active** and **Reduce rendering when window is hidden**.

## WebGL Unavailable / Context Lost
- Ensure up-to-date GPU drivers (Intel/AMD/NVIDIA) are installed.
- Disable software-only browser flags; hardware acceleration is enabled by default in Electron.
- The renderer automatically shows a graceful recovery card and restores the active scene on `webglcontextrestored`.
