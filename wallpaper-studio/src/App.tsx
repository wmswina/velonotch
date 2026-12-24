import React, { useEffect } from 'react';
import { ErrorBoundary } from './components/common/ErrorBoundary';
import { Sidebar } from './components/layout/Sidebar';
import { TopBar } from './components/layout/TopBar';
import { HomeDashboard } from './components/dashboard/HomeDashboard';
import { WallpaperGallery } from './components/gallery/WallpaperGallery';
import { LivePreviewStage } from './components/preview/LivePreviewStage';
import { CustomizationPanel } from './components/controls/CustomizationPanel';
import { PerformancePanel } from './components/settings/PerformancePanel';
import { AppSettingsPanel } from './components/settings/AppSettingsPanel';
import { useWallpaperStore } from './stores/useWallpaperStore';
import { pickNextWallpaper } from './services/scheduler';
import { WallpaperId } from './types/wallpaper';

function isWallpaperWindowMode(): boolean {
  if (typeof window === 'undefined') return false;
  return new URLSearchParams(window.location.search).get('mode') === 'wallpaper';
}

export const App: React.FC = () => {
  const wallpaperMode = isWallpaperWindowMode();
  const section = useWallpaperStore((s) => s.section);
  const activeId = useWallpaperStore((s) => s.activeWallpaperId);
  const general = useWallpaperStore((s) => s.generalByWallpaper[activeId]);
  const specific = useWallpaperStore((s) => s.specificByWallpaper[activeId]);
  const performance = useWallpaperStore((s) => s.performance);
  const appSettings = useWallpaperStore((s) => s.appSettings);
  const scheduler = useWallpaperStore((s) => s.scheduler);
  const favorites = useWallpaperStore((s) => s.favorites);
  const selectWallpaper = useWallpaperStore((s) => s.selectWallpaper);
  const setDesktopStatus = useWallpaperStore((s) => s.setDesktopStatus);
  const setPaused = useWallpaperStore((s) => s.setPaused);

  // Electron IPC listeners (both management UI & chromeless wallpaper host window)
  useEffect(() => {
    const api = window.wallpaperStudioAPI;
    if (!api) return;

    void api.getDesktopStatus().then(setDesktopStatus);
    const unsubStatus = api.onStatusChanged(setDesktopStatus);
    const unsubCmd = api.onWallpaperCommand((cmd) => {
      if (cmd.type === 'sync' && cmd.payload) {
        const p = cmd.payload as {
          wallpaperId?: WallpaperId;
          general?: Record<string, unknown>;
          specific?: Record<string, unknown>;
          performance?: Record<string, unknown>;
          audio?: Record<string, unknown>;
        };
        if (p.wallpaperId) {
          useWallpaperStore.getState().selectWallpaper(p.wallpaperId, false);
        }
        if (p.general && p.wallpaperId) {
          useWallpaperStore.setState((s) => ({
            generalByWallpaper: {
              ...s.generalByWallpaper,
              [p.wallpaperId!]: { ...s.generalByWallpaper[p.wallpaperId!], ...p.general },
            },
          }));
        }
        if (p.specific && p.wallpaperId) {
          useWallpaperStore.setState((s) => ({
            specificByWallpaper: {
              ...s.specificByWallpaper,
              [p.wallpaperId!]: { ...s.specificByWallpaper[p.wallpaperId!], ...p.specific },
            },
          }));
        }
        if (p.performance) {
          useWallpaperStore.getState().updatePerformance(p.performance);
        }
        if (p.audio) {
          useWallpaperStore.getState().updateAudioSettings(p.audio);
        }
      } else if (cmd.type === 'pause') {
        setPaused(Boolean(cmd.payload));
      }
    });

    return () => {
      unsubStatus();
      unsubCmd();
    };
  }, [setDesktopStatus, setPaused]);

  // Keep running desktop wallpaper host synchronized whenever settings change
  useEffect(() => {
    if (wallpaperMode) return;
    const api = window.wallpaperStudioAPI;
    if (!api) return;
    void api.syncDesktopState({
      wallpaperId: activeId,
      general,
      specific,
      performance,
      audio: appSettings.audio,
    });
  }, [wallpaperMode, activeId, general, specific, performance, appSettings.audio]);

  // Optional wallpaper rotation scheduler
  useEffect(() => {
    if (wallpaperMode || !scheduler.enabled) return;
    const id = window.setInterval(() => {
      const next = pickNextWallpaper({
        config: useWallpaperStore.getState().scheduler,
        currentId: useWallpaperStore.getState().activeWallpaperId,
        favorites: useWallpaperStore.getState().favorites,
      });
      if (next && next !== useWallpaperStore.getState().activeWallpaperId) {
        useWallpaperStore.getState().selectWallpaper(next, false);
      }
    }, Math.max(1, scheduler.intervalMinutes) * 60_000);
    return () => window.clearInterval(id);
  }, [wallpaperMode, scheduler.enabled, scheduler.intervalMinutes, favorites]);

  const handleApplyDesktop = async (targetId?: string) => {
    const id = (targetId as WallpaperId | undefined) ?? activeId;
    if (targetId && targetId !== activeId) {
      selectWallpaper(id);
    }
    const api = window.wallpaperStudioAPI;
    if (!api) {
      setDesktopStatus({
        running: false,
        paused: false,
        wallpaperId: id,
        integrationMode: 'browser-preview',
        message: 'Native Windows desktop hosting requires the Electron desktop app (`npm run dev:electron`).',
        fullscreenAppDetected: false,
      });
      return;
    }
    const st = useWallpaperStore.getState();
    const res = await api.applyDesktopWallpaper({
      wallpaperId: id,
      general: st.generalByWallpaper[id],
      specific: st.specificByWallpaper[id],
      performance: st.performance,
      audio: st.appSettings.audio,
    });
    setDesktopStatus(res);
  };

  const handleStopDesktop = async () => {
    const api = window.wallpaperStudioAPI;
    if (!api) return;
    const res = await api.stopDesktopWallpaper();
    setDesktopStatus(res);
  };

  if (wallpaperMode) {
    return (
      <ErrorBoundary>
        <LivePreviewStage headless />
      </ErrorBoundary>
    );
  }

  return (
    <ErrorBoundary>
      <div className="flex h-screen w-screen overflow-hidden bg-obsidian-950 text-slate-100">
        <Sidebar />
        <div className="flex flex-1 flex-col overflow-hidden">
          <TopBar onApplyDesktop={() => void handleApplyDesktop()} onStopDesktop={() => void handleStopDesktop()} />
          <main className="flex-1 overflow-hidden">
            {section === 'home' && <HomeDashboard onApplyDesktop={(id) => void handleApplyDesktop(id)} />}
            {section === 'gallery' && <WallpaperGallery mode="all" onApplyDesktop={(id) => void handleApplyDesktop(id)} />}
            {section === 'favorites' && <WallpaperGallery mode="favorites" onApplyDesktop={(id) => void handleApplyDesktop(id)} />}
            {section === 'recent' && <WallpaperGallery mode="recent" onApplyDesktop={(id) => void handleApplyDesktop(id)} />}
            {section === 'preview' && (
              <div className="h-full w-full p-5">
                <LivePreviewStage />
              </div>
            )}
            {section === 'customize' && <CustomizationPanel />}
            {section === 'performance' && <PerformancePanel />}
            {section === 'settings' && <AppSettingsPanel />}
          </main>
        </div>
      </div>
    </ErrorBoundary>
  );
};

export default App;
