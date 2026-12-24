import { WallpaperCategory, WallpaperDefinition, WallpaperId } from '../types/wallpaper';
import { CyberpunkCityWallpaper } from './cyberpunk/CyberpunkCityWallpaper';
import { FloatingIslandWallpaper } from './floating-island/FloatingIslandWallpaper';
import { LiquidChromeWallpaper } from './liquid-chrome/LiquidChromeWallpaper';
import { DeepSpaceWallpaper } from './deep-space/DeepSpaceWallpaper';
import { JapaneseDreamWallpaper } from './japanese-dream/JapaneseDreamWallpaper';
import { DigitalDimensionWallpaper } from './digital-dimension/DigitalDimensionWallpaper';
import { DeepOceanWallpaper } from './deep-ocean/DeepOceanWallpaper';
import { MinimalistMountainsWallpaper } from './minimalist-mountains/MinimalistMountainsWallpaper';
import { OrbitalMachineWallpaper } from './orbital-machine/OrbitalMachineWallpaper';
import { CosmicTreeWallpaper } from './cosmic-tree/CosmicTreeWallpaper';

export const WALLPAPER_CATEGORIES: WallpaperCategory[] = [
  'Sci-Fi',
  'Fantasy',
  'Abstract',
  'Space',
  'Nature',
  'Futuristic',
  'Relaxing',
];

