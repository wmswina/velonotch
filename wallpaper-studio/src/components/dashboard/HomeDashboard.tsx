import React from 'react';
import { ArrowRight, Heart, Monitor, Sliders, Sparkles } from 'lucide-react';
import { useWallpaperStore } from '../../stores/useWallpaperStore';
import { getWallpaperById, WALLPAPER_CATEGORIES, WALLPAPER_REGISTRY } from '../../wallpapers/registry';
import { getWallpaperThumbnail } from '../../wallpapers/thumbnails';
import { LivePreviewStage } from '../preview/LivePreviewStage';

interface HomeDashboardProps {
  onApplyDesktop: (id?: string) => void;
}

export const HomeDashboard: React.FC<HomeDashboardProps> = ({ onApplyDesktop }) => {
  const activeId = useWallpaperStore((s) => s.activeWallpaperId);
  const recent = useWallpaperStore((s) => s.recent);
  const metrics = useWallpaperStore((s) => s.metrics);
  const favorites = useWallpaperStore((s) => s.favorites);
  const selectWallpaper = useWallpaperStore((s) => s.selectWallpaper);
  const setSection = useWallpaperStore((s) => s.setSection);
  const setSelectedCategory = useWallpaperStore((s) => s.setSelectedCategory);

  const featured = getWallpaperById(activeId);

  return (
    <div className="flex h-full flex-col gap-5 overflow-y-auto p-6">
      <div className="grid grid-cols-1 gap-5 xl:grid-cols-3">
        <div className="relative h-72 overflow-hidden rounded-2xl xl:col-span-2">
          <LivePreviewStage compact />
          <div className="pointer-events-none absolute inset-x-0 bottom-0 bg-gradient-to-t from-obsidian-950/90 via-obsidian-950/35 to-transparent p-5">
            <div className="flex items-center gap-2 text-[11px] font-semibold uppercase tracking-widest text-sky-300">
              <Sparkles className="h-3.5 w-3.5" />
              Featured Environment · #{featured.code}
            </div>
            <h2 className="mt-1 font-display text-2xl font-bold text-white">{featured.name}</h2>
            <p className="mt-1 max-w-xl text-xs text-slate-300">{featured.description}</p>
            <div className="pointer-events-auto mt-3 flex flex-wrap gap-2">
              <button
                onClick={() => onApplyDesktop(featured.id)}
                className="inline-flex items-center gap-1.5 rounded-xl bg-sky-500/30 px-4 py-2 text-xs font-semibold text-white ring-1 ring-sky-400/50 hover:bg-sky-500/40"
              >
                <Monitor className="h-3.5 w-3.5" />
                Set as Wallpaper
              </button>
              <button
                onClick={() => setSection('customize')}
                className="inline-flex items-center gap-1.5 rounded-xl bg-white/10 px-4 py-2 text-xs font-medium text-slate-100 ring-1 ring-white/15 hover:bg-white/15"
              >
                <Sliders className="h-3.5 w-3.5" />
                Customize Scene
              </button>
            </div>
          </div>
        </div>

        <div className="glass-panel flex flex-col justify-between rounded-2xl p-5">
          <div>
            <h3 className="text-xs font-semibold uppercase tracking-widest text-slate-400">
              Studio Overview
            </h3>
            <div className="mt-4 grid grid-cols-2 gap-3">
              <div className="rounded-xl bg-white/[0.04] p-3 ring-1 ring-white/[0.06]">
                <div className="text-[11px] text-slate-400">Environments</div>
                <div className="mt-1 font-display text-2xl font-bold text-white">
                  {WALLPAPER_REGISTRY.length}
                </div>
              </div>
              <div className="rounded-xl bg-white/[0.04] p-3 ring-1 ring-white/[0.06]">
                <div className="text-[11px] text-slate-400">Favorites</div>
                <div className="mt-1 flex items-center gap-1.5 font-display text-2xl font-bold text-pink-300">
                  <Heart className="h-4 w-4 fill-pink-400 text-pink-400" />
                  {favorites.length}
                </div>
              </div>
              <div className="rounded-xl bg-white/[0.04] p-3 ring-1 ring-white/[0.06]">
                <div className="text-[11px] text-slate-400">Frame Rate</div>
                <div className="mt-1 font-mono text-xl font-bold text-emerald-400">
                  {metrics.fps} <span className="text-xs font-normal text-slate-400">FPS</span>
                </div>
              </div>
              <div className="rounded-xl bg-white/[0.04] p-3 ring-1 ring-white/[0.06]">
                <div className="text-[11px] text-slate-400">Quality Mode</div>
                <div className="mt-1 text-lg font-bold uppercase text-sky-300">
                  {metrics.effectiveQuality}
                </div>
              </div>
            </div>
          </div>

          <div className="mt-4">
            <div className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
              Browse Categories
            </div>
            <div className="flex flex-wrap gap-1.5">
              {WALLPAPER_CATEGORIES.map((cat) => (
                <button
                  key={cat}
                  onClick={() => {
                    setSelectedCategory(cat);
                    setSection('gallery');
                  }}
                  className="rounded-full bg-white/[0.06] px-2.5 py-1 text-[11px] font-medium text-slate-300 hover:bg-sky-500/25 hover:text-sky-200"
                >
                  {cat}
                </button>
              ))}
            </div>
          </div>
        </div>
      </div>

      <div>
        <div className="mb-3 flex items-center justify-between">
          <h3 className="text-sm font-semibold text-white">Recently Used Wallpapers</h3>
          <button
            onClick={() => setSection('gallery')}
            className="inline-flex items-center gap-1 text-xs font-medium text-sky-300 hover:text-sky-200"
          >
            View all 10 scenes <ArrowRight className="h-3.5 w-3.5" />
          </button>
        </div>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
          {recent.slice(0, 4).map((id) => {
            const item = getWallpaperById(id);
            const active = id === activeId;
            return (
              <button
                key={id}
                onClick={() => selectWallpaper(id)}
                className={`glass-card group overflow-hidden rounded-2xl text-left ${
                  active ? 'ring-1 ring-sky-400/50' : ''
                }`}
              >
                <div className="relative aspect-video overflow-hidden">
                  <img
                    src={getWallpaperThumbnail(item.id)}
                    alt={item.name}
                    className="h-full w-full object-cover transition duration-500 group-hover:scale-105"
                  />
                  <span className="absolute left-2.5 top-2.5 rounded-full bg-obsidian-950/75 px-2 py-0.5 font-mono text-[10px] text-slate-200">
                    #{item.code}
                  </span>
                </div>
                <div className="p-3">
                  <div className="text-sm font-semibold text-white">{item.name}</div>
                  <div className="text-[11px] text-slate-400">{item.subtitle}</div>
                </div>
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
};
