export type WallpaperCategory =
  | 'Sci-Fi'
  | 'Fantasy'
  | 'Abstract'
  | 'Space'
  | 'Nature'
  | 'Futuristic'
  | 'Relaxing';

export type QualityPreset = 'low' | 'medium' | 'high';

export type StudioSection =
  | 'home'
  | 'gallery'
  | 'preview'
  | 'customize'
  | 'performance'
  | 'favorites'
  | 'recent'
  | 'settings';

export type WallpaperId =
  | 'cyberpunk-city'
  | 'floating-island'
  | 'liquid-chrome'
  | 'deep-space'
  | 'japanese-dream'
  | 'digital-dimension'
  | 'deep-ocean'
  | 'minimalist-mountains'
  | 'orbital-machine'
  | 'cosmic-tree';

export interface GeneralWallpaperSettings {
  animationSpeed: number;
  brightness: number;
  contrast: number;
  exposure: number;
  bloomIntensity: number;
  ambientLighting: number;
  cameraMovement: number;
  particleDensity: number;
  quality: QualityPreset;
  vignette: number;
  filmGrain: number;
  chromaticAberration: number;
  mouseInteraction: boolean;
  cameraSensitivity: number;
}

export type SpecificSettingValue = number | string | boolean;
export type SpecificWallpaperSettings = Record<string, SpecificSettingValue>;

export interface WallpaperControlOption {
  label: string;
  value: string;
}

export interface WallpaperControlDef {
  key: string;
  label: string;
  type: 'range' | 'color' | 'toggle' | 'select';
  defaultValue: SpecificSettingValue;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  options?: WallpaperControlOption[];
}

export interface WallpaperScene {
  createScene(): import('three').Scene;
  createCamera(aspect: number): import('three').PerspectiveCamera;
  createLights(): void;
  createObjects(): void;
  update(deltaTime: number, elapsed: number, mouse: { x: number; y: number }): void;
  applySettings(general: GeneralWallpaperSettings, specific: SpecificWallpaperSettings): void;
  dispose(): void;
}

export interface WallpaperDefinition {
  id: WallpaperId;
  code: string;
  name: string;
  subtitle: string;
  description: string;
  categories: WallpaperCategory[];
  accentColor: string;
  gradient: string;
  daytimeTag: 'day' | 'night' | 'any';
  defaultSpecific: SpecificWallpaperSettings;
  controls: WallpaperControlDef[];
  create: () => WallpaperScene;
}

export interface CustomPreset {
  id: string;
  name: string;
  wallpaperId: WallpaperId;
  createdAt: string;
  general: GeneralWallpaperSettings;
  specific: SpecificWallpaperSettings;
}

export interface SchedulerConfig {
  enabled: boolean;
  intervalMinutes: number;
  mode: 'sequence' | 'random' | 'favorites' | 'day-night' | 'playlist';
  playlist: WallpaperId[];
  dayWallpaper: WallpaperId;
  nightWallpaper: WallpaperId;
  manualOverrideUntil: number | null;
}

export interface PerformanceSettings {
  quality: QualityPreset;
  fpsLimit: 24 | 30 | 60 | 120;
  resolutionScale: number;
  autoQuality: boolean;
  pauseOnFullscreen: boolean;
  pauseWhenHidden: boolean;
  hardwareAcceleration: boolean;
}

export interface AudioSettings {
  enabled: boolean;
  volume: number;
  muted: boolean;
}

export interface AppSettings {
  theme: 'obsidian' | 'midnight' | 'slate';
  language: 'en';
  accent: string;
  startWithWindows: boolean;
  minimizeToTray: boolean;
  defaultWallpaper: WallpaperId;
  animationEnabled: boolean;
  transitionDurationSec: number;
  audio: AudioSettings;
}

export interface PerformanceMetrics {
  fps: number;
  frameMs: number;
  drawCalls: number;
  triangles: number;
  geometries: number;
  textures: number;
  effectiveQuality: QualityPreset;
  pixelRatio: number;
}

export interface DesktopHostStatus {
  running: boolean;
  paused: boolean;
  wallpaperId: WallpaperId | null;
  integrationMode: 'none' | 'native-workerw' | 'fallback-desktop' | 'browser-preview';
  message: string;
  fullscreenAppDetected: boolean;
  workerW?: string;
}

export interface ElectronWallpaperAPI {
  isElectron: true;
  platform: string;
  applyDesktopWallpaper: (payload: {
    wallpaperId: WallpaperId;
    general: GeneralWallpaperSettings;
    specific: SpecificWallpaperSettings;
    performance: PerformanceSettings;
    audio: AudioSettings;
  }) => Promise<DesktopHostStatus>;
  stopDesktopWallpaper: () => Promise<DesktopHostStatus>;
  setDesktopPaused: (paused: boolean) => Promise<DesktopHostStatus>;
  syncDesktopState: (payload: {
    wallpaperId: WallpaperId;
    general: GeneralWallpaperSettings;
    specific: SpecificWallpaperSettings;
    performance: PerformanceSettings;
    audio: AudioSettings;
  }) => Promise<void>;
  getDesktopStatus: () => Promise<DesktopHostStatus>;
  setStartWithWindows: (enabled: boolean) => Promise<boolean>;
  hideManagementWindow: () => Promise<void>;
  restoreManagementWindow: () => Promise<void>;
  onWallpaperCommand: (cb: (cmd: { type: string; payload?: unknown }) => void) => () => void;
  onStatusChanged: (cb: (status: DesktopHostStatus) => void) => () => void;
}

declare global {
  interface Window {
    wallpaperStudioAPI?: ElectronWallpaperAPI;
  }
}

export const DEFAULT_GENERAL_SETTINGS: GeneralWallpaperSettings = {
  animationSpeed: 1.0,
  brightness: 0.0,
  contrast: 1.04,
  exposure: 1.08,
  bloomIntensity: 0.55,
  ambientLighting: 1.0,
  cameraMovement: 1.0,
  particleDensity: 1.0,
  quality: 'medium',
  vignette: 0.28,
  filmGrain: 0.025,
  chromaticAberration: 0.001,
  mouseInteraction: true,
  cameraSensitivity: 1.0,
};

export const QUALITY_PRESET_CONFIG: Record<
  QualityPreset,
  { resolutionScale: number; particleMult: number; bloomScale: number; maxDpr: number; shadows: boolean }
> = {
  low: { resolutionScale: 0.72, particleMult: 0.42, bloomScale: 0.0, maxDpr: 1.0, shadows: false },
  medium: { resolutionScale: 0.9, particleMult: 0.78, bloomScale: 0.85, maxDpr: 1.5, shadows: false },
  high: { resolutionScale: 1.0, particleMult: 1.0, bloomScale: 1.15, maxDpr: 2.0, shadows: true },
};