export const WALLPAPER_REGISTRY: WallpaperDefinition[] = [
  {
    id: 'cyberpunk-city',
    code: '01',
    name: 'Cyberpunk City',
    subtitle: 'Neon metropolis in the rain',
    description:
      'Tall instanced skyscrapers with lit windows, holographic billboards, flying traffic light trails, reflective wet streets, and continuous atmospheric rain.',
    categories: ['Sci-Fi', 'Futuristic'],
    accentColor: '#00f0ff',
    gradient: 'linear-gradient(135deg, #06091e 0%, #1d1042 52%, #042b3c 100%)',
    daytimeTag: 'night',
    defaultSpecific: {
      palette: 'cyber',
      rainIntensity: 1.0,
      fogDensity: 0.022,
      vehicleSpeed: 1.0,
      buildingGlow: 1.35,
    },
    controls: [
      {
        key: 'palette',
        label: 'Neon Palette',
        type: 'select',
        defaultValue: 'cyber',
        options: [
          { label: 'Cyan / Magenta', value: 'cyber' },
          { label: 'Violet / Sky', value: 'violet' },
          { label: 'Crimson / Amber', value: 'crimson' },
        ],
      },
      { key: 'rainIntensity', label: 'Rain Intensity', type: 'range', min: 0.2, max: 1.5, step: 0.05, defaultValue: 1.0 },
      { key: 'fogDensity', label: 'Fog Density', type: 'range', min: 0.008, max: 0.045, step: 0.002, defaultValue: 0.022 },
      { key: 'vehicleSpeed', label: 'Vehicle Speed', type: 'range', min: 0.2, max: 2.2, step: 0.1, defaultValue: 1.0 },
      { key: 'buildingGlow', label: 'Building Glow', type: 'range', min: 0.4, max: 2.2, step: 0.05, defaultValue: 1.35 },
    ],
    create: () => new CyberpunkCityWallpaper(),
  },
  {
    id: 'floating-island',
    code: '02',
    name: 'Floating Island',
    subtitle: 'Sky sanctuary & cascading waterfall',
    description:
      'Sculpted floating rock mass with emerald trees, satellite boulders, animated waterfall mist, drifting clouds, soaring birds, and warm volumetric sunbeams.',
    categories: ['Fantasy', 'Nature', 'Relaxing'],
    accentColor: '#34d399',
    gradient: 'linear-gradient(135deg, #102a46 0%, #1b4d62 55%, #234e52 100%)',
    daytimeTag: 'day',
    defaultSpecific: {
      skyColor: '#1e3a5f',
      cloudDensity: 1.0,
      waterfallIntensity: 1.0,
      sunWarmth: 0.7,
    },
    controls: [
      { key: 'skyColor', label: 'Sky Color', type: 'color', defaultValue: '#1e3a5f' },
      { key: 'cloudDensity', label: 'Cloud Density', type: 'range', min: 0.2, max: 1.0, step: 0.05, defaultValue: 1.0 },
      { key: 'waterfallIntensity', label: 'Waterfall Flow', type: 'range', min: 0.3, max: 1.5, step: 0.05, defaultValue: 1.0 },
      { key: 'sunWarmth', label: 'Sunlight Warmth', type: 'range', min: 0.0, max: 1.0, step: 0.05, defaultValue: 0.7 },
    ],
    create: () => new FloatingIslandWallpaper(),
  },
  {
    id: 'liquid-chrome',
    code: '03',
    name: 'Liquid Chrome',
    subtitle: 'Iridescent morphing metal sculpture',
    description:
      'High-subdivision organic GLSL noise-deformed liquid chrome with iridescent Fresnel reflections and orbiting studio spheres.',
    categories: ['Abstract', 'Futuristic'],
    accentColor: '#c084fc',
    gradient: 'linear-gradient(135deg, #070912 0%, #1f2438 48%, #2e1846 100%)',
    daytimeTag: 'any',
    defaultSpecific: {
      chromeTint: '#dce8f8',
      iridescence: 0.65,
      morphSpeed: 1.0,
      amplitude: 0.48,
    },
    controls: [
      { key: 'chromeTint', label: 'Chrome Tint', type: 'color', defaultValue: '#dce8f8' },
      { key: 'iridescence', label: 'Iridescence', type: 'range', min: 0.0, max: 1.0, step: 0.05, defaultValue: 0.65 },
      { key: 'morphSpeed', label: 'Morph Speed', type: 'range', min: 0.2, max: 2.2, step: 0.1, defaultValue: 1.0 },
      { key: 'amplitude', label: 'Deformation', type: 'range', min: 0.15, max: 0.9, step: 0.03, defaultValue: 0.48 },
    ],
    create: () => new LiquidChromeWallpaper(),
  },
  {
    id: 'deep-space',
    code: '04',
    name: 'Deep Space',
    subtitle: 'Ringed giant inside an animated nebula',
    description:
      'Procedural gas giant with atmospheric halo, multi-band particle rings, custom GLSL FBM nebula skybox, asteroid belt, moon, and twinkling starfield.',
    categories: ['Space', 'Sci-Fi', 'Relaxing'],
    accentColor: '#60a5fa',
    gradient: 'linear-gradient(135deg, #02040a 0%, #0e1e48 52%, #2c1654 100%)',
    daytimeTag: 'night',
    defaultSpecific: {
      planetColor: '#38bdf8',
      nebulaIntensity: 0.9,
      starDensity: 1.0,
      orbitSpeed: 1.0,
      cameraDistance: 19,
    },
    controls: [
      { key: 'planetColor', label: 'Planet Color', type: 'color', defaultValue: '#38bdf8' },
      { key: 'nebulaIntensity', label: 'Nebula Intensity', type: 'range', min: 0.2, max: 1.5, step: 0.05, defaultValue: 0.9 },
      { key: 'starDensity', label: 'Star Density', type: 'range', min: 0.2, max: 1.0, step: 0.05, defaultValue: 1.0 },
      { key: 'orbitSpeed', label: 'Orbital Speed', type: 'range', min: 0.2, max: 2.4, step: 0.1, defaultValue: 1.0 },
      { key: 'cameraDistance', label: 'Camera Distance', type: 'range', min: 13, max: 28, step: 0.5, defaultValue: 19 },
    ],
    create: () => new DeepSpaceWallpaper(),
  },
  {
    id: 'japanese-dream',
    code: '05',
    name: 'Japanese Dream',
    subtitle: 'Moonlit torii & drifting sakura',
    description:
      'Vermilion torii gate above a custom GLSL moonlit water plane framed by swaying sakura trees, warm stone lanterns, and falling blossom petals.',
    categories: ['Fantasy', 'Nature', 'Relaxing'],
    accentColor: '#f472b6',
    gradient: 'linear-gradient(135deg, #0a0c20 0%, #2b1433 55%, #172038 100%)',
    daytimeTag: 'night',
    defaultSpecific: {
      moonColor: '#fde68a',
      petalDensity: 1.0,
      rippleSpeed: 1.0,
      lanternGlow: 1.2,
    },
    controls: [
      { key: 'moonColor', label: 'Moon Tint', type: 'color', defaultValue: '#fde68a' },
      { key: 'petalDensity', label: 'Petal Density', type: 'range', min: 0.2, max: 1.0, step: 0.05, defaultValue: 1.0 },
      { key: 'rippleSpeed', label: 'Water Ripples', type: 'range', min: 0.2, max: 2.0, step: 0.1, defaultValue: 1.0 },
      { key: 'lanternGlow', label: 'Lantern Glow', type: 'range', min: 0.4, max: 2.0, step: 0.1, defaultValue: 1.2 },
    ],
    create: () => new JapaneseDreamWallpaper(),
  },
  {
    id: 'digital-dimension',
    code: '06',
    name: 'Digital Dimension',
    subtitle: 'Infinite GLSL cyber tunnel',
    description:
      'Hypnotic neon perspective grid tunnel with pulsing hexagonal rings, rotating wireframe polyhedra, and high-speed data particle streams.',
    categories: ['Sci-Fi', 'Abstract', 'Futuristic'],
    accentColor: '#22d3ee',
    gradient: 'linear-gradient(135deg, #030714 0%, #06283d 48%, #2e1065 100%)',
    daytimeTag: 'night',
    defaultSpecific: {
      colorA: '#00f0ff',
      colorB: '#a855f7',
      tunnelSpeed: 1.0,
      gridIntensity: 1.25,
    },
    controls: [
      { key: 'colorA', label: 'Primary Neon', type: 'color', defaultValue: '#00f0ff' },
      { key: 'colorB', label: 'Secondary Neon', type: 'color', defaultValue: '#a855f7' },
      { key: 'tunnelSpeed', label: 'Tunnel Speed', type: 'range', min: 0.2, max: 2.5, step: 0.1, defaultValue: 1.0 },
      { key: 'gridIntensity', label: 'Grid Intensity', type: 'range', min: 0.4, max: 2.0, step: 0.05, defaultValue: 1.25 },
    ],
    create: () => new DigitalDimensionWallpaper(),
  },
  {
    id: 'deep-ocean',
    code: '07',
    name: 'Deep Ocean',
    subtitle: 'Bioluminescent abyss & coral reef',
    description:
      'Pulsating glowing jellyfish, instanced schooling fish, swaying kelp forests, radiant coral formations, rising bubbles, and filtered sun shafts.',
    categories: ['Nature', 'Relaxing', 'Fantasy'],
    accentColor: '#2dd4bf',
    gradient: 'linear-gradient(135deg, #021121 0%, #05334e 54%, #064e4b 100%)',
    daytimeTag: 'day',
    defaultSpecific: {
      waterColor: '#031d33',
      jellyGlow: '#22d3ee',
      rayIntensity: 0.9,
      fishSpeed: 1.0,
    },
    controls: [
      { key: 'waterColor', label: 'Ocean Depth Color', type: 'color', defaultValue: '#031d33' },
      { key: 'jellyGlow', label: 'Jellyfish Glow', type: 'color', defaultValue: '#22d3ee' },
      { key: 'rayIntensity', label: 'Light Rays', type: 'range', min: 0.2, max: 1.6, step: 0.05, defaultValue: 0.9 },
      { key: 'fishSpeed', label: 'Fish Speed', type: 'range', min: 0.2, max: 2.2, step: 0.1, defaultValue: 1.0 },
    ],
    create: () => new DeepOceanWallpaper(),
  },
  {
    id: 'minimalist-mountains',
    code: '08',
    name: 'Minimalist Mountains',
    subtitle: 'Layered peaks & mirror lake',
    description:
      'Serene layered alpine ranges, pine shoreline silhouettes, drifting valley mist sheets, mirror water shader, and dynamic day/dusk lighting.',
    categories: ['Nature', 'Relaxing', 'Abstract'],
    accentColor: '#93c5fd',
    gradient: 'linear-gradient(135deg, #0a1628 0%, #1d3557 54%, #334e68 100%)',
    daytimeTag: 'day',
    defaultSpecific: {
      timeOfDay: 0.72,
      fogDensity: 0.02,
      palette: 'alpine',
      cloudSpeed: 1.0,
    },
    controls: [
      {
        key: 'palette',
        label: 'Atmosphere',
        type: 'select',
        defaultValue: 'alpine',
        options: [
          { label: 'Alpine Blue', value: 'alpine' },
          { label: 'Sunset Dusk', value: 'dusk' },
          { label: 'Arctic Dawn', value: 'arctic' },
        ],
      },
      { key: 'timeOfDay', label: 'Sun Elevation', type: 'range', min: 0.05, max: 0.95, step: 0.02, defaultValue: 0.72 },
      { key: 'fogDensity', label: 'Mist Density', type: 'range', min: 0.008, max: 0.04, step: 0.002, defaultValue: 0.02 },
      { key: 'cloudSpeed', label: 'Mist Drift Speed', type: 'range', min: 0.2, max: 2.2, step: 0.1, defaultValue: 1.0 },
    ],
    create: () => new MinimalistMountainsWallpaper(),
  },
  {
    id: 'orbital-machine',
    code: '09',
    name: 'Orbital Machine',
    subtitle: 'Gyroscopic relic & plasma core',
    description:
      'Central animated GLSL plasma sphere enclosed by four independently rotating metallic gyroscopic rings, mechanical nodes, and orbiting sparks.',
    categories: ['Sci-Fi', 'Futuristic', 'Abstract'],
    accentColor: '#38bdf8',
    gradient: 'linear-gradient(135deg, #040710 0%, #0f1f3d 52%, #1e293b 100%)',
    daytimeTag: 'any',
    defaultSpecific: {
      coreColor: '#38bdf8',
      ringSpeed: 1.0,
      energyPulse: 1.0,
      metalTone: '#94a3b8',
    },
    controls: [
      { key: 'coreColor', label: 'Core Energy Color', type: 'color', defaultValue: '#38bdf8' },
      { key: 'ringSpeed', label: 'Ring Speed', type: 'range', min: 0.2, max: 2.4, step: 0.1, defaultValue: 1.0 },
      { key: 'energyPulse', label: 'Energy Pulse', type: 'range', min: 0.4, max: 1.8, step: 0.05, defaultValue: 1.0 },
    ],
    create: () => new OrbitalMachineWallpaper(),
  },
  {
    id: 'cosmic-tree',
    code: '10',
    name: 'Cosmic Tree',
    subtitle: 'Bioluminescent sanctuary in the stars',
    description:
      'Floating asteroid island crowned by a radiant crystalline tree, levitating faceted shards, spiraling firefly particles, and deep cosmic starfield.',
    categories: ['Fantasy', 'Space', 'Relaxing'],
    accentColor: '#a78bfa',
    gradient: 'linear-gradient(135deg, #050416 0%, #241046 54%, #0c2b4e 100%)',
    daytimeTag: 'night',
    defaultSpecific: {
      treeGlow: '#38bdf8',
      crystalColor: '#c084fc',
      magicIntensity: 1.0,
      orbitSpeed: 1.0,
    },
    controls: [
      { key: 'treeGlow', label: 'Tree Glow', type: 'color', defaultValue: '#38bdf8' },
      { key: 'crystalColor', label: 'Crystal Color', type: 'color', defaultValue: '#c084fc' },
      { key: 'magicIntensity', label: 'Magic Intensity', type: 'range', min: 0.4, max: 1.8, step: 0.05, defaultValue: 1.0 },
      { key: 'orbitSpeed', label: 'Orbit Speed', type: 'range', min: 0.2, max: 2.2, step: 0.1, defaultValue: 1.0 },
    ],
    create: () => new CosmicTreeWallpaper(),
  },
];

export function getWallpaperById(id: WallpaperId): WallpaperDefinition {
  return WALLPAPER_REGISTRY.find((w) => w.id === id) ?? WALLPAPER_REGISTRY[0];
}
