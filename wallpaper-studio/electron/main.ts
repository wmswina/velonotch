import { app, BrowserWindow, ipcMain, Menu, nativeImage, screen, Tray } from 'electron';
import path from 'node:path';
import {
  attachHwndToDesktop,
  checkForegroundFullscreen,
  detachHwndFromDesktop,
} from './wallpaper-host/windowsHost';

let studioWin: BrowserWindow | null = null;
let wallpaperWin: BrowserWindow | null = null;
let tray: Tray | null = null;
let isQuitting = false;
let fsCheckTimer: NodeJS.Timeout | null = null;

interface DesktopStatus {
  running: boolean;
  paused: boolean;
  wallpaperId: string | null;
  integrationMode: 'none' | 'native-workerw' | 'fallback-desktop' | 'browser-preview';
  message: string;
  fullscreenAppDetected: boolean;
  workerW?: string;
}

let status: DesktopStatus = {
  running: false,
  paused: false,
  wallpaperId: null,
  integrationMode: 'none',
  message: 'Ready to host live 3D wallpaper behind desktop icons.',
  fullscreenAppDetected: false,
};

function getRendererUrl(query = ''): { isDev: boolean; target: string } {
  const devUrl = process.env.VITE_DEV_SERVER_URL;
  if (devUrl) {
    return { isDev: true, target: `${devUrl}${query}` };
  }
  return {
    isDev: false,
    target: path.join(__dirname, '..', 'dist', 'index.html'),
  };
}

function getHwndDecimal(win: BrowserWindow): string {
  const buf = win.getNativeWindowHandle();
  if (buf.length >= 8) {
    return buf.readBigUInt64LE(0).toString(10);
  }
  return buf.readUInt32LE(0).toString(10);
}

function broadcastStatus(): void {
  studioWin?.webContents.send('wallpaper:statusChanged', status);
  rebuildTrayMenu();
}

function createStudioWindow(): void {
  if (studioWin && !studioWin.isDestroyed()) {
    studioWin.show();
    studioWin.focus();
    return;
  }

  studioWin = new BrowserWindow({
    width: 1280,
    height: 820,
    minWidth: 960,
    minHeight: 640,
    backgroundColor: '#04060b',
    title: 'Three.js Living Wallpaper Studio',
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
    },
  });

  const target = getRendererUrl('');
  if (target.isDev) {
    void studioWin.loadURL(target.target);
  } else {
    void studioWin.loadFile(target.target);
  }

  studioWin.on('close', (e) => {
    if (!isQuitting && status.running) {
      e.preventDefault();
      studioWin?.hide();
    }
  });
  studioWin.on('closed', () => {
    studioWin = null;
  });
}

async function applyWallpaper(payload: { wallpaperId: string } & Record<string, unknown>): Promise<DesktopStatus> {
  const display = screen.getPrimaryDisplay();
  const { x, y, width, height } = display.bounds;

  if (!wallpaperWin || wallpaperWin.isDestroyed()) {
    wallpaperWin = new BrowserWindow({
      x,
      y,
      width,
      height,
      frame: false,
      transparent: false,
      resizable: false,
      movable: false,
      skipTaskbar: true,
      focusable: false,
      show: false,
      backgroundColor: '#04060b',
      webPreferences: {
        preload: path.join(__dirname, 'preload.js'),
        contextIsolation: true,
        nodeIntegration: false,
        sandbox: true,
      },
    });

    const target = getRendererUrl('?mode=wallpaper');
    if (target.isDev) {
      await wallpaperWin.loadURL(target.target);
    } else {
      await wallpaperWin.loadFile(target.target, { search: 'mode=wallpaper' });
    }
    wallpaperWin.setIgnoreMouseEvents(true, { forward: false });
    wallpaperWin.showInactive();

    const attachRes = await attachHwndToDesktop(getHwndDecimal(wallpaperWin));
    status = {
      running: true,
      paused: false,
      wallpaperId: payload.wallpaperId,
      integrationMode: attachRes.mode,
      message: attachRes.message,
      fullscreenAppDetected: false,
      workerW: attachRes.workerW,
    };

    wallpaperWin.on('closed', () => {
      wallpaperWin = null;
      status = { ...status, running: false, integrationMode: 'none' };
      broadcastStatus();
    });
  } else {
    status = { ...status, running: true, paused: false, wallpaperId: payload.wallpaperId };
  }

  wallpaperWin.webContents.send('wallpaper:command', { type: 'sync', payload });
  startFullscreenWatcher();
  broadcastStatus();
  return status;
}

