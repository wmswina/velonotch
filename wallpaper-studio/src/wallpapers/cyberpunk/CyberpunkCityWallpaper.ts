import * as THREE from 'three';
import {
  GeneralWallpaperSettings,
  SpecificWallpaperSettings,
  WallpaperScene,
} from '../../types/wallpaper';
import {
  createBuildingWindowTexture,
  createSoftParticleTexture,
  disposeObject3D,
  seededRandom,
} from '../../engine/utils/sceneHelpers';

const PALETTES: Record<string, { primary: string; secondary: string; fog: string }> = {
  cyber: { primary: '#00f0ff', secondary: '#ff2bd6', fog: '#0b0d24' },
  violet: { primary: '#a855f7', secondary: '#38bdf8', fog: '#0e0a24' },
  crimson: { primary: '#fb7185', secondary: '#f59e0b', fog: '#1b0918' },
};

export class CyberpunkCityWallpaper implements WallpaperScene {
  private scene!: THREE.Scene;
  private camera!: THREE.PerspectiveCamera;
  private ambientLight!: THREE.AmbientLight;
  private keyLight!: THREE.DirectionalLight;
  private neonLights: THREE.PointLight[] = [];
  private buildings!: THREE.InstancedMesh;
  private signs: THREE.Mesh[] = [];
  private vehicles: { mesh: THREE.Mesh; speed: number; dir: number; limit: number }[] = [];
  private rain!: THREE.Points;
  private rainPositions!: Float32Array;
  private windowMat!: THREE.MeshStandardMaterial;

  private general!: GeneralWallpaperSettings;
  private specific: SpecificWallpaperSettings = {
    palette: 'cyber',
    rainIntensity: 1.0,
    fogDensity: 0.022,
    vehicleSpeed: 1.0,
    buildingGlow: 1.35,
  };

  createScene(): THREE.Scene {
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color('#060814');
    this.scene.fog = new THREE.FogExp2('#0b0d24', 0.022);
    return this.scene;
  }

  createCamera(aspect: number): THREE.PerspectiveCamera {
    this.camera = new THREE.PerspectiveCamera(58, aspect, 0.2, 220);
    this.camera.position.set(0, 12, 34);
    this.camera.lookAt(0, 8, -28);
    return this.camera;
  }

  createLights(): void {
    this.ambientLight = new THREE.AmbientLight('#1f2a55', 0.7);
    this.scene.add(this.ambientLight);

    this.keyLight = new THREE.DirectionalLight('#60a5fa', 1.1);
    this.keyLight.position.set(-18, 36, 12);
    this.scene.add(this.keyLight);

    const p1 = new THREE.PointLight('#00f0ff', 28, 60);
    p1.position.set(-12, 10, -4);
    const p2 = new THREE.PointLight('#ff2bd6', 28, 60);
    p2.position.set(12, 14, -14);
    const p3 = new THREE.PointLight('#8b5cf6', 22, 55);
    p3.position.set(0, 8, -32);
    this.neonLights = [p1, p2, p3];
    this.scene.add(p1, p2, p3);
  }

  createObjects(): void {
    const rand = seededRandom(2077);
    const windowTex = createBuildingWindowTexture('#00f0ff', '#ff2bd6');

    // Reflective wet street
    const streetGeo = new THREE.PlaneGeometry(140, 220);
    const streetMat = new THREE.MeshStandardMaterial({
      color: '#070a14',
      roughness: 0.14,
      metalness: 0.85,
    });
    const street = new THREE.Mesh(streetGeo, streetMat);
    street.rotation.x = -Math.PI / 2;
    street.position.set(0, 0, -40);
    this.scene.add(street);

    // Center neon lane strips
    for (let i = -1; i <= 1; i += 2) {
      const strip = new THREE.Mesh(
        new THREE.PlaneGeometry(0.18, 190),
        new THREE.MeshBasicMaterial({
          color: i < 0 ? '#00f0ff' : '#ff2bd6',
          transparent: true,
          opacity: 0.65,
        })
      );
      strip.rotation.x = -Math.PI / 2;
      strip.position.set(i * 4.5, 0.04, -35);
      this.scene.add(strip);
    }

    // Instanced skyscrapers flanking the neon boulevard
    const count = 96;
    const boxGeo = new THREE.BoxGeometry(1, 1, 1);
    this.windowMat = new THREE.MeshStandardMaterial({
      color: '#0c1022',
      emissive: '#ffffff',
      emissiveMap: windowTex ?? undefined,
      emissiveIntensity: 1.35,
      roughness: 0.42,
      metalness: 0.68,
    });
    this.buildings = new THREE.InstancedMesh(boxGeo, this.windowMat, count);
    const dummy = new THREE.Object3D();
    for (let i = 0; i < count; i++) {
      const side = i % 2 === 0 ? -1 : 1;
      const lane = Math.floor(rand() * 4);
      const x = side * (11.5 + lane * 8.5 + rand() * 3.5);
      const z = 24 - Math.floor(i / 2) * 3.0 - rand() * 1.5;
      const w = 4.2 + rand() * 5.0;
      const d = 4.2 + rand() * 5.0;
      const h = 10 + rand() * 38;
      dummy.position.set(x, h * 0.5, z);
      dummy.scale.set(w, h, d);
      dummy.updateMatrix();
      this.buildings.setMatrixAt(i, dummy.matrix);
    }
    this.buildings.instanceMatrix.needsUpdate = true;
    this.scene.add(this.buildings);

    // Holographic billboards
    const signColors = ['#00f0ff', '#ff2bd6', '#a855f7', '#38bdf8'];
    for (let i = 0; i < 10; i++) {
      const side = i % 2 === 0 ? -1 : 1;
      const sign = new THREE.Mesh(
        new THREE.PlaneGeometry(5.5 + rand() * 3.5, 2.2 + rand() * 1.6),
        new THREE.MeshBasicMaterial({
          color: signColors[i % signColors.length],
          transparent: true,
          opacity: 0.72,
          side: THREE.DoubleSide,
        })
      );
      sign.position.set(side * 9.5, 8 + rand() * 14, 6 - i * 8.5);
      sign.rotation.y = side > 0 ? -Math.PI * 0.35 : Math.PI * 0.35;
      this.signs.push(sign);
      this.scene.add(sign);
    }

    // Flying vehicles with light trails
    const carGeo = new THREE.BoxGeometry(0.45, 0.22, 3.6);
    for (let i = 0; i < 28; i++) {
      const dir = i % 2 === 0 ? 1 : -1;
      const color = dir > 0 ? '#38bdf8' : '#ff2bd6';
      const car = new THREE.Mesh(
        carGeo,
        new THREE.MeshBasicMaterial({ color, transparent: true, opacity: 0.92 })
      );
      car.position.set(
        (rand() - 0.5) * 16,
        3.5 + rand() * 20,
        -60 + rand() * 100
      );
      this.vehicles.push({
        mesh: car,
        speed: 14 + rand() * 22,
        dir,
        limit: 58,
      });
      this.scene.add(car);
    }

    // Rain particle curtain
    const rainCount = 1600;
    this.rainPositions = new Float32Array(rainCount * 3);
    for (let i = 0; i < rainCount; i++) {
      this.rainPositions[i * 3] = (rand() - 0.5) * 68;
      this.rainPositions[i * 3 + 1] = rand() * 44;
      this.rainPositions[i * 3 + 2] = -36 + rand() * 78;
    }
    const rainGeo = new THREE.BufferGeometry();
    rainGeo.setAttribute('position', new THREE.BufferAttribute(this.rainPositions, 3));
    const rainMat = new THREE.PointsMaterial({
      color: '#bae6fd',
      size: 0.28,
      transparent: true,
      opacity: 0.55,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      map: createSoftParticleTexture(32) ?? undefined,
    });
    this.rain = new THREE.Points(rainGeo, rainMat);
    this.scene.add(this.rain);
  }

