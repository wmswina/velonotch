import React from 'react';
import { Monitor, Pause, Play, Square } from 'lucide-react';
import { useWallpaperStore } from '../../stores/useWallpaperStore';
import { getWallpaperById } from '../../wallpapers/registry';

interface TopBarProps {
  onApplyDesktop: () => void;
  onStopDesktop: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({ onApplyDesktop, onStopDesktop }) => {
  const activeId = useWallpaperStore((s) => s.activeWallpaperId);
  const paused = useWallpaperStore((s) => s.paused);
  const togglePaused = useWallpaperStore((s) => s.togglePaused);
  const status = useWallpaperStore((s) => s.desktopStatus);
  const def = getWallpaperById(activeId);

  const badgeLabel =
    status.integrationMode === 'native-workerw'
      ? 'WorkerW Active'
      : status.integrationMode === 'fallback-desktop'
        ? 'Fallback Host'
        : status.integrationMode === 'browser-preview'
          ? 'Preview Mode'
          : 'Host Idle';

  return (
    <header className="glass-panel flex h-14 shrink-0 items-center justify-between border-b border-white/[0.07] px-5">
      <div className="flex items-center gap-3">
        <span className="h-2.5 w-2.5 rounded-full" style={{ backgroundColor: def.accentColor }} />
        <div>
          <span className="text-sm font-semibold text-white">{def.name}</span>
          <span className="ml-2 text-xs text-slate-400">{def.subtitle}</span>
        </div>
        <span
          className={`rounded-full px-2.5 py-0.5 text-[11px] font-medium ring-1 ${
            status.running
              ? 'bg-emerald-500/15 text-emerald-300 ring-emerald-400/35'
              : 'bg-white/[0.05] text-slate-400 ring-white/10'
          }`}
          title={status.message}
        >
          {badgeLabel}
        </span>
      </div>

      <div className="flex items-center gap-2">
        <button
          onClick={togglePaused}
          className="inline-flex items-center gap-1.5 rounded-xl border border-white/10 bg-white/[0.05] px-3 py-1.5 text-xs font-medium text-slate-200 hover:bg-white/[0.1]"
        >
          {paused ? <Play className="h-3.5 w-3.5" /> : <Pause className="h-3.5 w-3.5" />}
          {paused ? 'Resume' : 'Pause'}
        </button>

        {status.running ? (
          <button
            onClick={onStopDesktop}
            className="inline-flex items-center gap-1.5 rounded-xl bg-rose-500/20 px-3.5 py-1.5 text-xs font-semibold text-rose-300 ring-1 ring-rose-400/40 hover:bg-rose-500/30"
          >
            <Square className="h-3.5 w-3.5" />
            Stop Wallpaper
          </button>
        ) : (
          <button
            onClick={onApplyDesktop}
            className="inline-flex items-center gap-1.5 rounded-xl bg-sky-500/25 px-3.5 py-1.5 text-xs font-semibold text-sky-200 ring-1 ring-sky-400/45 hover:bg-sky-500/35"
          >
            <Monitor className="h-3.5 w-3.5" />
            Apply as Desktop Wallpaper
          </button>
        )}
      </div>
    </header>
  );
};
