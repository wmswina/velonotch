import { SchedulerConfig, WallpaperId } from '../types/wallpaper';
import { WALLPAPER_REGISTRY } from '../wallpapers/registry';

export interface SchedulerPickInput {
  config: SchedulerConfig;
  currentId: WallpaperId;
  favorites: WallpaperId[];
  now?: Date;
  randomFn?: () => number;
}

export function isManualOverrideActive(config: SchedulerConfig, nowMs = Date.now()): boolean {
  return config.manualOverrideUntil !== null && nowMs < config.manualOverrideUntil;
}

export function pickNextWallpaper(input: SchedulerPickInput): WallpaperId | null {
  const { config, currentId, favorites, now = new Date(), randomFn = Math.random } = input;
  if (!config.enabled) return null;
  if (isManualOverrideActive(config, now.getTime())) return null;

  const allIds = WALLPAPER_REGISTRY.map((w) => w.id);

  if (config.mode === 'day-night') {
    const hour = now.getHours();
    const isDay = hour >= 6 && hour < 18;
    return isDay ? config.dayWallpaper : config.nightWallpaper;
  }

  let pool: WallpaperId[] = allIds;
  if (config.mode === 'favorites') {
    pool = favorites.length > 0 ? favorites : allIds;
  } else if (config.mode === 'playlist') {
    pool = config.playlist.length > 0 ? config.playlist : allIds;
  }

  if (pool.length === 1) return pool[0];

  if (config.mode === 'random') {
    const candidates = pool.filter((id) => id !== currentId);
    const idx = Math.floor(randomFn() * candidates.length);
    return candidates[Math.max(0, Math.min(idx, candidates.length - 1))];
  }

  const curIdx = pool.indexOf(currentId);
  return pool[(curIdx + 1) % pool.length];
}
