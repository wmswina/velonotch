import { execFile } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { app } from 'electron';

export interface HostAttachResult {
  attached: boolean;
  mode: 'native-workerw' | 'fallback-desktop' | 'none';
  workerW?: string;
  message: string;
}

export function resolveWorkerWScript(): string | null {
  const candidates = [
    path.join(process.resourcesPath ?? '', 'native', 'AttachWorkerW.ps1'),
    path.join(app.getAppPath(), 'electron', 'native', 'AttachWorkerW.ps1'),
    path.join(__dirname, '..', 'electron', 'native', 'AttachWorkerW.ps1'),
  ];
  for (const c of candidates) {
    if (c && fs.existsSync(c)) return c;
  }
  return null;
}

export function parseHostOutput(raw: string): HostAttachResult {
  try {
    const parsed = JSON.parse(raw.trim()) as {
      attached?: boolean;
      mode?: string;
      workerW?: string;
      message?: string;
    };
    const mode =
      parsed.mode === 'native-workerw'
        ? 'native-workerw'
        : parsed.mode === 'fallback-desktop'
          ? 'fallback-desktop'
          : 'none';
    return {
      attached: Boolean(parsed.attached),
      mode,
      workerW: parsed.workerW,
      message: parsed.message ?? 'Desktop host completed.',
    };
  } catch {
    return {
      attached: false,
      mode: 'fallback-desktop',
      message: 'Could not parse Windows desktop host output; using fallback mode.',
    };
  }
}

export function attachHwndToDesktop(hwndDecimal: string): Promise<HostAttachResult> {
  if (process.platform !== 'win32') {
    return Promise.resolve({
      attached: false,
      mode: 'fallback-desktop',
      message: 'Native WorkerW integration is Windows-only; running in fallback window mode.',
    });
  }
  const scriptPath = resolveWorkerWScript();
  if (!scriptPath) {
    return Promise.resolve({
      attached: false,
      mode: 'fallback-desktop',
      message: 'AttachWorkerW.ps1 helper missing; using fallback desktop window.',
    });
  }
  return new Promise((resolve) => {
    execFile(
      'powershell.exe',
      ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', scriptPath, '-Action', 'attach', '-Hwnd', hwndDecimal],
      { timeout: 6000, windowsHide: true },
      (err, stdout) => {
        if (err && !stdout) {
          resolve({
            attached: false,
            mode: 'fallback-desktop',
            message: `WorkerW helper failed: ${err.message}`,
          });
          return;
        }
        resolve(parseHostOutput(stdout));
      }
    );
  });
}

export function detachHwndFromDesktop(hwndDecimal: string): Promise<HostAttachResult> {
  if (process.platform !== 'win32') {
    return Promise.resolve({ attached: false, mode: 'none', message: 'Detached.' });
  }
  const scriptPath = resolveWorkerWScript();
  if (!scriptPath) {
    return Promise.resolve({ attached: false, mode: 'none', message: 'Detached.' });
  }
  return new Promise((resolve) => {
    execFile(
      'powershell.exe',
      ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', scriptPath, '-Action', 'detach', '-Hwnd', hwndDecimal],
      { timeout: 4000, windowsHide: true },
      (_err, stdout) => resolve(parseHostOutput(stdout || '{"attached":false,"mode":"none"}'))
    );
  });
}

export function checkForegroundFullscreen(): Promise<boolean> {
  if (process.platform !== 'win32') return Promise.resolve(false);
  const scriptPath = resolveWorkerWScript();
  if (!scriptPath) return Promise.resolve(false);
  return new Promise((resolve) => {
    execFile(
      'powershell.exe',
      ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', scriptPath, '-Action', 'checkFullscreen'],
      { timeout: 3000, windowsHide: true },
      (err, stdout) => {
        if (err || !stdout) {
          resolve(false);
          return;
        }
        try {
          const parsed = JSON.parse(stdout.trim()) as { fullscreen?: boolean };
          resolve(Boolean(parsed.fullscreen));
        } catch {
          resolve(false);
        }
      }
    );
  });
}
