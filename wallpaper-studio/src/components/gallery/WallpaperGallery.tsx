import React, { useMemo } from 'react';
import { Eye, Heart, Monitor, Search } from 'lucide-react';
import { useWallpaperStore } from '../../stores/useWallpaperStore';
import { WALLPAPER_CATEGORIES, WALLPAPER_REGISTRY } from '../../wallpapers/registry';
import { getWallpaperThumbnail } from '../../wallpapers/thumbnails';
import { WallpaperId } from '../../types/wallpaper';

interface WallpaperGalleryProps {
  mode?: 'all' | 'favorites' | 'recent';
  onApplyDesktop: (id: WallpaperId) => void;
}

export const WallpaperGallery: React.FC<WallpaperGalleryProps> = ({
  mode = 'all',
  onApplyDesktop,
}) => {
  const activeId = useWallpaperStore((s) => s.activeWallpaperId);
  const favorites = useWallpaperStore((s) => s.favorites);
  const recent = useWallpaperStore((s) => s.recent);
  const searchQuery = useWallpaperStore((s) => s.searchQuery);
  const selectedCategory = useWallpaperStore((s) => s.selectedCategory);
  const setSearchQuery = useWallpaperStore((s) => s.setSearchQuery);
  const setSelectedCategory = useWallpaperStore((s) => s.setSelectedCategory);
  const selectWallpaper = useWallpaperStore((s) => s.selectWallpaper);
  const toggleFavorite = useWallpaperStore((s) => s.toggleFavorite);
  const setSection = useWallpaperStore((s) => s.setSection);

  const items = useMemo(() => {
    let base = WALLPAPER_REGISTRY;
    if (mode === 'favorites') {
      base = base.filter((w) => favorites.includes(w.id));
    } else if (mode === 'recent') {
      base = recent
        .map((id) => WALLPAPER_REGISTRY.find((w) => w.id === id))
        .filter((w): w is (typeof WALLPAPER_REGISTRY)[number] => Boolean(w));
    }
    if (selectedCategory !== 'All' && mode === 'all') {
      base = base.filter((w) => w.categories.includes(selectedCategory as never));
    }
    const q = searchQuery.trim().toLowerCase();
    if (q) {
      base = base.filter(
        (w) =>
          w.name.toLowerCase().includes(q) ||
          w.description.toLowerCase().includes(q) ||
          w.categories.some((c) => c.toLowerCase().includes(q))
      );
    }
    return base;
  }, [mode, favorites, recent, selectedCategory, searchQuery]);

  const title =
    mode === 'favorites'
      ? 'Favorite Wallpapers'
      : mode === 'recent'
        ? 'Recently Used Wallpapers'
        : '3D Wallpaper Gallery';

  return (
    <div className="flex h-full flex-col gap-5 overflow-y-auto p-6">
      <div className="flex flex-col gap-4 md:flex-row md:items-center md:justify-between">
        <div>
          <h2 className="font-display text-xl font-bold text-white">{title}</h2>
          <p className="text-xs text-slate-400">
            {items.length} independent procedural Three.js environments
          </p>
        </div>

        <div className="relative w-full md:w-72">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-slate-400" />
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="Search scenes or styles..."
            className="w-full rounded-xl border border-white/10 bg-white/[0.05] py-2 pl-9 pr-3 text-xs text-slate-100 placeholder-slate-500 outline-none focus:border-sky-400/50"
          />
        </div>
      </div>

      {mode === 'all' && (
        <div className="flex flex-wrap gap-2">
          {['All', ...WALLPAPER_CATEGORIES].map((cat) => {
            const active = selectedCategory === cat;
            return (
              <button
                key={cat}
                onClick={() => setSelectedCategory(cat)}
                className={`rounded-full px-3.5 py-1.5 text-xs font-medium transition ${
                  active
                    ? 'bg-sky-500/25 text-sky-200 ring-1 ring-sky-400/45'
                    : 'bg-white/[0.05] text-slate-400 hover:bg-white/[0.09] hover:text-slate-100'
                }`}
              >
                {cat}
              </button>
            );
          })}
        </div>
      )}

      {items.length === 0 ? (
        <div className="glass-panel flex flex-1 flex-col items-center justify-center rounded-2xl p-10 text-center">
          <p className="text-sm font-medium text-slate-300">No wallpapers match your filter.</p>
          <button
            onClick={() => {
              setSearchQuery('');
              setSelectedCategory('All');
            }}
            className="mt-3 rounded-xl bg-sky-500/20 px-4 py-1.5 text-xs font-medium text-sky-300 ring-1 ring-sky-400/35"
          >
            Reset Filters
          </button>
        </div>
      ) : (
        <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
          {items.map((item) => {
            const isFav = favorites.includes(item.id);
            const isActive = item.id === activeId;
            return (
              <article
                key={item.id}
                className={`glass-card flex flex-col overflow-hidden rounded-2xl ${
                  isActive ? 'ring-1 ring-sky-400/55' : ''
                }`}
              >
                <div className="relative aspect-video overflow-hidden">
                  <img
                    src={getWallpaperThumbnail(item.id)}
                    alt={item.name}
                    className="h-full w-full object-cover"
                  />
                  <span className="absolute left-3 top-3 rounded-full bg-obsidian-950/75 px-2.5 py-0.5 font-mono text-[10px] font-semibold text-slate-200">
                    #{item.code}
                  </span>
                  <button
                    onClick={() => toggleFavorite(item.id)}
                    aria-label={`Toggle favorite for ${item.name}`}
                    className="absolute right-3 top-3 rounded-full bg-obsidian-950/75 p-2 text-slate-300 hover:text-pink-400"
                  >
                    <Heart className={`h-4 w-4 ${isFav ? 'fill-pink-500 text-pink-500' : ''}`} />
                  </button>
                </div>

                <div className="flex flex-1 flex-col p-4">
                  <div className="flex items-start justify-between gap-2">
                    <div>
                      <h3 className="text-sm font-semibold text-white">{item.name}</h3>
                      <p className="text-[11px] text-slate-400">{item.subtitle}</p>
                    </div>
                    <span
                      className="mt-1 h-2.5 w-2.5 shrink-0 rounded-full"
                      style={{ backgroundColor: item.accentColor }}
                    />
                  </div>
                  <p className="mt-2 line-clamp-2 text-xs text-slate-400">{item.description}</p>
                  <div className="mt-3 flex flex-wrap gap-1">
                    {item.categories.map((c) => (
                      <span
                        key={c}
                        className="rounded-md bg-white/[0.06] px-2 py-0.5 text-[10px] text-slate-300"
                      >
                        {c}
                      </span>
                    ))}
                  </div>
                  <div className="mt-4 flex gap-2 pt-1">
                    <button
                      onClick={() => {
                        selectWallpaper(item.id);
                        setSection('preview');
                      }}
                      className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-xl bg-white/[0.07] py-2 text-xs font-medium text-slate-100 hover:bg-white/[0.12]"
                    >
                      <Eye className="h-3.5 w-3.5" />
                      Preview
                    </button>
                    <button
                      onClick={() => {
                        selectWallpaper(item.id);
                        onApplyDesktop(item.id);
                      }}
                      className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-xl bg-sky-500/25 py-2 text-xs font-semibold text-sky-200 ring-1 ring-sky-400/40 hover:bg-sky-500/35"
                    >
                      <Monitor className="h-3.5 w-3.5" />
                      Apply
                    </button>
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
};
