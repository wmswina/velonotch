import * as THREE from 'three';
import { EffectComposer } from 'three/examples/jsm/postprocessing/EffectComposer.js';
import { RenderPass } from 'three/examples/jsm/postprocessing/RenderPass.js';
import { UnrealBloomPass } from 'three/examples/jsm/postprocessing/UnrealBloomPass.js';
import { ShaderPass } from 'three/examples/jsm/postprocessing/ShaderPass.js';
import gsap from 'gsap';
import {
  GeneralWallpaperSettings,
  PerformanceMetrics,
  PerformanceSettings,
  QUALITY_PRESET_CONFIG,
  QualityPreset,
  SpecificWallpaperSettings,
  WallpaperDefinition,
  WallpaperScene,
} from '../types/wallpaper';
import { COMPOSITE_POST_SHADER } from './shaders/commonShaders';
import { checkWebGLSupport, disposeObject3D } from './utils/sceneHelpers';

export interface EngineCallbacks {
  onMetrics?: (metrics: PerformanceMetrics) => void;
  onError?: (message: string) => void;
  onAutoQualityChange?: (quality: QualityPreset) => void;
}

export class WallpaperEngine {
  private container: HTMLElement;
  private renderer: THREE.WebGLRenderer | null = null;
  private composer: EffectComposer | null = null;
  private renderPass: RenderPass | null = null;
  private bloomPass: UnrealBloomPass | null = null;
  private compositePass: ShaderPass | null = null;

  private activeWallpaper: WallpaperScene | null = null;
  private activeDef: WallpaperDefinition | null = null;
  private activeScene: THREE.Scene | null = null;
  private activeCamera: THREE.PerspectiveCamera | null = null;

  private generalSettings: GeneralWallpaperSettings;
  private specificSettings: SpecificWallpaperSettings = {};
  private performanceSettings: PerformanceSettings;
  private effectiveQuality: QualityPreset;

  private rafId: number | null = null;
  private lastTime = 0;
  private lastRenderTime = 0;
  private elapsed = 0;
  private paused = false;
  private externallyPaused = false;
  private mouse = { x: 0, y: 0, targetX: 0, targetY: 0 };
  private cameraBasePos = new THREE.Vector3();
  private disposed = false;

  private fpsFrameCount = 0;
  private fpsAccum = 0;
  private lowFpsStreak = 0;
  private highFpsStreak = 0;
  private callbacks: EngineCallbacks;

  private resizeObserver: ResizeObserver | null = null;
  private boundMouseMove: (e: MouseEvent) => void;
  private boundVisibilityChange: () => void;
  private boundContextLost: (e: Event) => void;
  private boundContextRestored: () => void;

  constructor(
    container: HTMLElement,
    general: GeneralWallpaperSettings,
    performance: PerformanceSettings,
    callbacks: EngineCallbacks = {}
  ) {
    this.container = container;
    this.generalSettings = { ...general };
    this.performanceSettings = { ...performance };
    this.effectiveQuality = performance.quality;
    this.callbacks = callbacks;

    this.boundMouseMove = (e: MouseEvent) => {
      if (!this.generalSettings.mouseInteraction) return;
      const rect = this.container.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      this.mouse.targetX = ((e.clientX - rect.left) / rect.width) * 2 - 1;
      this.mouse.targetY = -(((e.clientY - rect.top) / rect.height) * 2 - 1);
    };

    this.boundVisibilityChange = () => {
      if (this.performanceSettings.pauseWhenHidden && document.hidden) {
        this.lastTime = 0;
      }
    };

    this.boundContextLost = (e: Event) => {
      e.preventDefault();
      this.stopLoop();
      this.callbacks.onError?.('WebGL context lost — waiting for GPU recovery.');
    };

    this.boundContextRestored = () => {
      if (!this.disposed && this.activeDef) {
        this.loadWallpaper(this.activeDef, this.generalSettings, this.specificSettings, 0.2);
        this.startLoop();
      }
    };

    this.initRenderer();
  }

