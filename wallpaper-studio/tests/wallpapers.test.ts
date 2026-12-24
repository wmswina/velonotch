import { describe, expect, it } from 'vitest';
import { WALLPAPER_REGISTRY } from '../src/wallpapers/registry';
import { DEFAULT_GENERAL_SETTINGS } from '../src/types/wallpaper';
import { disposeObject3D } from '../src/engine/utils/sceneHelpers';

describe('Three.js Wallpaper Environments (All 10 Scenes)', () => {
  it('registers exactly 10 unique independent environments', () => {
    expect(WALLPAPER_REGISTRY).toHaveLength(10);
    const ids = new Set(WALLPAPER_REGISTRY.map((w) => w.id));
    expect(ids.size).toBe(10);
  });

  for (const def of WALLPAPER_REGISTRY) {
    it(`initializes, updates, applies settings, and disposes cleanly: ${def.name}`, () => {
      const instance = def.create();
      const scene = instance.createScene();
      const camera = instance.createCamera(16 / 9);
      expect(scene.isScene).toBe(true);
      expect(camera.isPerspectiveCamera).toBe(true);

      instance.createLights();
      instance.createObjects();
      instance.applySettings(DEFAULT_GENERAL_SETTINGS, def.defaultSpecific);

      expect(scene.children.length).toBeGreaterThan(0);

      // Simulate multiple animation frames & mouse parallax
      instance.update(0.016, 0.5, { x: 0.2, y: -0.1 });
      instance.update(0.032, 1.2, { x: -0.3, y: 0.25 });

      const disposed = disposeObject3D(scene);
      expect(disposed.geometries).toBeGreaterThan(0);
      expect(disposed.materials).toBeGreaterThan(0);

      instance.dispose();
    });
  }

  it('switches repeatedly across all 10 scenes without throwing or leaking references', () => {
    for (let cycle = 0; cycle < 2; cycle++) {
      for (const def of WALLPAPER_REGISTRY) {
        const inst = def.create();
        inst.createScene();
        inst.createCamera(16 / 9);
        inst.createLights();
        inst.createObjects();
        inst.applySettings(DEFAULT_GENERAL_SETTINGS, def.defaultSpecific);
        inst.update(0.016, cycle + 0.1, { x: 0, y: 0 });
        inst.dispose();
      }
    }
  });
});
