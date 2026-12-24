import React from 'react';
import {
  Clock,
  Eye,
  Gauge,
  Heart,
  Home,
  LayoutGrid,
  Settings,
  Sliders,
  Sparkles,
} from 'lucide-react';
import { StudioSection } from '../../types/wallpaper';
import { useWallpaperStore } from '../../stores/useWallpaperStore';

const NAV_ITEMS: { id: StudioSection; label: string; icon: React.ComponentType<{ className?: string }> }[] = [
  { id: 'home', label: 'Dashboard', icon: Home },
  { id: 'gallery', label: 'Gallery', icon: LayoutGrid },
  { id: 'preview', label: 'Live Preview', icon: Eye },
  { id: 'customize', label: 'Customize', icon: Sliders },
  { id: 'performance', label: 'Performance', icon: Gauge },
  { id: 'favorites', label: 'Favorites', icon: Heart },
  { id: 'recent', label: 'Recent', icon: Clock },
  { id: 'settings', label: 'Settings', icon: Settings },
];

export const Sidebar: React.FC = () => {
  const section = useWallpaperStore((s) => s.section);
  const setSection = useWallpaperStore((s) => s.setSection);
  const favCount = useWallpaperStore((s) => s.favorites.length);
  const metrics = useWallpaperStore((s) => s.metrics);

  return (
    <aside className="glass-panel flex w-60 shrink-0 flex-col border-r border-white/[0.07] p-4">
      <div className="mb-6 flex items-center gap-3 px-2 pt-1">
        <div className="flex h-9 w-9 items-center justify-center rounded-xl bg-gradient-to-br from-sky-400 to-violet-500 shadow-lg shadow-sky-500/20">
          <Sparkles className="h-5 w-5 text-white" />
        </div>
        <div>
          <h1 className="font-display text-sm font-semibold tracking-tight text-white">
            Living Wallpaper
          </h1>
          <p className="text-[11px] text-slate-400">Three.js Studio</p>
        </div>
      </div>

      <nav className="flex flex-1 flex-col gap-1">
        {NAV_ITEMS.map(({ id, label, icon: Icon }) => {
          const active = section === id;
          return (
            <button
              key={id}
              onClick={() => setSection(id)}
              className={`flex items-center justify-between rounded-xl px-3 py-2.5 text-sm font-medium transition ${
                active
                  ? 'bg-sky-500/18 text-sky-300 ring-1 ring-sky-400/35'
                  : 'text-slate-400 hover:bg-white/[0.05] hover:text-slate-100'
              }`}
            >
              <span className="flex items-center gap-2.5">
                <Icon className="h-4 w-4" />
                {label}
              </span>
              {id === 'favorites' && favCount > 0 && (
                <span className="rounded-full bg-white/10 px-2 py-0.5 text-[10px] text-slate-200">
                  {favCount}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="mt-4 rounded-xl border border-white/[0.07] bg-white/[0.03] p-3">
        <div className="flex items-center justify-between text-[11px]">
          <span className="text-slate-400">Live Engine</span>
          <span className="font-mono font-semibold text-emerald-400">{metrics.fps} FPS</span>
        </div>
        <div className="mt-1 flex items-center justify-between text-[11px] text-slate-500">
          <span>Quality: {metrics.effectiveQuality.toUpperCase()}</span>
          <span>{metrics.frameMs} ms</span>
        </div>
      </div>
    </aside>
  );
};