  private initRenderer(): void {
    const check = checkWebGLSupport();
    if (!check.supported) {
      this.callbacks.onError?.(check.reason ?? 'WebGL is unavailable on this device.');
      return;
    }

    const width = Math.max(this.container.clientWidth, 1);
    const height = Math.max(this.container.clientHeight, 1);

    try {
      const renderer = new THREE.WebGLRenderer({
        antialias: this.effectiveQuality !== 'low',
        alpha: false,
        powerPreference: 'high-performance',
        preserveDrawingBuffer: false,
      });
      renderer.outputColorSpace = THREE.SRGBColorSpace;
      renderer.toneMapping = THREE.ACESFilmicToneMapping;
      renderer.toneMappingExposure = this.generalSettings.exposure;
      renderer.shadowMap.enabled = QUALITY_PRESET_CONFIG[this.effectiveQuality].shadows;
      renderer.shadowMap.type = THREE.PCFSoftShadowMap;
      renderer.domElement.style.width = '100%';
      renderer.domElement.style.height = '100%';
      renderer.domElement.style.display = 'block';
      renderer.domElement.addEventListener('webglcontextlost', this.boundContextLost, false);
      renderer.domElement.addEventListener('webglcontextrestored', this.boundContextRestored, false);

      this.container.innerHTML = '';
      this.container.appendChild(renderer.domElement);
      this.renderer = renderer;

      this.applyPixelRatio();
      this.setupPostProcessing(width, height);

      window.addEventListener('mousemove', this.boundMouseMove, { passive: true });
      document.addEventListener('visibilitychange', this.boundVisibilityChange);

      this.resizeObserver = new ResizeObserver(() => this.handleResize());
      this.resizeObserver.observe(this.container);
    } catch (err) {
      this.callbacks.onError?.(
        `Failed to initialize Three.js renderer: ${err instanceof Error ? err.message : String(err)}`
      );
    }
  }

  private setupPostProcessing(width: number, height: number): void {
    if (!this.renderer) return;
    const composer = new EffectComposer(this.renderer);
    const renderPass = new RenderPass(new THREE.Scene(), new THREE.PerspectiveCamera());
    const bloomPass = new UnrealBloomPass(
      new THREE.Vector2(width, height),
      this.generalSettings.bloomIntensity * QUALITY_PRESET_CONFIG[this.effectiveQuality].bloomScale,
      0.55,
      0.38
    );
    const compositePass = new ShaderPass(COMPOSITE_POST_SHADER);
    composer.addPass(renderPass);
    composer.addPass(bloomPass);
    composer.addPass(compositePass);

    this.composer = composer;
    this.renderPass = renderPass;
    this.bloomPass = bloomPass;
    this.compositePass = compositePass;
  }

  private applyPixelRatio(): void {
    if (!this.renderer) return;
    const preset = QUALITY_PRESET_CONFIG[this.effectiveQuality];
    const scale = this.performanceSettings.resolutionScale * preset.resolutionScale;
    const dpr = Math.min(window.devicePixelRatio || 1, preset.maxDpr) * scale;
    const clamped = Math.max(0.5, Math.min(dpr, 2.0));
    this.renderer.setPixelRatio(clamped);
    this.composer?.setPixelRatio(clamped);
  }

  public loadWallpaper(
    def: WallpaperDefinition,
    general: GeneralWallpaperSettings,
    specific: SpecificWallpaperSettings,
    transitionDurationSec = 0.45
  ): void {
    if (this.disposed || !this.renderer) return;

    this.generalSettings = { ...general };
    this.specificSettings = { ...def.defaultSpecific, ...specific };

    const performSwap = () => {
      if (this.disposed) return;
      this.disposeActiveScene();

      const instance = def.create();
      const scene = instance.createScene();
      const aspect = Math.max(this.container.clientWidth, 1) / Math.max(this.container.clientHeight, 1);
      const camera = instance.createCamera(aspect);
      instance.createLights();
      instance.createObjects();
      instance.applySettings(this.effectiveGeneralSettings(), this.specificSettings);

      this.activeWallpaper = instance;
      this.activeDef = def;
      this.activeScene = scene;
      this.activeCamera = camera;
      this.cameraBasePos.copy(camera.position);

      if (this.renderPass) {
        this.renderPass.scene = scene;
        this.renderPass.camera = camera;
      }

      this.syncRendererEffects();
      this.startLoop();

      if (this.compositePass && transitionDurationSec > 0.05) {
        gsap.fromTo(
          this.compositePass.uniforms.uFade,
          { value: 0.0 },
          { value: 1.0, duration: transitionDurationSec, ease: 'power2.out' }
        );
      } else if (this.compositePass) {
        this.compositePass.uniforms.uFade.value = 1.0;
      }
    };

    if (this.activeScene && this.compositePass && transitionDurationSec > 0.05) {
      gsap.killTweensOf(this.compositePass.uniforms.uFade);
      gsap.to(this.compositePass.uniforms.uFade, {
        value: 0.0,
        duration: Math.min(transitionDurationSec * 0.45, 0.25),
        ease: 'power2.in',
        onComplete: performSwap,
      });
    } else {
      performSwap();
    }
  }

