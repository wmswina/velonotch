import * as THREE from 'three';
import {
  GeneralWallpaperSettings,
  SpecificWallpaperSettings,
  WallpaperScene,
} from '../../types/wallpaper';
import { WATER_SHIMMER_FRAGMENT, WATER_SHIMMER_VERTEX } from '../../engine/shaders/commonShaders';
import { disposeObject3D, seededRandom } from '../../engine/utils/sceneHelpers';

export class MinimalistMountainsWallpaper implements WallpaperScene {
  private scene!: THREE.Scene;
  private camera!: THREE.PerspectiveCamera;
  private skyMat!: THREE.MeshBasicMaterial;
  private sunOrb!: THREE.Mesh;
  private sunLight!: THREE.DirectionalLight;
  private ambient!: THREE.AmbientLight;
  private waterMat!: THREE.ShaderMaterial;
  private fogSheets: { mesh: THREE.Mesh; speed: number }[] = [];
  private rangeMeshes: THREE.Mesh[] = [];

  private general!: GeneralWallpaperSettings;
  private specific: SpecificWallpaperSettings = {
    timeOfDay: 0.72,
    fogDensity: 0.02,
    palette: 'alpine',
    cloudSpeed: 1.0,
  };

  createScene(): THREE.Scene {
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color('#0c172a');
    this.scene.fog = new THREE.FogExp2('#152238', 0.02);
    return this.scene;
  }

  createCamera(aspect: number): THREE.PerspectiveCamera {
    this.camera = new THREE.PerspectiveCamera(46, aspect, 0.2, 220);
    this.camera.position.set(0, 5.2, 26);
    this.camera.lookAt(0, 3.2, -16);
    return this.camera;
  }

  createLights(): void {
    this.ambient = new THREE.AmbientLight('#94a3b8', 0.75);
    this.scene.add(this.ambient);
    this.sunLight = new THREE.DirectionalLight('#fde68a', 1.8);
    this.sunLight.position.set(0, 14, -22);
    this.scene.add(this.sunLight);
  }

  createObjects(): void {
    const rand = seededRandom(303);

    // Horizon backdrop plane
    this.skyMat = new THREE.MeshBasicMaterial({ color: '#111f38' });
    const sky = new THREE.Mesh(new THREE.PlaneGeometry(180, 90), this.skyMat);
    sky.position.set(0, 26, -68);
    this.scene.add(sky);

    // Sun / Moon disc
    this.sunOrb = new THREE.Mesh(
      new THREE.CircleGeometry(4.2, 48),
      new THREE.MeshBasicMaterial({ color: '#fde68a' })
    );
    this.sunOrb.position.set(0, 14, -55);
    this.scene.add(this.sunOrb);

    // Layered minimalist mountain ridges
    const layers = [
      { z: -42, color: '#334155', count: 8, h: 16, w: 18 },
      { z: -28, color: '#1e293b', count: 7, h: 12, w: 14 },
      { z: -14, color: '#0f172a', count: 6, h: 8, w: 12 },
    ];
    for (const l of layers) {
      const mat = new THREE.MeshStandardMaterial({
        color: l.color,
        roughness: 0.9,
        flatShading: true,
      });
      for (let i = 0; i < l.count; i++) {
        const peak = new THREE.Mesh(
          new THREE.ConeGeometry(l.w * (0.65 + rand() * 0.5), l.h * (0.7 + rand() * 0.65), 4),
          mat
        );
        peak.position.set(-48 + i * (96 / (l.count - 1)) + (rand() - 0.5) * 6, l.h * 0.35, l.z);
        peak.rotation.y = rand() * Math.PI;
        this.rangeMeshes.push(peak);
        this.scene.add(peak);
      }
    }

    // Pine forest silhouette along shoreline
    const treeGeo = new THREE.ConeGeometry(0.45, 2.2, 5);
    const treeMat = new THREE.MeshStandardMaterial({ color: '#064e3b', roughness: 0.92, flatShading: true });
    const trees = new THREE.InstancedMesh(treeGeo, treeMat, 70);
    const dummy = new THREE.Object3D();
    for (let i = 0; i < 70; i++) {
      dummy.position.set(-34 + rand() * 68, 0.9, -9.5 - rand() * 3.5);
      dummy.scale.setScalar(0.7 + rand() * 0.85);
      dummy.updateMatrix();
      trees.setMatrixAt(i, dummy.matrix);
    }
    trees.instanceMatrix.needsUpdate = true;
    this.scene.add(trees);

    // Mirror alpine lake
    this.waterMat = new THREE.ShaderMaterial({
      vertexShader: WATER_SHIMMER_VERTEX,
      fragmentShader: WATER_SHIMMER_FRAGMENT,
      transparent: true,
      uniforms: {
        uTime: { value: 0 },
        uRippleSpeed: { value: 0.65 },
        uDeepColor: { value: new THREE.Color('#091628') },
        uGlowColor: { value: new THREE.Color('#93c5fd') },
        uMoonIntensity: { value: 0.85 },
      },
    });
    const lake = new THREE.Mesh(new THREE.PlaneGeometry(110, 46, 32, 32), this.waterMat);
    lake.rotation.x = -Math.PI / 2;
    lake.position.set(0, 0, 8);
    this.scene.add(lake);

    // Drifting valley mist sheets
    for (let i = 0; i < 6; i++) {
      const sheet = new THREE.Mesh(
        new THREE.PlaneGeometry(34 + rand() * 18, 4.5 + rand() * 2.5),
        new THREE.MeshBasicMaterial({
          color: '#cbd5e1',
          transparent: true,
          opacity: 0.12 + rand() * 0.08,
          depthWrite: false,
        })
      );
      sheet.position.set((rand() - 0.5) * 60, 2.2 + i * 1.1, -12 - i * 4.5);
      this.fogSheets.push({ mesh: sheet, speed: 0.8 + rand() * 1.1 });
      this.scene.add(sheet);
    }
  }

