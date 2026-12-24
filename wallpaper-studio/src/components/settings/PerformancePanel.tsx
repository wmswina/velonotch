import React from 'react';
import { Cpu, Gauge, Layers, Zap } from 'lucide-react';
import { useWallpaperStore } from '../../stores/useWallpaperStore';
import { QualityPreset } from '../../types/wallpaper';

const QUALITY_INFO: { id: QualityPreset; title: string; detail: string }[] = [
  {
    id: 'low',
    title: 'LOW',
    detail: 'Minimal particles, reduced resolution (72%), basic lighting, zero expensive post-processing.',
  },
  {
    id: 'medium',
    title: 'MEDIUM',
    detail: 'Balanced particles (78%), crisp resolution (90%), selective bloom & tone mapping.',
  },
  {
    id: 'high',
    title: 'HIGH',
    detail: 'Full resolution, maximum particle count, dynamic bloom, film grain & chromatic aberration.',
  },
];

export const PerformancePanel: React.FC = () => {
  const perf = useWallpaperStore((s) => s.performance);
  const metrics = useWallpaperStore((s) => s.metrics);
  const setQuality = useWallpaperStore((s) => s.setQualityPreset);
  const updatePerformance = useWallpaperStore((s) => s.updatePerformance);

  return (
    <div className="flex h-full flex-col gap-5 overflow-y-auto p-6">
      <div>
        <h2 className="font-display text-xl font-bold text-white">Performance & GPU Control</h2>
        <p className="text-xs text-slate-400">
          Adaptive rendering, resource disposal, and fullscreen power throttling
        </p>
      </div>

      <div className="grid grid-cols-2 gap-4 lg:grid-cols-4">
        <div className="glass-panel rounded-2xl p-4">
          <div className="flex items-center gap-2 text-xs text-slate-400">
            <Gauge className="h-4 w-4 text-emerald-400" /> Frame Rate
          </div>
          <div className="mt-2 font-mono text-2xl font-bold text-white">{metrics.fps} FPS</div>
          <div className="text-[11px] text-slate-500">{metrics.frameMs} ms/frame</div>
        </div>
        <div className="glass-panel rounded-2xl p-4">
          <div className="flex items-center gap-2 text-xs text-slate-400">
            <Layers className="h-4 w-4 text-sky-400" /> Draw Calls
          </div>
          <div className="mt-2 font-mono text-2xl font-bold text-white">{metrics.drawCalls}</div>
          <div className="text-[11px] text-slate-500">
            {Math.round(metrics.triangles / 1000)}k triangles
          </div>
        </div>
        <div className="glass-panel rounded-2xl p-4">
          <div className="flex items-center gap-2 text-xs text-slate-400">
            <Cpu className="h-4 w-4 text-violet-400" /> GPU Memory Objects
          </div>
          <div className="mt-2 font-mono text-2xl font-bold text-white">{metrics.geometries}</div>
          <div className="text-[11px] text-slate-500">{metrics.textures} textures cached</div>
        </div>
        <div className="glass-panel rounded-2xl p-4">
          <div className="flex items-center gap-2 text-xs text-slate-400">
            <Zap className="h-4 w-4 text-amber-400" /> Pixel Ratio
          </div>
          <div className="mt-2 font-mono text-2xl font-bold text-white">{metrics.pixelRatio}x</div>
          <div className="text-[11px] text-slate-500">
            Active preset: {metrics.effectiveQuality.toUpperCase()}
          </div>
        </div>
      </div>

      <section className="glass-panel rounded-2xl p-5">
        <h3 className="text-xs font-semibold uppercase tracking-widest text-sky-300">
          Quality Presets
        </h3>
        <div className="mt-4 grid grid-cols-1 gap-3 md:grid-cols-3">
          {QUALITY_INFO.map((q) => {
            const active = perf.quality === q.id;
            return (
              <button
                key={q.id}
                onClick={() => setQuality(q.id)}
                className={`rounded-xl p-4 text-left transition ${
                  active
                    ? 'bg-sky-500/20 ring-1 ring-sky-400/50'
                    : 'bg-white/[0.04] ring-1 ring-white/[0.07] hover:bg-white/[0.08]'
                }`}
              >
                <div className="text-sm font-bold text-white">{q.title}</div>
                <p className="mt-1 text-xs text-slate-400">{q.detail}</p>
              </button>
            );
          })}
        </div>
      </section>

      <section className="glass-panel grid grid-cols-1 gap-5 rounded-2xl p-5 md:grid-cols-2">
        <div className="flex flex-col gap-3">
          <h3 className="text-xs font-semibold uppercase tracking-widest text-violet-300">
            Frame & Resolution Limits
          </h3>
          <div>
            <div className="mb-1.5 text-xs text-slate-300">FPS Cap</div>
            <div className="flex gap-2">
              {([24, 30, 60, 120] as const).map((limit) => (
                <button
                  key={limit}
                  onClick={() => updatePerformance({ fpsLimit: limit })}
                  className={`flex-1 rounded-lg py-1.5 font-mono text-xs font-medium ${
                    perf.fpsLimit === limit
                      ? 'bg-sky-500/25 text-sky-200 ring-1 ring-sky-400/45'
                      : 'bg-white/[0.05] text-slate-400 hover:bg-white/[0.1]'
                  }`}
                >
                  {limit}
                </button>
              ))}
            </div>
          </div>

          <div className="flex flex-col gap-1">
            <div className="flex justify-between text-xs">
              <span className="text-slate-300">Resolution Scale</span>
              <span className="font-mono text-slate-400">
                {Math.round(perf.resolutionScale * 100)}%
              </span>
            </div>
            <input
              type="range"
              className="studio-slider w-full"
              min={0.5}
              max={1.25}
              step={0.05}
              value={perf.resolutionScale}
              onChange={(e) => updatePerformance({ resolutionScale: parseFloat(e.target.value) })}
            />
          </div>
        </div>

        <div className="flex flex-col gap-3">
          <h3 className="text-xs font-semibold uppercase tracking-widest text-emerald-300">
            Smart Power Saving
          </h3>
          {[
            {
              key: 'autoQuality' as const,
              label: 'Auto-adjust quality based on GPU FPS',
            },
            {
              key: 'pauseOnFullscreen' as const,
              label: 'Pause wallpaper when fullscreen app is active',
            },
            {
              key: 'pauseWhenHidden' as const,
              label: 'Reduce rendering when window is hidden',
            },
            {
              key: 'hardwareAcceleration' as const,
              label: 'Prefer hardware WebGL acceleration',
            },
          ].map((item) => (
            <label
              key={item.key}
              className="flex cursor-pointer items-center justify-between rounded-xl bg-white/[0.04] px-3 py-2.5 text-xs text-slate-200"
            >
              <span>{item.label}</span>
              <input
                type="checkbox"
                checked={perf[item.key]}
                onChange={(e) => updatePerformance({ [item.key]: e.target.checked })}
                className="h-4 w-4 accent-sky-400"
              />
            </label>
          ))}
        </div>
      </section>
    </div>
  );
};
