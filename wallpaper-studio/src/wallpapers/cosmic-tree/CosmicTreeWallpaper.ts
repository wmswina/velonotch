import * as THREE from 'three';
import {
  GeneralWallpaperSettings,
  SpecificWallpaperSettings,
  WallpaperScene,
} from '../../types/wallpaper';
import {
  createSoftParticleTexture,
  createStarfieldPoints,
  disposeObject3D,
  seededRandom,
} from '../../engine/utils/sceneHelpers';

export class CosmicTreeWallpaper implements WallpaperScene {
  private scene!: THREE.Scene;
  private camera!: THREE.PerspectiveCamera;
  private island!: THREE.Group;
  private crystals: { mesh: THREE.Mesh; baseY: number; phase: number }[] = [];
  private foliageMat!: THREE.MeshStandardMaterial;
  private crystalMat!: THREE.MeshStandardMaterial;
  private fireflies!: THREE.Points;
  private fireflyPos!: Float32Array;
  private stars!: THREE.Points;
  private treeLight!: THREE.PointLight;

  private general!: GeneralWallpaperSettings;
  private specific: SpecificWallpaperSettings = {
    treeGlow: '#38bdf8',
    crystalColor: '#c084fc',
    magicIntensity: 1.0,
    orbitSpeed: 1.0,
  };

  createScene(): THREE.Scene {
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color('#040412');
    this.scene.fog = new THREE.FogExp2('#07051c', 0.018);
    return this.scene;
  }

  createCamera(aspect: number): THREE.PerspectiveCamera {
    this.camera = new THREE.PerspectiveCamera(48, aspect, 0.2, 200);
    this.camera.position.set(0, 5.2, 18.5);
    this.camera.lookAt(0, 3.4, 0);
    return this.camera;
  }

  createLights(): void {
    this.scene.add(new THREE.AmbientLight('#4c1d95', 0.65));
    this.treeLight = new THREE.PointLight('#38bdf8', 32, 34);
    this.treeLight.position.set(0, 6.2, 0);
    this.scene.add(this.treeLight);
    const rim = new THREE.DirectionalLight('#c084fc', 1.1);
    rim.position.set(-10, 8, -10);
    this.scene.add(rim);
  }

  createObjects(): void {
    const rand = seededRandom(1212);
    this.island = new THREE.Group();

    // Floating crystalline asteroid base
    const base = new THREE.Mesh(
      new THREE.ConeGeometry(4.6, 5.5, 8),
      new THREE.MeshStandardMaterial({ color: '#1e1b4b', roughness: 0.85, flatShading: true })
    );
    base.rotation.x = Math.PI;
    base.position.y = -2.6;
    this.island.add(base);

    const moss = new THREE.Mesh(
      new THREE.CylinderGeometry(4.8, 4.4, 0.6, 9),
      new THREE.MeshStandardMaterial({
        color: '#1e3a5f',
        emissive: '#0284c7',
        emissiveIntensity: 0.22,
        roughness: 0.72,
      })
    );
    this.island.add(moss);

    // Luminous trunk & recursive branches
    const trunkMat = new THREE.MeshStandardMaterial({
      color: '#e2e8f0',
      emissive: '#38bdf8',
      emissiveIntensity: 0.32,
      roughness: 0.45,
    });
    const trunk = new THREE.Mesh(new THREE.CylinderGeometry(0.32, 0.85, 5.2, 9), trunkMat);
    trunk.position.y = 2.6;
    this.island.add(trunk);

    this.foliageMat = new THREE.MeshStandardMaterial({
      color: '#7dd3fc',
      emissive: '#38bdf8',
      emissiveIntensity: 1.0,
      roughness: 0.25,
      transparent: true,
      opacity: 0.86,
    });

    for (let i = 0; i < 8; i++) {
      const a = (i / 8) * Math.PI * 2;
      const bLen = 2.4 + rand() * 1.6;
      const branch = new THREE.Mesh(new THREE.CylinderGeometry(0.08, 0.2, bLen, 6), trunkMat);
      branch.position.set(Math.cos(a) * 0.9, 4.8 + rand() * 1.0, Math.sin(a) * 0.9);
      branch.rotation.z = -Math.cos(a) * 0.68;
      branch.rotation.x = Math.sin(a) * 0.68;
      this.island.add(branch);

      const crown = new THREE.Mesh(new THREE.IcosahedronGeometry(1.15 + rand() * 0.75, 1), this.foliageMat);
      crown.position.set(Math.cos(a) * (1.8 + rand() * 1.2), 6.2 + rand() * 1.5, Math.sin(a) * (1.8 + rand() * 1.2));
      this.island.add(crown);
    }
    const apex = new THREE.Mesh(new THREE.IcosahedronGeometry(1.7, 1), this.foliageMat);
    apex.position.set(0, 7.2, 0);
    this.island.add(apex);

    // Levitating faceted crystals
    this.crystalMat = new THREE.MeshStandardMaterial({
      color: '#e9d5ff',
      emissive: '#c084fc',
      emissiveIntensity: 1.15,
      roughness: 0.14,
      metalness: 0.4,
    });
    for (let i = 0; i < 10; i++) {
      const a = (i / 10) * Math.PI * 2;
      const r = 5.4 + rand() * 3.0;
      const cMesh = new THREE.Mesh(new THREE.OctahedronGeometry(0.42 + rand() * 0.32, 0), this.crystalMat);
      cMesh.scale.y = 1.85;
      const baseY = -0.5 + rand() * 7.2;
      cMesh.position.set(Math.cos(a) * r, baseY, Math.sin(a) * r);
      this.crystals.push({ mesh: cMesh, baseY, phase: rand() * Math.PI * 2 });
      this.island.add(cMesh);
    }
    this.scene.add(this.island);

    // Spiraling magical firefly particles
    const fCount = 540;
    this.fireflyPos = new Float32Array(fCount * 3);
    for (let i = 0; i < fCount; i++) {
      const a = rand() * Math.PI * 2;
      const r = 1.2 + rand() * 9.5;
      this.fireflyPos[i * 3] = Math.cos(a) * r;
      this.fireflyPos[i * 3 + 1] = -2 + rand() * 12;
      this.fireflyPos[i * 3 + 2] = Math.sin(a) * r;
    }
    const fGeo = new THREE.BufferGeometry();
    fGeo.setAttribute('position', new THREE.BufferAttribute(this.fireflyPos, 3));
    this.fireflies = new THREE.Points(
      fGeo,
      new THREE.PointsMaterial({
        color: '#bae6fd',
        size: 0.36,
        transparent: true,
        opacity: 0.88,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
        map: createSoftParticleTexture(32) ?? undefined,
      })
    );
    this.scene.add(this.fireflies);

    this.stars = createStarfieldPoints(1800, 26, 95, ['#e0f2fe', '#c084fc', '#67e8f9', '#fde68a']);
    this.scene.add(this.stars);
  }

