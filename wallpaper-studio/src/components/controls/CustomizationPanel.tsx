import React, { useState } from 'react';
import { RotateCcw, Save, Trash2 } from 'lucide-react';
import { useWallpaperStore } from '../../stores/useWallpaperStore';
import { getWallpaperById } from '../../wallpapers/registry';
import { LivePreviewStage } from '../preview/LivePreviewStage';
import { GeneralWallpaperSettings } from '../../types/wallpaper';

const GENERAL_SLIDERS: {
  key: keyof GeneralWallpaperSettings;
  label: string;
  min: number;
  max: number;
  step: number;
}[] = [
  { key: 'animationSpeed', label: 'Animation Speed', min: 0.1, max: 2.5, step: 0.05 },
  { key: 'exposure', label: 'Exposure', min: 0.5, max: 1.8, step: 0.05 },
  { key: 'brightness', label: 'Brightness', min: -0.3, max: 0.3, step: 0.02 },
  { key: 'contrast', label: 'Contrast', min: 0.7, max: 1.5, step: 0.02 },
  { key: 'bloomIntensity', label: 'Bloom Intensity', min: 0.0, max: 1.5, step: 0.05 },
  { key: 'ambientLighting', label: 'Ambient Lighting', min: 0.2, max: 1.8, step: 0.05 },
  { key: 'cameraMovement', label: 'Camera Movement', min: 0.0, max: 2.0, step: 0.05 },
  { key: 'particleDensity', label: 'Particle Density', min: 0.2, max: 1.0, step: 0.05 },
  { key: 'vignette', label: 'Vignette', min: 0.0, max: 0.85, step: 0.05 },
  { key: 'filmGrain', label: 'Film Grain', min: 0.0, max: 0.08, step: 0.005 },
  { key: 'chromaticAberration', label: 'Chromatic Aberration', min: 0.0, max: 0.004, step: 0.0005 },
  { key: 'cameraSensitivity', label: 'Camera Sensitivity', min: 0.2, max: 2.0, step: 0.1 },
];

