import React from 'react';
import { CalendarClock, Monitor, Volume2, VolumeX } from 'lucide-react';
import { useWallpaperStore } from '../../stores/useWallpaperStore';
import { WALLPAPER_REGISTRY } from '../../wallpapers/registry';
import { SchedulerConfig, WallpaperId } from '../../types/wallpaper';

export const AppSettingsPanel: React.FC = () => {
  const app = useWallpaperStore((s) => s.appSettings);
  const scheduler = useWallpaperStore((s) => s.scheduler);
  const status = useWallpaperStore((s) => s.desktopStatus);
  const updateApp = useWallpaperStore((s) => s.updateAppSettings);
  const updateAudio = useWallpaperStore((s) => s.updateAudioSettings);
  const updateScheduler = useWallpaperStore((s) => s.updateScheduler);

  const toggleStartup = async (checked: boolean) => {
    updateApp({ startWithWindows: checked });
    if (window.wallpaperStudioAPI) {
      await window.wallpaperStudioAPI.setStartWithWindows(checked);
    }
  };

  return (
    <div className="flex h-full flex-col gap-5 overflow-y-auto p-6">
      <div>
        <h2 className="font-display text-xl font-bold text-white">Application Settings & Scheduler</h2>
        <p className="text-xs text-slate-400">
          Desktop hosting diagnostics, rotation playlists, and optional ambient audio
        </p>
      </div>

      <div className="grid grid-cols-1 gap-5 lg:grid-cols-2">
        <section className="glass-panel flex flex-col gap-3 rounded-2xl p-5">
          <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-widest text-sky-300">
            <Monitor className="h-4 w-4" /> General & Desktop Host
          </div>
          <label className="flex items-center justify-between text-xs text-slate-200">
            <span>Start with Windows</span>
            <input
              type="checkbox"
              checked={app.startWithWindows}
              onChange={(e) => void toggleStartup(e.target.checked)}
              className="h-4 w-4 accent-sky-400"
            />
          </label>
          <label className="flex items-center justify-between text-xs text-slate-200">
            <span>Minimize to system tray</span>
            <input
              type="checkbox"
              checked={app.minimizeToTray}
              onChange={(e) => updateApp({ minimizeToTray: e.target.checked })}
              className="h-4 w-4 accent-sky-400"
            />
          </label>
          <label className="flex items-center justify-between text-xs text-slate-200">
            <span>Animation enabled globally</span>
            <input
              type="checkbox"
              checked={app.animationEnabled}
              onChange={(e) => updateApp({ animationEnabled: e.target.checked })}
              className="h-4 w-4 accent-sky-400"
            />
          </label>
          <label className="flex items-center justify-between text-xs text-slate-200">
            <span>Default Wallpaper</span>
            <select
              value={app.defaultWallpaper}
              onChange={(e) => updateApp({ defaultWallpaper: e.target.value as WallpaperId })}
              className="rounded-lg border border-white/10 bg-obsidian-900 px-2.5 py-1.5 text-xs text-slate-100"
            >
              {WALLPAPER_REGISTRY.map((w) => (
                <option key={w.id} value={w.id}>
                  {w.name}
                </option>
              ))}
            </select>
          </label>

          <div className="mt-2 rounded-xl bg-white/[0.04] p-3 text-xs">
            <div className="font-semibold text-slate-200">
              Desktop Integration: {status.integrationMode}
            </div>
            <p className="mt-1 text-[11px] text-slate-400">{status.message}</p>
          </div>
        </section>

        <section className="glass-panel flex flex-col gap-3 rounded-2xl p-5">
          <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-widest text-violet-300">
            <CalendarClock className="h-4 w-4" /> Wallpaper Scheduler
          </div>
          <label className="flex items-center justify-between text-xs text-slate-200">
            <span>Enable automatic rotation</span>
            <input
              type="checkbox"
              checked={scheduler.enabled}
              onChange={(e) =>
                updateScheduler({ enabled: e.target.checked, manualOverrideUntil: null })
              }
              className="h-4 w-4 accent-sky-400"
            />
          </label>
          <label className="flex items-center justify-between text-xs text-slate-200">
            <span>Rotation Mode</span>
            <select
              value={scheduler.mode}
              onChange={(e) =>
                updateScheduler({ mode: e.target.value as SchedulerConfig['mode'] })
              }
              className="rounded-lg border border-white/10 bg-obsidian-900 px-2.5 py-1.5 text-xs text-slate-100"
            >
              <option value="sequence">Sequential</option>
              <option value="random">Random</option>
              <option value="favorites">Favorites Only</option>
              <option value="day-night">Day / Night Schedule</option>
              <option value="playlist">Custom Playlist</option>
            </select>
          </label>
          <div className="flex flex-col gap-1">
            <div className="flex justify-between text-xs">
              <span className="text-slate-300">Interval (minutes)</span>
              <span className="font-mono text-slate-400">{scheduler.intervalMinutes}m</span>
            </div>
            <input
              type="range"
              className="studio-slider w-full"
              min={1}
              max={120}
              step={1}
              value={scheduler.intervalMinutes}
              onChange={(e) => updateScheduler({ intervalMinutes: parseInt(e.target.value, 10) })}
            />
          </div>
          {scheduler.mode === 'day-night' && (
            <div className="grid grid-cols-2 gap-2 pt-1">
              <label className="flex flex-col gap-1 text-[11px] text-slate-400">
                Day (06:00–17:59)
                <select
                  value={scheduler.dayWallpaper}
                  onChange={(e) =>
                    updateScheduler({ dayWallpaper: e.target.value as WallpaperId })
                  }
                  className="rounded-lg border border-white/10 bg-obsidian-900 px-2 py-1 text-xs text-slate-100"
                >
                  {WALLPAPER_REGISTRY.map((w) => (
                    <option key={w.id} value={w.id}>
                      {w.name}
                    </option>
                  ))}
                </select>
              </label>
              <label className="flex flex-col gap-1 text-[11px] text-slate-400">
                Night (18:00–05:59)
                <select
                  value={scheduler.nightWallpaper}
                  onChange={(e) =>
                    updateScheduler({ nightWallpaper: e.target.value as WallpaperId })
                  }
                  className="rounded-lg border border-white/10 bg-obsidian-900 px-2 py-1 text-xs text-slate-100"
                >
                  {WALLPAPER_REGISTRY.map((w) => (
                    <option key={w.id} value={w.id}>
                      {w.name}
                    </option>
                  ))}
                </select>
              </label>
            </div>
          )}
        </section>

        <section className="glass-panel flex flex-col gap-3 rounded-2xl p-5 lg:col-span-2">
          <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-widest text-emerald-300">
            {app.audio.enabled && !app.audio.muted ? (
              <Volume2 className="h-4 w-4" />
            ) : (
              <VolumeX className="h-4 w-4" />
            )}
            Ambient Audio (Disabled by Default)
          </div>
          <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
            <label className="flex items-center justify-between rounded-xl bg-white/[0.04] px-3 py-2 text-xs text-slate-200">
              <span>Enable procedural ambient audio</span>
              <input
                type="checkbox"
                checked={app.audio.enabled}
                onChange={(e) => updateAudio({ enabled: e.target.checked })}
                className="h-4 w-4 accent-sky-400"
              />
            </label>
            <label className="flex items-center justify-between rounded-xl bg-white/[0.04] px-3 py-2 text-xs text-slate-200">
              <span>Mute audio</span>
              <input
                type="checkbox"
                checked={app.audio.muted}
                onChange={(e) => updateAudio({ muted: e.target.checked })}
                className="h-4 w-4 accent-sky-400"
              />
            </label>
            <div className="flex flex-col justify-center gap-1 rounded-xl bg-white/[0.04] px-3 py-2">
              <div className="flex justify-between text-xs">
                <span className="text-slate-300">Volume</span>
                <span className="font-mono text-slate-400">
                  {Math.round(app.audio.volume * 100)}%
                </span>
              </div>
              <input
                type="range"
                className="studio-slider w-full"
                min={0}
                max={1}
                step={0.05}
                value={app.audio.volume}
                onChange={(e) => updateAudio({ volume: parseFloat(e.target.value) })}
              />
            </div>
          </div>
        </section>
      </div>
    </div>
  );
};
