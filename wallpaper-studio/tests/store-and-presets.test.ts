import { beforeEach, describe, expect, it } from 'vitest';
import { useWallpaperStore } from '../src/stores/useWallpaperStore';

describe('Wallpaper Store, Persistence & Presets', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('updates active wallpaper and recent history', () => {
    const store = useWallpaperStore.getState();
    store.selectWallpaper('cosmic-tree');
    const next = useWallpaperStore.getState();
    expect(next.activeWallpaperId).toBe('cosmic-tree');
    expect(next.recent[0]).toBe('cosmic-tree');
  });

  it('toggles favorites reliably', () => {
    const store = useWallpaperStore.getState();
    const had = store.favorites.includes('liquid-chrome');
    store.toggleFavorite('liquid-chrome');
    expect(useWallpaperStore.getState().favorites.includes('liquid-chrome')).toBe(!had);
    store.toggleFavorite('liquid-chrome');
    expect(useWallpaperStore.getState().favorites.includes('liquid-chrome')).toBe(had);
  });

  it('saves, loads, and deletes custom presets', () => {
    const store = useWallpaperStore.getState();
    store.updateSpecificSetting('deep-space', 'nebulaIntensity', 1.4);
    store.updateGeneralSetting('deep-space', 'bloomIntensity', 1.1);
    const preset = store.savePreset('Vivid Nebula', 'deep-space');

    store.resetWallpaperSettings('deep-space');
    expect(useWallpaperStore.getState().specificByWallpaper['deep-space'].nebulaIntensity).toBe(0.9);

    useWallpaperStore.getState().loadPreset(preset.id);
    expect(useWallpaperStore.getState().specificByWallpaper['deep-space'].nebulaIntensity).toBe(1.4);
    expect(useWallpaperStore.getState().generalByWallpaper['deep-space'].bloomIntensity).toBe(1.1);

    useWallpaperStore.getState().deletePreset(preset.id);
    expect(useWallpaperStore.getState().presets.some((p) => p.id === preset.id)).toBe(false);
  });

  it('applies LOW / MEDIUM / HIGH performance quality presets', () => {
    const store = useWallpaperStore.getState();
    store.setQualityPreset('low');
    expect(useWallpaperStore.getState().performance.quality).toBe('low');
    expect(useWallpaperStore.getState().performance.resolutionScale).toBeLessThan(0.8);

    store.setQualityPreset('high');
    expect(useWallpaperStore.getState().performance.quality).toBe('high');
    expect(useWallpaperStore.getState().performance.resolutionScale).toBe(1.0);
  });

  it('keeps ambient audio disabled by default', () => {
    expect(useWallpaperStore.getState().appSettings.audio.enabled).toBe(false);
  });
});