  update(dt: number, elapsed: number, mouse: { x: number; y: number }): void {
    const cloudSpeed = Number(this.specific.cloudSpeed ?? 1.0);
    const camMove = this.general?.cameraMovement ?? 1.0;

    this.waterMat.uniforms.uTime.value = elapsed;
    this.fogSheets.forEach((f) => {
      f.mesh.position.x += f.speed * cloudSpeed * dt;
      if (f.mesh.position.x > 46) f.mesh.position.x = -46;
    });

    const tod = Number(this.specific.timeOfDay ?? 0.72) + Math.sin(elapsed * 0.04) * 0.03;
    const clamped = Math.max(0, Math.min(1, tod));
    this.sunOrb.position.y = 4.5 + Math.sin(clamped * Math.PI) * 18;
    this.sunOrb.position.x = (clamped - 0.5) * 34;

    this.camera.position.x = Math.sin(elapsed * 0.08) * 2.4 * camMove + mouse.x * 2.2;
    this.camera.position.y = 5.2 + Math.cos(elapsed * 0.11) * 0.6 * camMove + mouse.y * 1.2;
    this.camera.lookAt(0, 3.0, -18);
  }

  applySettings(general: GeneralWallpaperSettings, specific: SpecificWallpaperSettings): void {
    this.general = general;
    this.specific = { ...this.specific, ...specific };
    const tod = Number(this.specific.timeOfDay ?? 0.72);
    const palette = String(this.specific.palette ?? 'alpine');

    const bg =
      palette === 'dusk'
        ? new THREE.Color('#2a152e')
        : palette === 'arctic'
          ? new THREE.Color('#0c2033')
          : new THREE.Color('#0d1b32').lerp(new THREE.Color('#2c4466'), Math.sin(tod * Math.PI) * 0.55);

    this.scene.background = bg;
    this.skyMat.color.copy(bg);
    if (this.scene.fog instanceof THREE.FogExp2) {
      this.scene.fog.color.copy(bg);
      this.scene.fog.density = Number(this.specific.fogDensity ?? 0.02);
    }
    this.ambient.intensity = 0.75 * general.ambientLighting;
    this.waterMat.uniforms.uGlowColor.value.set(palette === 'dusk' ? '#fda4af' : '#93c5fd');
  }

  dispose(): void {
    disposeObject3D(this.scene);
    this.fogSheets = [];
    this.rangeMeshes = [];
  }
}