  update(dt: number, elapsed: number, mouse: { x: number; y: number }): void {
    const orbit = Number(this.specific.orbitSpeed ?? 1.0);
    const magic = Number(this.specific.magicIntensity ?? 1.0);
    const camMove = this.general?.cameraMovement ?? 1.0;

    this.island.position.y = Math.sin(elapsed * 0.55) * 0.45;
    this.island.rotation.y = elapsed * 0.08 * orbit;
    this.stars.rotation.y = -elapsed * 0.012;

    this.foliageMat.emissiveIntensity = (0.85 + 0.35 * Math.sin(elapsed * 1.8)) * magic;
    this.treeLight.intensity = (24 + 10 * Math.sin(elapsed * 1.8)) * magic;

    this.crystals.forEach((c) => {
      c.mesh.position.y = c.baseY + Math.sin(elapsed * 1.5 + c.phase) * 0.55;
      c.mesh.rotation.y += 0.9 * dt;
    });

    const attr = this.fireflies.geometry.getAttribute('position') as THREE.BufferAttribute;
    this.fireflies.geometry.setDrawRange(
      0,
      Math.floor(attr.count * Math.min(1, this.general?.particleDensity ?? 1.0))
    );
    this.fireflies.rotation.y = elapsed * 0.16 * orbit;
    for (let i = 0; i < attr.count; i++) {
      let y = this.fireflyPos[i * 3 + 1] + (0.4 + (i % 5) * 0.12) * dt;
      if (y > 10.5) y = -2.0;
      this.fireflyPos[i * 3 + 1] = y;
    }
    attr.needsUpdate = true;

    this.camera.position.x = Math.sin(elapsed * 0.11 * orbit) * 3.6 * camMove + mouse.x * 2.8;
    this.camera.position.y = 5.0 + Math.cos(elapsed * 0.13) * 0.85 * camMove + mouse.y * 1.6;
    this.camera.lookAt(0, 3.6, 0);
  }

  applySettings(general: GeneralWallpaperSettings, specific: SpecificWallpaperSettings): void {
    this.general = general;
    this.specific = { ...this.specific, ...specific };
    const tg = String(this.specific.treeGlow ?? '#38bdf8');
    const cc = String(this.specific.crystalColor ?? '#c084fc');
    this.foliageMat.emissive.set(tg);
    this.foliageMat.color.set(tg);
    this.treeLight.color.set(tg);
    this.crystalMat.emissive.set(cc);
    (this.fireflies.material as THREE.PointsMaterial).color.set(tg);
  }

  dispose(): void {
    disposeObject3D(this.scene);
    this.crystals = [];
  }
}
