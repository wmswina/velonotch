import { create } from 'zustand';
import {
  AppSettings,
  CustomPreset,
  DEFAULT_GENERAL_SETTINGS,
  DesktopHostStatus,
  GeneralWallpaperSettings,
  PerformanceMetrics,
  PerformanceSettings,
  QUALITY_PRESET_CONFIG,
  QualityPreset,
  SchedulerConfig,
  SpecificWallpaperSettings,
  StudioSection,
  WallpaperId,
} from '../types/wallpaper';
import { getWallpaperById, WALLPAPER_REGISTRY } from '../wallpapers/registry';

const STORAGE_KEY = 'threejs-living-wallpaper-studio-v1';

interface PersistedState {
  activeWallpaperId: WallpaperId;
  favorites: WallpaperId[];
  recent: WallpaperId[];
  generalByWallpaper: Partial<Record<WallpaperId, GeneralWallpaperSettings>>;
  specificByWallpaper: Partial<Record<WallpaperId, SpecificWallpaperSettings>>;
  presets: CustomPreset[];
  performance: PerformanceSettings;
  scheduler: SchedulerConfig;
  appSettings: AppSettings;
}

const DEFAULT_PERFORMANCE: PerformanceSettings = {
  quality: 'medium',
  fpsLimit: 60,
  resolutionScale: 1.0,
  autoQuality: true,
  pauseOnFullscreen: true,
  pauseWhenHidden: true,
  hardwareAcceleration: true,
};

const DEFAULT_SCHEDULER: SchedulerConfig = {
  enabled: false,
  intervalMinutes: 15,
  mode: 'sequence',
  playlist: ['cyberpunk-city', 'deep-space', 'japanese-dream', 'minimalist-mountains'],
  dayWallpaper: 'floating-island',
  nightWallpaper: 'deep-space',
  manualOverrideUntil: null,
};

const DEFAULT_APP_SETTINGS: AppSettings = {
  theme: 'obsidian',
  language: 'en',
  accent: '#38bdf8',
  startWithWindows: false,
  minimizeToTray: true,
  defaultWallpaper: 'cyberpunk-city',
  animationEnabled: true,
  transitionDurationSec: 0.45,
  audio: {
    enabled: false,
    volume: 0.35,
    muted: false,
  },
};

function buildInitialGeneralMap(): Record<WallpaperId, GeneralWallpaperSettings> {
  const map = {} as Record<WallpaperId, GeneralWallpaperSettings>;
  for (const def of WALLPAPER_REGISTRY) {
    map[def.id] = { ...DEFAULT_GENERAL_SETTINGS };
  }
  return map;
}

function buildInitialSpecificMap(): Record<WallpaperId, SpecificWallpaperSettings> {
  const map = {} as Record<WallpaperId, SpecificWallpaperSettings>;
  for (const def of WALLPAPER_REGISTRY) {
    map[def.id] = { ...def.defaultSpecific };
  }
  return map;
}

function loadPersisted(): Partial<PersistedState> {
  try {
    if (typeof localStorage === 'undefined') return {};
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return {};
    return JSON.parse(raw) as Partial<PersistedState>;
  } catch {
    return {};
  }
}

function savePersisted(state: PersistedState): void {
  try {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
  } catch {
    // Ignore storage quota errors gracefully
  }
}

const persisted = loadPersisted();
const initialGeneral = buildInitialGeneralMap();
const initialSpecific = buildInitialSpecificMap();

if (persisted.generalByWallpaper) {
  for (const [k, v] of Object.entries(persisted.generalByWallpaper)) {
    if (v && k in initialGeneral) {
      initialGeneral[k as WallpaperId] = { ...DEFAULT_GENERAL_SETTINGS, ...v };
    }
  }
}
if (persisted.specificByWallpaper) {
  for (const [k, v] of Object.entries(persisted.specificByWallpaper)) {
    if (v && k in initialSpecific) {
      initialSpecific[k as WallpaperId] = { ...initialSpecific[k as WallpaperId], ...v };
    }
  }
}

export interface WallpaperStoreState {
  section: StudioSection;
  activeWallpaperId: WallpaperId;
  paused: boolean;
  fullscreenPreview: boolean;
  favorites: WallpaperId[];
  recent: WallpaperId[];
  generalByWallpaper: Record<WallpaperId, GeneralWallpaperSettings>;
  specificByWallpaper: Record<WallpaperId, SpecificWallpaperSettings>;
  presets: CustomPreset[];
  performance: PerformanceSettings;
  scheduler: SchedulerConfig;
  appSettings: AppSettings;
  metrics: PerformanceMetrics;
  desktopStatus: DesktopHostStatus;
  searchQuery: string;
  selectedCategory: string;

