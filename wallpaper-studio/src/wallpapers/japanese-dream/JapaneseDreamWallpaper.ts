import * as THREE from 'three';
import {
  GeneralWallpaperSettings,
  SpecificWallpaperSettings,
  WallpaperScene,
} from '../../types/wallpaper';
import { WATER_SHIMMER_FRAGMENT, WATER_SHIMMER_VERTEX } from '../../engine/shaders/commonShaders';
import { createSoftParticleTexture, disposeObject3D, seededRandom } from '../../engine/utils/sceneHelpers';

export class JapaneseDreamWallpaper implements WallpaperScene {
  private scene!: THREE.Scene;
  private camera!: THREE.PerspectiveCamera;
  private waterMat!: THREE.ShaderMaterial;
  private moon!: THREE.Mesh;
  private moonLight!: THREE.DirectionalLight;
  private lanternLights: THREE.PointLight[] = [];
  private petals!: THREE.Points;
  private petalPos!: Float32Array;
  private trees: THREE.Group[] = [];

  private general!: GeneralWallpaperSettings;
  private specific: SpecificWallpaperSettings = {
    moonColor: '#fde68a',
    petalDensity: 1.0,
    rippleSpeed: 1.0,
    lanternGlow: 1.2,
  };

  createScene(): THREE.Scene {
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color('#090d20');
    this.scene.fog = new THREE.FogExp2('#0e132c', 0.022);
    return this.scene;
  }

  createCamera(aspect: number): THREE.PerspectiveCamera {
    this.camera = new THREE.PerspectiveCamera(48, aspect, 0.2, 160);
    this.camera.position.set(0, 4.2, 18);
    this.camera.lookAt(0, 2.8, -10);
    return this.camera;
  }

  createLights(): void {
    this.scene.add(new THREE.AmbientLight('#475569', 0.6));
    this.moonLight = new THREE.DirectionalLight('#fde68a', 1.6);
    this.moonLight.position.set(0, 18, -28);
    this.scene.add(this.moonLight);

    const l1 = new THREE.PointLight('#fb923c', 14, 18);
    l1.position.set(-4.2, 2.6, -2.5);
    const l2 = new THREE.PointLight('#fb923c', 14, 18);
    l2.position.set(4.2, 2.6, -2.5);
    this.lanternLights = [l1, l2];
    this.scene.add(l1, l2);
  }

  createObjects(): void {
    const rand = seededRandom(888);

    // Moonlit reflective lake shader
    this.waterMat = new THREE.ShaderMaterial({
      vertexShader: WATER_SHIMMER_VERTEX,
      fragmentShader: WATER_SHIMMER_FRAGMENT,
      transparent: true,
      uniforms: {
        uTime: { value: 0 },
        uRippleSpeed: { value: 1.0 },
        uDeepColor: { value: new THREE.Color('#081226') },
        uGlowColor: { value: new THREE.Color('#f5d0fe') },
        uMoonIntensity: { value: 1.0 },
      },
    });
    const water = new THREE.Mesh(new THREE.PlaneGeometry(76, 68, 42, 42), this.waterMat);
    water.rotation.x = -Math.PI / 2;
    water.position.set(0, 0, -14);
    this.scene.add(water);

    // Giant glowing moon
    this.moon = new THREE.Mesh(
      new THREE.CircleGeometry(6.5, 48),
      new THREE.MeshBasicMaterial({ color: '#fef3c7' })
    );
    this.moon.position.set(0, 11.5, -42);
    this.scene.add(this.moon);

    // Distant silhouette mountains
    const mtnMat = new THREE.MeshBasicMaterial({ color: '#0b1124' });
    for (let i = -2; i <= 2; i++) {
      const mtn = new THREE.Mesh(new THREE.ConeGeometry(12 + Math.abs(i) * 3, 12 + (2 - Math.abs(i)) * 4, 5), mtnMat);
      mtn.position.set(i * 11, 5.2, -32 - Math.abs(i) * 3);
      this.scene.add(mtn);
    }

    // Traditional vermilion Torii gate
    const torii = new THREE.Group();
    const vermilion = new THREE.MeshStandardMaterial({ color: '#dc2626', roughness: 0.45 });
    const darkRoof = new THREE.MeshStandardMaterial({ color: '#111827', roughness: 0.65 });
    const pillarL = new THREE.Mesh(new THREE.CylinderGeometry(0.32, 0.38, 7.2, 16), vermilion);
    pillarL.position.set(-2.8, 3.6, 0);
    const pillarR = pillarL.clone();
    pillarR.position.x = 2.8;
    const beamLow = new THREE.Mesh(new THREE.BoxGeometry(7.2, 0.38, 0.34), vermilion);
    beamLow.position.y = 5.4;
    const beamTop = new THREE.Mesh(new THREE.BoxGeometry(8.8, 0.52, 0.52), vermilion);
    beamTop.position.y = 6.9;
    const cap = new THREE.Mesh(new THREE.BoxGeometry(9.4, 0.25, 0.72), darkRoof);
    cap.position.y = 7.25;
    torii.add(pillarL, pillarR, beamLow, beamTop, cap);
    torii.position.set(0, 0, -5);
    this.scene.add(torii);

    // Floating warm stone lanterns
    const lanternMat = new THREE.MeshBasicMaterial({ color: '#fdba74' });
    for (const x of [-4.2, 4.2]) {
      const post = new THREE.Mesh(
        new THREE.CylinderGeometry(0.24, 0.32, 1.5, 6),
        new THREE.MeshStandardMaterial({ color: '#334155', roughness: 0.85 })
      );
      post.position.set(x, 0.75, -2.5);
      const glow = new THREE.Mesh(new THREE.BoxGeometry(0.55, 0.7, 0.55), lanternMat);
      glow.position.set(x, 1.85, -2.5);
      this.scene.add(post, glow);
    }

    // Cherry blossom trees framing left & right banks
    const trunkMat = new THREE.MeshStandardMaterial({ color: '#3f2e21', roughness: 0.9 });
    const sakuraMat = new THREE.MeshStandardMaterial({
      color: '#f9a8d4',
      emissive: '#f472b6',
      emissiveIntensity: 0.22,
      roughness: 0.7,
    });
    for (const side of [-1, 1]) {
      const tg = new THREE.Group();
      const trunk = new THREE.Mesh(new THREE.CylinderGeometry(0.28, 0.45, 5.2, 8), trunkMat);
      trunk.position.y = 2.6;
      trunk.rotation.z = side * 0.25;
      tg.add(trunk);
      for (let i = 0; i < 6; i++) {
        const b = new THREE.Mesh(new THREE.DodecahedronGeometry(1.4 + rand() * 0.9, 1), sakuraMat);
        b.position.set(side * (-0.8 + (rand() - 0.5) * 3.0), 4.6 + rand() * 2.2, (rand() - 0.5) * 2.4);
        tg.add(b);
      }
      tg.position.set(side * 8.6, 0, -1.5);
      this.trees.push(tg);
      this.scene.add(tg);
    }

    // Drifting sakura petals
    const pCount = 460;
    this.petalPos = new Float32Array(pCount * 3);
    for (let i = 0; i < pCount; i++) {
      this.petalPos[i * 3] = (rand() - 0.5) * 28;
      this.petalPos[i * 3 + 1] = rand() * 14;
      this.petalPos[i * 3 + 2] = -14 + rand() * 24;
    }
    const pGeo = new THREE.BufferGeometry();
    pGeo.setAttribute('position', new THREE.BufferAttribute(this.petalPos, 3));
    this.petals = new THREE.Points(
      pGeo,
      new THREE.PointsMaterial({
        color: '#fbcfe8',
        size: 0.36,
        transparent: true,
        opacity: 0.88,
        depthWrite: false,
        map: createSoftParticleTexture(32) ?? undefined,
      })
    );
    this.scene.add(this.petals);
  }