async function stopWallpaper(): Promise<DesktopStatus> {
  stopFullscreenWatcher();
  if (wallpaperWin && !wallpaperWin.isDestroyed()) {
    await detachHwndFromDesktop(getHwndDecimal(wallpaperWin));
    wallpaperWin.close();
    wallpaperWin = null;
  }
  status = {
    running: false,
    paused: false,
    wallpaperId: null,
    integrationMode: 'none',
    message: 'Live desktop wallpaper stopped.',
    fullscreenAppDetected: false,
  };
  broadcastStatus();
  return status;
}

function setPaused(paused: boolean): DesktopStatus {
  status = { ...status, paused };
  wallpaperWin?.webContents.send('wallpaper:command', { type: 'pause', payload: paused });
  broadcastStatus();
  return status;
}

function startFullscreenWatcher(): void {
  stopFullscreenWatcher();
  fsCheckTimer = setInterval(async () => {
    if (!status.running || !wallpaperWin || wallpaperWin.isDestroyed()) return;
    const isFs = await checkForegroundFullscreen();
    if (isFs !== status.fullscreenAppDetected) {
      status = { ...status, fullscreenAppDetected: isFs };
      wallpaperWin.webContents.send('wallpaper:command', {
        type: 'pause',
        payload: status.paused || isFs,
      });
      broadcastStatus();
    }
  }, 1500);
}

function stopFullscreenWatcher(): void {
  if (fsCheckTimer) {
    clearInterval(fsCheckTimer);
    fsCheckTimer = null;
  }
}

function rebuildTrayMenu(): void {
  if (!tray) return;
  const menu = Menu.buildFromTemplate([
    { label: 'Show Studio Window', click: () => createStudioWindow() },
    { type: 'separator' },
    {
      label: status.paused ? 'Resume Wallpaper' : 'Pause Wallpaper',
      enabled: status.running,
      click: () => setPaused(!status.paused),
    },
    {
      label: 'Stop Desktop Wallpaper',
      enabled: status.running,
      click: () => void stopWallpaper(),
    },
    { type: 'separator' },
    {
      label: 'Quit Wallpaper Studio',
      click: () => {
        isQuitting = true;
        void stopWallpaper().finally(() => app.quit());
      },
    },
  ]);
  tray.setContextMenu(menu);
}

function createTray(): void {
  const icon = nativeImage.createEmpty();
  tray = new Tray(icon);
  tray.setToolTip('Three.js Living Wallpaper Studio');
  tray.on('double-click', () => createStudioWindow());
  rebuildTrayMenu();
}

ipcMain.handle('wallpaper:apply', async (_evt, payload: { wallpaperId: string } & Record<string, unknown>) => {
  if (!payload || typeof payload.wallpaperId !== 'string') {
    return status;
  }
  return applyWallpaper(payload);
});

ipcMain.handle('wallpaper:stop', async () => stopWallpaper());
ipcMain.handle('wallpaper:pause', (_evt, paused: boolean) => setPaused(Boolean(paused)));
ipcMain.handle('wallpaper:sync', (_evt, payload: unknown) => {
  if (wallpaperWin && !wallpaperWin.isDestroyed()) {
    wallpaperWin.webContents.send('wallpaper:command', { type: 'sync', payload });
  }
});
ipcMain.handle('wallpaper:status', () => status);
ipcMain.handle('app:setStartup', (_evt, enabled: boolean) => {
  app.setLoginItemSettings({ openAtLogin: Boolean(enabled) });
  return Boolean(enabled);
});
ipcMain.handle('window:hide', () => studioWin?.hide());
ipcMain.handle('window:restore', () => createStudioWindow());

app.whenReady().then(() => {
  createTray();
  createStudioWindow();
});

app.on('before-quit', () => {
  isQuitting = true;
  stopFullscreenWatcher();
});

app.on('window-all-closed', () => {
  if (!status.running && process.platform !== 'darwin') {
    app.quit();
  }
});
