import { describe, expect, it } from 'vitest';
import { pickNextWallpaper } from '../src/services/scheduler';
import { SchedulerConfig } from '../src/types/wallpaper';

const baseConfig: SchedulerConfig = {
  enabled: true,
  intervalMinutes: 15,
  mode: 'sequence',
  playlist: ['cyberpunk-city', 'deep-space', 'cosmic-tree'],
  dayWallpaper: 'floating-island',
  nightWallpaper: 'japanese-dream',
  manualOverrideUntil: null,
};

describe('Wallpaper Scheduler', () => {
  it('returns null when disabled or manual override is active', () => {
    expect(
      pickNextWallpaper({
        config: { ...baseConfig, enabled: false },
        currentId: 'cyberpunk-city',
        favorites: [],
      })
    ).toBeNull();

    expect(
      pickNextWallpaper({
        config: { ...baseConfig, manualOverrideUntil: Date.now() + 60_000 },
        currentId: 'cyberpunk-city',
        favorites: [],
      })
    ).toBeNull();
  });

  it('rotates sequentially and wraps around playlist', () => {
    const next = pickNextWallpaper({
      config: { ...baseConfig, mode: 'playlist' },
      currentId: 'cosmic-tree',
      favorites: [],
    });
    expect(next).toBe('cyberpunk-city');
  });

  it('rotates only favorites in favorites mode', () => {
    const next = pickNextWallpaper({
      config: { ...baseConfig, mode: 'favorites' },
      currentId: 'deep-ocean',
      favorites: ['deep-ocean', 'liquid-chrome'],
    });
    expect(next).toBe('liquid-chrome');
  });

  it('picks day and night wallpapers by local hour', () => {
    expect(
      pickNextWallpaper({
        config: { ...baseConfig, mode: 'day-night' },
        currentId: 'cyberpunk-city',
        favorites: [],
        now: new Date(2026, 0, 1, 10, 0),
      })
    ).toBe('floating-island');

    expect(
      pickNextWallpaper({
        config: { ...baseConfig, mode: 'day-night' },
        currentId: 'floating-island',
        favorites: [],
        now: new Date(2026, 0, 1, 22, 0),
      })
    ).toBe('japanese-dream');
  });

  it('picks random non-repeating wallpaper in random mode', () => {
    const next = pickNextWallpaper({
      config: { ...baseConfig, mode: 'random' },
      currentId: 'cyberpunk-city',
      favorites: [],
      randomFn: () => 0.0,
    });
    expect(next).not.toBeNull();
    expect(next).not.toBe('cyberpunk-city');
  });
});