  setSection: (section: StudioSection) => void;
  setSearchQuery: (q: string) => void;
  setSelectedCategory: (cat: string) => void;
  selectWallpaper: (id: WallpaperId, isManual?: boolean) => void;
  togglePaused: () => void;
  setPaused: (paused: boolean) => void;
  setFullscreenPreview: (fs: boolean) => void;
  toggleFavorite: (id: WallpaperId) => void;
  updateGeneralSetting: <K extends keyof GeneralWallpaperSettings>(
    id: WallpaperId,
    key: K,
    value: GeneralWallpaperSettings[K]
  ) => void;
  updateSpecificSetting: (
    id: WallpaperId,
    key: string,
    value: number | string | boolean
  ) => void;
  resetWallpaperSettings: (id: WallpaperId) => void;
  savePreset: (name: string, wallpaperId: WallpaperId) => CustomPreset;
  loadPreset: (presetId: string) => void;
  deletePreset: (presetId: string) => void;
  setQualityPreset: (quality: QualityPreset) => void;
  updatePerformance: (patch: Partial<PerformanceSettings>) => void;
  updateScheduler: (patch: Partial<SchedulerConfig>) => void;
  updateAppSettings: (patch: Partial<AppSettings>) => void;
  updateAudioSettings: (patch: Partial<AppSettings['audio']>) => void;
  setMetrics: (metrics: PerformanceMetrics) => void;
  setDesktopStatus: (status: DesktopHostStatus) => void;
}

const persistFrom = (s: WallpaperStoreState) =>
  savePersisted({
    activeWallpaperId: s.activeWallpaperId,
    favorites: s.favorites,
    recent: s.recent,
    generalByWallpaper: s.generalByWallpaper,
    specificByWallpaper: s.specificByWallpaper,
    presets: s.presets,
    performance: s.performance,
    scheduler: s.scheduler,
    appSettings: s.appSettings,
  });