  private effectiveGeneralSettings(): GeneralWallpaperSettings {
    const preset = QUALITY_PRESET_CONFIG[this.effectiveQuality];
    return {
      ...this.generalSettings,
      quality: this.effectiveQuality,
      particleDensity: this.generalSettings.particleDensity * preset.particleMult,
    };
  }

  public updateSettings(
    general: GeneralWallpaperSettings,
    specific: SpecificWallpaperSettings,
    performance: PerformanceSettings
  ): void {
    const qualityChanged = performance.quality !== this.performanceSettings.quality;
    this.generalSettings = { ...general };
    this.specificSettings = { ...specific };
    this.performanceSettings = { ...performance };
    if (qualityChanged) {
      this.effectiveQuality = performance.quality;
    }

    this.applyPixelRatio();
    this.syncRendererEffects();
    this.activeWallpaper?.applySettings(this.effectiveGeneralSettings(), this.specificSettings);
  }

  private syncRendererEffects(): void {
    if (!this.renderer) return;
    const preset = QUALITY_PRESET_CONFIG[this.effectiveQuality];
    this.renderer.toneMappingExposure = this.generalSettings.exposure;
    this.renderer.shadowMap.enabled = preset.shadows;

    if (this.bloomPass) {
      const strength = this.generalSettings.bloomIntensity * preset.bloomScale;
      this.bloomPass.enabled = strength > 0.02;
      this.bloomPass.strength = strength;
    }
    if (this.compositePass) {
      this.compositePass.uniforms.uBrightness.value = this.generalSettings.brightness;
      this.compositePass.uniforms.uContrast.value = this.generalSettings.contrast;
      this.compositePass.uniforms.uVignette.value = this.generalSettings.vignette;
      this.compositePass.uniforms.uGrain.value =
        this.effectiveQuality === 'low' ? 0.0 : this.generalSettings.filmGrain;
      this.compositePass.uniforms.uChromatic.value =
        this.effectiveQuality === 'high' ? this.generalSettings.chromaticAberration : 0.0;
    }
  }

  public setPaused(paused: boolean): void {
    this.paused = paused;
  }

  public setExternallyPaused(paused: boolean): void {
    this.externallyPaused = paused;
  }

  public resetCamera(): void {
    if (!this.activeCamera) return;
    this.mouse.targetX = 0;
    this.mouse.targetY = 0;
    gsap.to(this.activeCamera.position, {
      x: this.cameraBasePos.x,
      y: this.cameraBasePos.y,
      z: this.cameraBasePos.z,
      duration: 0.7,
      ease: 'power3.out',
    });
  }

  public handleResize(): void {
    if (!this.renderer || !this.activeCamera) return;
    const width = Math.max(this.container.clientWidth, 1);
    const height = Math.max(this.container.clientHeight, 1);
    this.activeCamera.aspect = width / height;
    this.activeCamera.updateProjectionMatrix();
    this.renderer.setSize(width, height, false);
    this.composer?.setSize(width, height);
    this.bloomPass?.setSize(width, height);
    this.applyPixelRatio();
  }