  update(dt: number, elapsed: number, mouse: { x: number; y: number }): void {
    const vehicleSpeed = Number(this.specific.vehicleSpeed ?? 1.0);
    const rainIntensity = Number(this.specific.rainIntensity ?? 1.0);
    const camMove = this.general?.cameraMovement ?? 1.0;

    for (const v of this.vehicles) {
      v.mesh.position.z += v.dir * v.speed * vehicleSpeed * dt;
      if (v.dir > 0 && v.mesh.position.z > v.limit) v.mesh.position.z = -v.limit;
      if (v.dir < 0 && v.mesh.position.z < -v.limit) v.mesh.position.z = v.limit;
    }

    const posAttr = this.rain.geometry.getAttribute('position') as THREE.BufferAttribute;
    const activeRain = Math.floor(posAttr.count * Math.min(1, Math.max(0.15, rainIntensity * (this.general?.particleDensity ?? 1))));
    this.rain.geometry.setDrawRange(0, activeRain);
    const fall = 32 * Math.max(0.4, rainIntensity) * dt;
    for (let i = 0; i < posAttr.count; i++) {
      let y = this.rainPositions[i * 3 + 1] - fall;
      if (y < 0) y = 44;
      this.rainPositions[i * 3 + 1] = y;
    }
    posAttr.needsUpdate = true;

    this.signs.forEach((s, idx) => {
      const m = s.material as THREE.MeshBasicMaterial;
      m.opacity = 0.55 + 0.3 * Math.sin(elapsed * 2.2 + idx * 1.1);
    });

    this.neonLights.forEach((light, idx) => {
      light.intensity = 22 + 8 * Math.sin(elapsed * 1.4 + idx * 2.1);
    });

    this.camera.position.x = Math.sin(elapsed * 0.14) * 3.5 * camMove + mouse.x * 3.2;
    this.camera.position.y = 11.5 + Math.cos(elapsed * 0.11) * 1.2 * camMove + mouse.y * 1.8;
    this.camera.position.z = 33 + Math.sin(elapsed * 0.08) * 2.5 * camMove;
    this.camera.lookAt(mouse.x * 1.5, 8.5, -26);
  }

  applySettings(general: GeneralWallpaperSettings, specific: SpecificWallpaperSettings): void {
    this.general = general;
    this.specific = { ...this.specific, ...specific };
    const pal = PALETTES[String(this.specific.palette ?? 'cyber')] ?? PALETTES.cyber;

    if (this.scene.fog instanceof THREE.FogExp2) {
      this.scene.fog.color.set(pal.fog);
      this.scene.fog.density = Number(this.specific.fogDensity ?? 0.022);
    }
    this.neonLights[0]?.color.set(pal.primary);
    this.neonLights[1]?.color.set(pal.secondary);
    this.ambientLight.intensity = 0.7 * general.ambientLighting;
    this.windowMat.emissiveIntensity = Number(this.specific.buildingGlow ?? 1.35) * (0.65 + 0.35 * general.ambientLighting);
    this.signs.forEach((s, i) => {
      (s.material as THREE.MeshBasicMaterial).color.set(i % 2 === 0 ? pal.primary : pal.secondary);
    });
  }

  dispose(): void {
    disposeObject3D(this.scene);
    this.signs = [];
    this.vehicles = [];
    this.neonLights = [];
  }
}