export const useWallpaperStore = create<WallpaperStoreState>((set, get) => ({
  section: 'home',
  activeWallpaperId: persisted.activeWallpaperId ?? DEFAULT_APP_SETTINGS.defaultWallpaper,
  paused: false,
  fullscreenPreview: false,
  favorites: persisted.favorites ?? ['cyberpunk-city', 'deep-space', 'japanese-dream'],
  recent: persisted.recent ?? ['cyberpunk-city', 'floating-island', 'deep-space'],
  generalByWallpaper: initialGeneral,
  specificByWallpaper: initialSpecific,
  presets: persisted.presets ?? [],
  performance: { ...DEFAULT_PERFORMANCE, ...persisted.performance },
  scheduler: { ...DEFAULT_SCHEDULER, ...persisted.scheduler },
  appSettings: {
    ...DEFAULT_APP_SETTINGS,
    ...persisted.appSettings,
    audio: { ...DEFAULT_APP_SETTINGS.audio, ...persisted.appSettings?.audio },
  },
  metrics: {
    fps: 60,
    frameMs: 16.6,
    drawCalls: 0,
    triangles: 0,
    geometries: 0,
    textures: 0,
    effectiveQuality: persisted.performance?.quality ?? 'medium',
    pixelRatio: 1,
  },
  desktopStatus: {
    running: false,
    paused: false,
    wallpaperId: null,
    integrationMode: typeof window !== 'undefined' && window.wallpaperStudioAPI ? 'none' : 'browser-preview',
    message:
      typeof window !== 'undefined' && window.wallpaperStudioAPI
        ? 'Ready to attach live 3D wallpaper behind desktop icons.'
        : 'Running in browser preview mode — launch Electron desktop app for native WorkerW hosting.',
    fullscreenAppDetected: false,
  },
  searchQuery: '',
  selectedCategory: 'All',

  setSection: (section) => set({ section }),
  setSearchQuery: (searchQuery) => set({ searchQuery }),
  setSelectedCategory: (selectedCategory) => set({ selectedCategory }),

  selectWallpaper: (id, isManual = true) =>
    set((state) => {
      const nextRecent = [id, ...state.recent.filter((r) => r !== id)].slice(0, 8);
      const nextScheduler = isManual && state.scheduler.enabled
        ? {
            ...state.scheduler,
            manualOverrideUntil: Date.now() + Math.max(5, state.scheduler.intervalMinutes) * 60_000,
          }
        : state.scheduler;
      const next = {
        ...state,
        activeWallpaperId: id,
        recent: nextRecent,
        scheduler: nextScheduler,
      };
      persistFrom(next);
      return next;
    }),

  togglePaused: () => set((s) => ({ paused: !s.paused })),
  setPaused: (paused) => set({ paused }),
  setFullscreenPreview: (fullscreenPreview) => set({ fullscreenPreview }),

  toggleFavorite: (id) =>
    set((state) => {
      const exists = state.favorites.includes(id);
      const favorites = exists
        ? state.favorites.filter((f) => f !== id)
        : [id, ...state.favorites];
      const next = { ...state, favorites };
      persistFrom(next);
      return next;
    }),

  updateGeneralSetting: (id, key, value) =>
    set((state) => {
      const generalByWallpaper = {
        ...state.generalByWallpaper,
        [id]: { ...state.generalByWallpaper[id], [key]: value },
      };
      const next = { ...state, generalByWallpaper };
      persistFrom(next);
      return next;
    }),

  updateSpecificSetting: (id, key, value) =>
    set((state) => {
      const specificByWallpaper = {
        ...state.specificByWallpaper,
        [id]: { ...state.specificByWallpaper[id], [key]: value },
      };
      const next = { ...state, specificByWallpaper };
      persistFrom(next);
      return next;
    }),

  resetWallpaperSettings: (id) =>
    set((state) => {
      const def = getWallpaperById(id);
      const next = {
        ...state,
        generalByWallpaper: {
          ...state.generalByWallpaper,
          [id]: { ...DEFAULT_GENERAL_SETTINGS },
        },
        specificByWallpaper: {
          ...state.specificByWallpaper,
          [id]: { ...def.defaultSpecific },
        },
      };
      persistFrom(next);
      return next;
    }),

  savePreset: (name, wallpaperId) => {
    const state = get();
    const preset: CustomPreset = {
      id: `preset_${Date.now()}_${Math.random().toString(36).slice(2, 7)}`,
      name: name.trim() || 'Untitled Preset',
      wallpaperId,
      createdAt: new Date().toISOString(),
      general: { ...state.generalByWallpaper[wallpaperId] },
      specific: { ...state.specificByWallpaper[wallpaperId] },
    };
    const next = { ...state, presets: [preset, ...state.presets] };
    set({ presets: next.presets });
    persistFrom(next);
    return preset;
  },

  loadPreset: (presetId) =>
    set((state) => {
      const preset = state.presets.find((p) => p.id === presetId);
      if (!preset) return state;
      const next = {
        ...state,
        activeWallpaperId: preset.wallpaperId,
        generalByWallpaper: {
          ...state.generalByWallpaper,
          [preset.wallpaperId]: { ...preset.general },
        },
        specificByWallpaper: {
          ...state.specificByWallpaper,
          [preset.wallpaperId]: { ...preset.specific },
        },
      };
      persistFrom(next);
      return next;
    }),

  deletePreset: (presetId) =>
    set((state) => {
      const presets = state.presets.filter((p) => p.id !== presetId);
      const next = { ...state, presets };
      persistFrom(next);
      return next;
    }),

  setQualityPreset: (quality) =>
    set((state) => {
      const cfg = QUALITY_PRESET_CONFIG[quality];
      const performance: PerformanceSettings = {
        ...state.performance,
        quality,
        resolutionScale: cfg.resolutionScale,
      };
      const generalByWallpaper = {
        ...state.generalByWallpaper,
        [state.activeWallpaperId]: {
          ...state.generalByWallpaper[state.activeWallpaperId],
          quality,
        },
      };
      const next = { ...state, performance, generalByWallpaper };
      persistFrom(next);
      return next;
    }),

  updatePerformance: (patch) =>
    set((state) => {
      const next = { ...state, performance: { ...state.performance, ...patch } };
      persistFrom(next);
      return next;
    }),

  updateScheduler: (patch) =>
    set((state) => {
      const next = { ...state, scheduler: { ...state.scheduler, ...patch } };
      persistFrom(next);
      return next;
    }),

  updateAppSettings: (patch) =>
    set((state) => {
      const next = { ...state, appSettings: { ...state.appSettings, ...patch } };
      persistFrom(next);
      return next;
    }),

  updateAudioSettings: (patch) =>
    set((state) => {
      const next = {
        ...state,
        appSettings: {
          ...state.appSettings,
          audio: { ...state.appSettings.audio, ...patch },
        },
      };
      persistFrom(next);
      return next;
    }),

  setMetrics: (metrics) => set({ metrics }),
  setDesktopStatus: (desktopStatus) => set({ desktopStatus }),
}));