  private startLoop(): void {
    if (this.rafId !== null) return;
    this.lastTime = performance.now();
    this.lastRenderTime = this.lastTime;
    const loop = (now: number) => {
      if (this.disposed) return;
      this.rafId = requestAnimationFrame(loop);

      const hiddenPause = this.performanceSettings.pauseWhenHidden && document.hidden;
      const fsPause = this.performanceSettings.pauseOnFullscreen && this.externallyPaused;
      if (this.paused || hiddenPause || fsPause || !this.activeWallpaper || !this.activeScene || !this.activeCamera) {
        this.lastTime = now;
        return;
      }

      const minInterval = 1000 / Math.max(15, this.performanceSettings.fpsLimit);
      if (now - this.lastRenderTime < minInterval - 1) {
        return;
      }

      const rawDt = (now - this.lastTime) / 1000;
      const dt = Math.min(Math.max(rawDt, 0.001), 0.05);
      this.lastTime = now;
      this.lastRenderTime = now;

      const speed = Math.max(0, this.generalSettings.animationSpeed);
      this.elapsed += dt * speed;

      const sens = this.generalSettings.cameraSensitivity;
      this.mouse.x += (this.mouse.targetX * sens - this.mouse.x) * Math.min(dt * 4.5, 1);
      this.mouse.y += (this.mouse.targetY * sens - this.mouse.y) * Math.min(dt * 4.5, 1);

      this.activeWallpaper.update(dt * speed, this.elapsed, {
        x: this.generalSettings.mouseInteraction ? this.mouse.x : 0,
        y: this.generalSettings.mouseInteraction ? this.mouse.y : 0,
      });

      if (this.compositePass) {
        this.compositePass.uniforms.uTime.value = this.elapsed;
      }

      if (this.composer && this.effectiveQuality !== 'low') {
        this.composer.render();
      } else if (this.renderer) {
        this.renderer.render(this.activeScene, this.activeCamera);
      }

      this.trackMetrics(rawDt);
    };
    this.rafId = requestAnimationFrame(loop);
  }

  private trackMetrics(rawDt: number): void {
    this.fpsFrameCount += 1;
    this.fpsAccum += rawDt;
    if (this.fpsAccum < 0.75) return;

    const fps = Math.round(this.fpsFrameCount / this.fpsAccum);
    const frameMs = Number(((this.fpsAccum / this.fpsFrameCount) * 1000).toFixed(1));
    this.fpsFrameCount = 0;
    this.fpsAccum = 0;

    if (this.renderer) {
      const info = this.renderer.info;
      this.callbacks.onMetrics?.({
        fps,
        frameMs,
        drawCalls: info.render.calls,
        triangles: info.render.triangles,
        geometries: info.memory.geometries,
        textures: info.memory.textures,
        effectiveQuality: this.effectiveQuality,
        pixelRatio: Number(this.renderer.getPixelRatio().toFixed(2)),
      });
    }

    if (this.performanceSettings.autoQuality) {
      const targetFloor = Math.min(this.performanceSettings.fpsLimit * 0.65, 26);
      if (fps < targetFloor) {
        this.lowFpsStreak += 1;
        this.highFpsStreak = 0;
        if (this.lowFpsStreak >= 3) {
          this.lowFpsStreak = 0;
          if (this.effectiveQuality === 'high') {
            this.effectiveQuality = 'medium';
            this.applyPixelRatio();
            this.syncRendererEffects();
            this.callbacks.onAutoQualityChange?.('medium');
          } else if (this.effectiveQuality === 'medium') {
            this.effectiveQuality = 'low';
            this.applyPixelRatio();
            this.syncRendererEffects();
            this.callbacks.onAutoQualityChange?.('low');
          }
        }
      } else if (fps >= this.performanceSettings.fpsLimit - 4) {
        this.highFpsStreak += 1;
        this.lowFpsStreak = 0;
        if (this.highFpsStreak >= 8 && this.effectiveQuality !== this.performanceSettings.quality) {
          this.highFpsStreak = 0;
          this.effectiveQuality = this.performanceSettings.quality;
          this.applyPixelRatio();
          this.syncRendererEffects();
          this.callbacks.onAutoQualityChange?.(this.effectiveQuality);
        }
      }
    }
  }

  private stopLoop(): void {
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  private disposeActiveScene(): void {
    if (this.activeWallpaper) {
      this.activeWallpaper.dispose();
      this.activeWallpaper = null;
    }
    if (this.activeScene) {
      disposeObject3D(this.activeScene);
      this.activeScene.clear();
      this.activeScene = null;
    }
    this.activeCamera = null;
    this.activeDef = null;
  }

  public dispose(): void {
    this.disposed = true;
    this.stopLoop();
    this.disposeActiveScene();
    this.resizeObserver?.disconnect();
    window.removeEventListener('mousemove', this.boundMouseMove);
    document.removeEventListener('visibilitychange', this.boundVisibilityChange);
    this.composer?.dispose();
    if (this.renderer) {
      this.renderer.domElement.removeEventListener('webglcontextlost', this.boundContextLost);
      this.renderer.domElement.removeEventListener('webglcontextrestored', this.boundContextRestored);
      this.renderer.dispose();
      this.renderer = null;
    }
  }
}
