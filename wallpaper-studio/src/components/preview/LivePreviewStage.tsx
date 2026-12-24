import React, { useEffect, useRef, useState } from 'react';
import { Maximize2, Pause, Play, RotateCcw, MousePointer, AlertTriangle } from 'lucide-react';
import { WallpaperEngine } from '../../engine/WallpaperEngine';
import { AmbientAudioEngine } from '../../engine/audio/AmbientAudioEngine';
import { getWallpaperById } from '../../wallpapers/registry';
import { useWallpaperStore } from '../../stores/useWallpaperStore';

interface LivePreviewStageProps {
  compact?: boolean;
  headless?: boolean;
}

export const LivePreviewStage: React.FC<LivePreviewStageProps> = ({
  compact = false,
  headless = false,
}) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const engineRef = useRef<WallpaperEngine | null>(null);
  const audioRef = useRef<AmbientAudioEngine | null>(null);
  const lastLoadedIdRef = useRef<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const activeId = useWallpaperStore((s) => s.activeWallpaperId);
  const paused = useWallpaperStore((s) => s.paused);
  const togglePaused = useWallpaperStore((s) => s.togglePaused);
  const general = useWallpaperStore((s) => s.generalByWallpaper[activeId]);
  const specific = useWallpaperStore((s) => s.specificByWallpaper[activeId]);
  const performance = useWallpaperStore((s) => s.performance);
  const appSettings = useWallpaperStore((s) => s.appSettings);
  const metrics = useWallpaperStore((s) => s.metrics);
  const setMetrics = useWallpaperStore((s) => s.setMetrics);
  const updateGeneral = useWallpaperStore((s) => s.updateGeneralSetting);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    const engine = new WallpaperEngine(el, general, performance, {
      onMetrics: (m) => {
        if (!headless) setMetrics(m);
      },
      onError: (msg) => setError(msg),
    });
    engineRef.current = engine;
    audioRef.current = new AmbientAudioEngine();

    return () => {
      audioRef.current?.dispose();
      audioRef.current = null;
      engine.dispose();
      engineRef.current = null;
      lastLoadedIdRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const engine = engineRef.current;
    if (!engine) return;
    const def = getWallpaperById(activeId);
    if (lastLoadedIdRef.current !== activeId) {
      lastLoadedIdRef.current = activeId;
      setError(null);
      engine.loadWallpaper(def, general, specific, headless ? 0.6 : appSettings.transitionDurationSec);
    } else {
      engine.updateSettings(general, specific, performance);
    }
    audioRef.current?.apply(appSettings.audio, def.categories);
  }, [activeId, general, specific, performance, appSettings.audio, appSettings.transitionDurationSec, headless]);

  useEffect(() => {
    engineRef.current?.setPaused(paused || !appSettings.animationEnabled);
  }, [paused, appSettings.animationEnabled]);

  const handleFullscreen = () => {
    if (!containerRef.current) return;
    if (document.fullscreenElement) {
      void document.exitFullscreen();
    } else {
      void containerRef.current.requestFullscreen();
    }
  };

  return (
    <div
      className={`relative overflow-hidden bg-obsidian-950 ${
        headless ? 'h-screen w-screen' : compact ? 'h-full w-full rounded-2xl border border-white/10' : 'h-full w-full rounded-2xl border border-white/10'
      }`}
    >
      <div ref={containerRef} className="h-full w-full" />

      {error && (
        <div className="absolute inset-0 flex items-center justify-center bg-obsidian-950/90 p-6 text-center">
          <div className="glass-panel max-w-md rounded-2xl p-5">
            <AlertTriangle className="mx-auto mb-2 h-8 w-8 text-amber-400" />
            <h3 className="text-sm font-semibold text-white">WebGL Unavailable</h3>
            <p className="mt-1 text-xs text-slate-400">{error}</p>
          </div>
        </div>
      )}

      {!headless && !error && (
        <>
          <div className="pointer-events-none absolute left-3 top-3 flex items-center gap-2 rounded-full bg-obsidian-950/70 px-3 py-1 text-[11px] font-mono text-slate-200 ring-1 ring-white/10 backdrop-blur-md">
            <span className="h-2 w-2 rounded-full bg-emerald-400" />
            <span>{metrics.fps} FPS</span>
            <span className="text-slate-500">·</span>
            <span>{metrics.drawCalls} draws</span>
            <span className="text-slate-500">·</span>
            <span>{Math.round(metrics.triangles / 1000)}k tris</span>
          </div>

          <div className="absolute bottom-3 right-3 flex items-center gap-1.5 rounded-xl bg-obsidian-950/75 p-1.5 ring-1 ring-white/10 backdrop-blur-md">
            <button
              onClick={togglePaused}
              title={paused ? 'Resume animation' : 'Pause animation'}
              className="rounded-lg p-2 text-slate-300 hover:bg-white/10 hover:text-white"
            >
              {paused ? <Play className="h-4 w-4" /> : <Pause className="h-4 w-4" />}
            </button>
            <button
              onClick={() => updateGeneral(activeId, 'mouseInteraction', !general.mouseInteraction)}
              title="Toggle mouse parallax"
              className={`rounded-lg p-2 ${
                general.mouseInteraction
                  ? 'bg-sky-500/20 text-sky-300'
                  : 'text-slate-400 hover:bg-white/10'
              }`}
            >
              <MousePointer className="h-4 w-4" />
            </button>
            <button
              onClick={() => engineRef.current?.resetCamera()}
              title="Reset camera"
              className="rounded-lg p-2 text-slate-300 hover:bg-white/10 hover:text-white"
            >
              <RotateCcw className="h-4 w-4" />
            </button>
            {!compact && (
              <button
                onClick={handleFullscreen}
                title="Fullscreen preview"
                className="rounded-lg p-2 text-slate-300 hover:bg-white/10 hover:text-white"
              >
                <Maximize2 className="h-4 w-4" />
              </button>
            )}
          </div>
        </>
      )}
    </div>
  );
};