export const CustomizationPanel: React.FC = () => {
  const activeId = useWallpaperStore((s) => s.activeWallpaperId);
  const general = useWallpaperStore((s) => s.generalByWallpaper[activeId]);
  const specific = useWallpaperStore((s) => s.specificByWallpaper[activeId]);
  const presets = useWallpaperStore((s) => s.presets.filter((p) => p.wallpaperId === activeId));
  const updateGeneral = useWallpaperStore((s) => s.updateGeneralSetting);
  const updateSpecific = useWallpaperStore((s) => s.updateSpecificSetting);
  const resetSettings = useWallpaperStore((s) => s.resetWallpaperSettings);
  const savePreset = useWallpaperStore((s) => s.savePreset);
  const loadPreset = useWallpaperStore((s) => s.loadPreset);
  const deletePreset = useWallpaperStore((s) => s.deletePreset);
  const [presetName, setPresetName] = useState('');

  const def = getWallpaperById(activeId);

  const handleSavePreset = () => {
    const label = presetName.trim() || `${def.name} Custom`;
    savePreset(label, activeId);
    setPresetName('');
  };

  return (
    <div className="grid h-full grid-cols-1 gap-5 overflow-hidden p-5 lg:grid-cols-3">
      <div className="h-72 lg:col-span-2 lg:h-full">
        <LivePreviewStage />
      </div>

      <aside className="glass-panel flex flex-col gap-5 overflow-y-auto rounded-2xl p-5">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-sm font-bold text-white">Customize · {def.name}</h2>
            <p className="text-[11px] text-slate-400">Real-time shader & scene parameters</p>
          </div>
          <button
            onClick={() => resetSettings(activeId)}
            className="inline-flex items-center gap-1 rounded-lg bg-white/[0.06] px-2.5 py-1.5 text-[11px] font-medium text-slate-300 hover:bg-white/[0.12]"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            Reset
          </button>
        </div>

        <section>
          <h3 className="mb-3 text-[11px] font-semibold uppercase tracking-widest text-sky-300">
            Scene Specific Controls
          </h3>
          <div className="flex flex-col gap-3">
            {def.controls.map((ctrl) => {
              const val = specific[ctrl.key] ?? ctrl.defaultValue;
              if (ctrl.type === 'color') {
                return (
                  <label key={ctrl.key} className="flex items-center justify-between text-xs text-slate-300">
                    <span>{ctrl.label}</span>
                    <input
                      type="color"
                      value={String(val)}
                      onChange={(e) => updateSpecific(activeId, ctrl.key, e.target.value)}
                      className="h-7 w-12 cursor-pointer rounded border border-white/15 bg-transparent"
                    />
                  </label>
                );
              }
              if (ctrl.type === 'select' && ctrl.options) {
                return (
                  <label key={ctrl.key} className="flex flex-col gap-1 text-xs text-slate-300">
                    <span>{ctrl.label}</span>
                    <select
                      value={String(val)}
                      onChange={(e) => updateSpecific(activeId, ctrl.key, e.target.value)}
                      className="rounded-lg border border-white/10 bg-obsidian-900 px-2.5 py-1.5 text-xs text-slate-100 outline-none focus:border-sky-400/50"
                    >
                      {ctrl.options.map((opt) => (
                        <option key={opt.value} value={opt.value}>
                          {opt.label}
                        </option>
                      ))}
                    </select>
                  </label>
                );
              }
              if (ctrl.type === 'toggle') {
                return (
                  <label key={ctrl.key} className="flex items-center justify-between text-xs text-slate-300">
                    <span>{ctrl.label}</span>
                    <input
                      type="checkbox"
                      checked={Boolean(val)}
                      onChange={(e) => updateSpecific(activeId, ctrl.key, e.target.checked)}
                      className="h-4 w-4 accent-sky-400"
                    />
                  </label>
                );
              }
              return (
                <div key={ctrl.key} className="flex flex-col gap-1">
                  <div className="flex justify-between text-xs">
                    <span className="text-slate-300">{ctrl.label}</span>
                    <span className="font-mono text-slate-400">{Number(val).toFixed(2)}</span>
                  </div>
                  <input
                    type="range"
                    className="studio-slider w-full"
                    min={ctrl.min}
                    max={ctrl.max}
                    step={ctrl.step}
                    value={Number(val)}
                    onChange={(e) => updateSpecific(activeId, ctrl.key, parseFloat(e.target.value))}
                  />
                </div>
              );
            })}
          </div>
        </section>

        <section className="border-t border-white/[0.07] pt-4">
          <h3 className="mb-3 text-[11px] font-semibold uppercase tracking-widest text-violet-300">
            Visual & Post-Processing
          </h3>
          <div className="flex flex-col gap-3">
            {GENERAL_SLIDERS.map((s) => (
              <div key={s.key} className="flex flex-col gap-1">
                <div className="flex justify-between text-xs">
                  <span className="text-slate-300">{s.label}</span>
                  <span className="font-mono text-slate-400">
                    {Number(general[s.key]).toFixed(s.step < 0.01 ? 3 : 2)}
                  </span>
                </div>
                <input
                  type="range"
                  className="studio-slider w-full"
                  min={s.min}
                  max={s.max}
                  step={s.step}
                  value={Number(general[s.key])}
                  onChange={(e) =>
                    updateGeneral(activeId, s.key, parseFloat(e.target.value) as never)
                  }
                />
              </div>
            ))}
          </div>
        </section>

        <section className="border-t border-white/[0.07] pt-4">
          <h3 className="mb-3 text-[11px] font-semibold uppercase tracking-widest text-emerald-300">
            Saved Presets
          </h3>
          <div className="flex gap-2">
            <input
              type="text"
              value={presetName}
              onChange={(e) => setPresetName(e.target.value)}
              placeholder="Preset name..."
              className="flex-1 rounded-lg border border-white/10 bg-white/[0.05] px-2.5 py-1.5 text-xs text-slate-100 placeholder-slate-500 outline-none focus:border-sky-400/50"
            />
            <button
              onClick={handleSavePreset}
              className="inline-flex items-center gap-1 rounded-lg bg-emerald-500/20 px-3 py-1.5 text-xs font-medium text-emerald-300 ring-1 ring-emerald-400/35 hover:bg-emerald-500/30"
            >
              <Save className="h-3.5 w-3.5" />
              Save
            </button>
          </div>
          {presets.length > 0 && (
            <div className="mt-3 flex flex-col gap-1.5">
              {presets.map((p) => (
                <div
                  key={p.id}
                  className="flex items-center justify-between rounded-lg bg-white/[0.04] px-3 py-2 text-xs"
                >
                  <button
                    onClick={() => loadPreset(p.id)}
                    className="flex-1 text-left font-medium text-slate-200 hover:text-sky-300"
                  >
                    {p.name}
                  </button>
                  <button
                    onClick={() => deletePreset(p.id)}
                    aria-label={`Delete preset ${p.name}`}
                    className="p-1 text-slate-500 hover:text-rose-400"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              ))}
            </div>
          )}
        </section>
      </aside>
    </div>
  );
};
