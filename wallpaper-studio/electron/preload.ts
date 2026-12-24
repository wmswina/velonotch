import { contextBridge, ipcRenderer } from 'electron';

const api = {
  isElectron: true as const,
  platform: process.platform,
  applyDesktopWallpaper: (payload: unknown) => ipcRenderer.invoke('wallpaper:apply', payload),
  stopDesktopWallpaper: () => ipcRenderer.invoke('wallpaper:stop'),
  setDesktopPaused: (paused: boolean) => ipcRenderer.invoke('wallpaper:pause', paused),
  syncDesktopState: (payload: unknown) => ipcRenderer.invoke('wallpaper:sync', payload),
  getDesktopStatus: () => ipcRenderer.invoke('wallpaper:status'),
  setStartWithWindows: (enabled: boolean) => ipcRenderer.invoke('app:setStartup', enabled),
  hideManagementWindow: () => ipcRenderer.invoke('window:hide'),
  restoreManagementWindow: () => ipcRenderer.invoke('window:restore'),
  onWallpaperCommand: (cb: (cmd: { type: string; payload?: unknown }) => void) => {
    const handler = (_event: unknown, cmd: { type: string; payload?: unknown }) => cb(cmd);
    ipcRenderer.on('wallpaper:command', handler);
    return () => ipcRenderer.removeListener('wallpaper:command', handler);
  },
  onStatusChanged: (cb: (status: unknown) => void) => {
    const handler = (_event: unknown, status: unknown) => cb(status);
    ipcRenderer.on('wallpaper:statusChanged', handler);
    return () => ipcRenderer.removeListener('wallpaper:statusChanged', handler);
  },
};

contextBridge.exposeInMainWorld('wallpaperStudioAPI', api);
