# Installation Guide

## Prerequisites
- Windows 10 (1903+) or Windows 11 (22H2 / 23H2 / 24H2+)
- Node.js 20+ & npm 10+ (for building from source)
- Hardware GPU supporting WebGL 2

## Quick Start (Development)
```powershell
cd wallpaper-studio
npm install
npm run dev:electron
```

## Build Windows Installer & Portable App
```powershell
npm run build:win
```
Artifacts are generated in `wallpaper-studio/release/`.

## Launching from VeloNotch
Once built, you can launch the studio directly from VeloNotch's **Settings → Live Wallpaper → 3D Studio...** button or the **System Tray → Live Wallpaper → Open 3D Wallpaper Studio...** menu item.