  update(dt: number, elapsed: number, mouse: { x: number; y: number }): void {
    const camMove = this.general?.cameraMovement ?? 1.0;
    const ripple = Number(this.specific.rippleSpeed ?? 1.0);
    const lanternGlow = Number(this.specific.lanternGlow ?? 1.2);

    this.waterMat.uniforms.uTime.value = elapsed;
    this.waterMat.uniforms.uRippleSpeed.value = ripple;

    const pAttr = this.petals.geometry.getAttribute('position') as THREE.BufferAttribute;
    const active = Math.floor(
      pAttr.count * Math.min(1, Number(this.specific.petalDensity ?? 1.0) * (this.general?.particleDensity ?? 1.0))
    );
    this.petals.geometry.setDrawRange(0, active);
    for (let i = 0; i < pAttr.count; i++) {
      let x = this.petalPos[i * 3] + Math.sin(elapsed * 0.9 + i) * 0.65 * dt;
      let y = this.petalPos[i * 3 + 1] - (1.05 + (i % 5) * 0.16) * dt;
      if (y < 0) y = 14;
      if (x > 14) x = -14;
      if (x < -14) x = 14;
      this.petalPos[i * 3] = x;
      this.petalPos[i * 3 + 1] = y;
    }
    pAttr.needsUpdate = true;

    this.trees.forEach((t, i) => {
      t.rotation.z = Math.sin(elapsed * 0.7 + i * 1.4) * 0.025;
    });
    this.lanternLights.forEach((l, i) => {
      l.intensity = (12 + 3.5 * Math.sin(elapsed * 2.6 + i * 1.8)) * lanternGlow;
    });

    this.camera.position.x = Math.sin(elapsed * 0.11) * 2.2 * camMove + mouse.x * 2.5;
    this.camera.position.y = 4.2 + Math.cos(elapsed * 0.14) * 0.55 * camMove + mouse.y * 1.1;
    this.camera.lookAt(0, 3.0, -10);
  }

  applySettings(general: GeneralWallpaperSettings, specific: SpecificWallpaperSettings): void {
    this.general = general;
    this.specific = { ...this.specific, ...specific };
    const mc = String(this.specific.moonColor ?? '#fde68a');
    (this.moon.material as THREE.MeshBasicMaterial).color.set(mc);
    this.moonLight.color.set(mc);
    this.moonLight.intensity = 1.6 * general.ambientLighting;
  }

  dispose(): void {
    disposeObject3D(this.scene);
    this.lanternLights = [];
    this.trees = [];
  }
}
