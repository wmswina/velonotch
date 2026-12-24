import * as THREE from 'three';
import {
  GeneralWallpaperSettings,
  SpecificWallpaperSettings,
  WallpaperScene,
} from '../../types/wallpaper';
import { createSoftParticleTexture, disposeObject3D, seededRandom } from '../../engine/utils/sceneHelpers';

export class FloatingIslandWallpaper implements WallpaperScene {
  private scene!: THREE.Scene;
  private camera!: THREE.PerspectiveCamera;
  private ambient!: THREE.AmbientLight;
  private sun!: THREE.DirectionalLight;
  private islandGroup!: THREE.Group;
  private clouds: { mesh: THREE.Group; speed: number; span: number }[] = [];
  private birds: { mesh: THREE.Group; radius: number; speed: number; phase: number; y: number }[] = [];
  private waterfall!: THREE.Points;
  private waterfallPos!: Float32Array;
  private motes!: THREE.Points;
  private rays: THREE.Mesh[] = [];

  private general!: GeneralWallpaperSettings;
  private specific: SpecificWallpaperSettings = {
    skyColor: '#1e3a5f',
    cloudDensity: 1.0,
    waterfallIntensity: 1.0,
    sunWarmth: 0.7,
  };

  createScene(): THREE.Scene {
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color('#1a3355');
    this.scene.fog = new THREE.Fog('#1e3a5f', 26, 120);
    return this.scene;
  }

  createCamera(aspect: number): THREE.PerspectiveCamera {
    this.camera = new THREE.PerspectiveCamera(52, aspect, 0.2, 220);
    this.camera.position.set(0, 8, 30);
    this.camera.lookAt(0, 2, 0);
    return this.camera;
  }

  createLights(): void {
    this.ambient = new THREE.AmbientLight('#93c5fd', 0.85);
    this.scene.add(this.ambient);
    this.sun = new THREE.DirectionalLight('#fde68a', 2.4);
    this.sun.position.set(22, 28, 16);
    this.scene.add(this.sun);
    const rim = new THREE.DirectionalLight('#38bdf8', 0.9);
    rim.position.set(-20, -6, -16);
    this.scene.add(rim);
  }

  createObjects(): void {
    const rand = seededRandom(404);
    this.islandGroup = new THREE.Group();

    // Main floating island underside cone
    const rockGeo = new THREE.ConeGeometry(8.2, 13.5, 9, 4);
    const rAttr = rockGeo.attributes.position;
    for (let i = 0; i < rAttr.count; i++) {
      const y = rAttr.getY(i);
      if (y < 6) {
        const j = 0.86 + rand() * 0.28;
        rAttr.setX(i, rAttr.getX(i) * j);
        rAttr.setZ(i, rAttr.getZ(i) * j);
      }
    }
    rockGeo.computeVertexNormals();
    const rockMat = new THREE.MeshStandardMaterial({
      color: '#5b5360',
      roughness: 0.92,
      flatShading: true,
    });
    const base = new THREE.Mesh(rockGeo, rockMat);
    base.rotation.x = Math.PI;
    base.position.y = -6.7;
    this.islandGroup.add(base);

    // Grass crown
    const topGeo = new THREE.CylinderGeometry(8.4, 7.6, 1.4, 10);
    const topMat = new THREE.MeshStandardMaterial({
      color: '#34d399',
      roughness: 0.8,
      flatShading: true,
    });
    const grass = new THREE.Mesh(topGeo, topMat);
    grass.position.y = 0.2;
    this.islandGroup.add(grass);

    // Small pond source for waterfall
    const pond = new THREE.Mesh(
      new THREE.CircleGeometry(2.6, 18),
      new THREE.MeshStandardMaterial({
        color: '#38bdf8',
        emissive: '#0284c7',
        emissiveIntensity: 0.45,
        roughness: 0.12,
        metalness: 0.6,
      })
    );
    pond.rotation.x = -Math.PI / 2;
    pond.position.set(1.2, 0.93, 4.4);
    this.islandGroup.add(pond);

    // Stylized fantasy trees
    const trunkMat = new THREE.MeshStandardMaterial({ color: '#6b4226', roughness: 0.9 });
    const leafColors = ['#10b981', '#22d3ee', '#34d399', '#a7f3d0'];
    for (let i = 0; i < 14; i++) {
      const ang = rand() * Math.PI * 2;
      const rad = 1.6 + rand() * 5.2;
      const tx = Math.cos(ang) * rad;
      const tz = Math.sin(ang) * rad;
      if (tx > 0 && tz > 2.2) continue;
      const tree = new THREE.Group();
      const h = 1.8 + rand() * 2.0;
      const trunk = new THREE.Mesh(new THREE.CylinderGeometry(0.14, 0.22, h, 6), trunkMat);
      trunk.position.y = h * 0.5;
      tree.add(trunk);
      const canopy = new THREE.Mesh(
        new THREE.DodecahedronGeometry(1.1 + rand() * 0.8, 0),
        new THREE.MeshStandardMaterial({
          color: leafColors[i % leafColors.length],
          roughness: 0.72,
          flatShading: true,
        })
      );
      canopy.position.y = h + 0.55;
      tree.add(canopy);
      tree.position.set(tx, 0.85, tz);
      this.islandGroup.add(tree);
    }

    // Satellite floating rocks
    for (let i = 0; i < 9; i++) {
      const sat = new THREE.Mesh(
        new THREE.DodecahedronGeometry(0.8 + rand() * 1.4, 0),
        rockMat
      );
      sat.position.set(
        (rand() - 0.5) * 28,
        -6 + rand() * 14,
        (rand() - 0.5) * 18 - 4
      );
      sat.scale.y = 0.7 + rand() * 0.9;
      this.islandGroup.add(sat);
    }

    // Cascading waterfall particles
    const wfCount = 520;
    this.waterfallPos = new Float32Array(wfCount * 3);
    for (let i = 0; i < wfCount; i++) {
      this.waterfallPos[i * 3] = 0.4 + rand() * 1.6;
      this.waterfallPos[i * 3 + 1] = 0.8 - rand() * 24;
      this.waterfallPos[i * 3 + 2] = 6.9 + rand() * 1.4;
    }
    const wfGeo = new THREE.BufferGeometry();
    wfGeo.setAttribute('position', new THREE.BufferAttribute(this.waterfallPos, 3));
    this.waterfall = new THREE.Points(
      wfGeo,
      new THREE.PointsMaterial({
        color: '#bae6fd',
        size: 0.7,
        transparent: true,
        opacity: 0.75,
        depthWrite: false,
        map: createSoftParticleTexture() ?? undefined,
      })
    );
    this.islandGroup.add(this.waterfall);
    this.scene.add(this.islandGroup);

    // Sunbeams / god rays
    for (let i = 0; i < 4; i++) {
      const ray = new THREE.Mesh(
        new THREE.PlaneGeometry(3.8 + i * 0.8, 36),
        new THREE.MeshBasicMaterial({
          color: '#fef08a',
          transparent: true,
          opacity: 0.08,
          side: THREE.DoubleSide,
          depthWrite: false,
          blending: THREE.AdditiveBlending,
        })
      );
      ray.position.set(8 + i * 3.5, 10, -8 - i * 2);
      ray.rotation.z = 0.42;
      this.rays.push(ray);
      this.scene.add(ray);
    }

    // Drifting clouds
    const cloudMat = new THREE.MeshStandardMaterial({
      color: '#e2e8f0',
      roughness: 0.95,
      transparent: true,
      opacity: 0.78,
    });
    for (let i = 0; i < 12; i++) {
      const cg = new THREE.Group();
      const puffs = 3 + Math.floor(rand() * 3);
      for (let p = 0; p < puffs; p++) {
        const puff = new THREE.Mesh(
          new THREE.SphereGeometry(1.4 + rand() * 1.5, 12, 10),
          cloudMat
        );
        puff.position.set((p - puffs * 0.5) * 1.8, (rand() - 0.5) * 0.7, (rand() - 0.5) * 1.1);
        puff.scale.y = 0.6;
        cg.add(puff);
      }
      cg.position.set((rand() - 0.5) * 70, -5 + rand() * 20, -26 + rand() * 36);
      this.clouds.push({ mesh: cg, speed: 0.9 + rand() * 1.4, span: 44 });
      this.scene.add(cg);
    }

    // Soaring birds
    const birdMat = new THREE.MeshBasicMaterial({ color: '#f8fafc', side: THREE.DoubleSide });
    for (let i = 0; i < 8; i++) {
      const bg = new THREE.Group();
      const wingL = new THREE.Mesh(new THREE.PlaneGeometry(0.9, 0.22), birdMat);
      wingL.position.x = -0.45;
      const wingR = new THREE.Mesh(new THREE.PlaneGeometry(0.9, 0.22), birdMat);
      wingR.position.x = 0.45;
      bg.add(wingL, wingR);
      this.birds.push({
        mesh: bg,
        radius: 11 + rand() * 9,
        speed: 0.35 + rand() * 0.25,
        phase: rand() * Math.PI * 2,
        y: 6 + rand() * 7,
      });
      this.scene.add(bg);
    }

    // Ambient floating golden motes
    const moteCount = 260;
    const mPos = new Float32Array(moteCount * 3);
    for (let i = 0; i < moteCount; i++) {
      mPos[i * 3] = (rand() - 0.5) * 44;
      mPos[i * 3 + 1] = -8 + rand() * 26;
      mPos[i * 3 + 2] = (rand() - 0.5) * 32;
    }
    const mGeo = new THREE.BufferGeometry();
    mGeo.setAttribute('position', new THREE.BufferAttribute(mPos, 3));
    this.motes = new THREE.Points(
      mGeo,
      new THREE.PointsMaterial({
        color: '#fef08a',
        size: 0.45,
        transparent: true,
        opacity: 0.72,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
        map: createSoftParticleTexture() ?? undefined,
      })
    );
    this.scene.add(this.motes);
  }

  update(dt: number, elapsed: number, mouse: { x: number; y: number }): void {
    const wfInt = Number(this.specific.waterfallIntensity ?? 1.0);
    const camMove = this.general?.cameraMovement ?? 1.0;

    this.islandGroup.position.y = Math.sin(elapsed * 0.55) * 0.7;
    this.islandGroup.rotation.y = Math.sin(elapsed * 0.16) * 0.12;

    const wfAttr = this.waterfall.geometry.getAttribute('position') as THREE.BufferAttribute;
    wfAttr.needsUpdate = true;
    const fallSpeed = 12 * Math.max(0.3, wfInt) * dt;
    for (let i = 0; i < wfAttr.count; i++) {
      let y = this.waterfallPos[i * 3 + 1] - fallSpeed;
      if (y < -23) y = 0.8;
      this.waterfallPos[i * 3 + 1] = y;
    }
    this.waterfall.geometry.setDrawRange(
      0,
      Math.floor(wfAttr.count * Math.min(1, 0.25 + wfInt * 0.75) * (this.general?.particleDensity ?? 1))
    );

    const cloudDensity = Number(this.specific.cloudDensity ?? 1.0);
    this.clouds.forEach((c, idx) => {
      c.mesh.visible = idx < Math.ceil(this.clouds.length * Math.min(1, cloudDensity));
      c.mesh.position.x += c.speed * dt;
      if (c.mesh.position.x > c.span) c.mesh.position.x = -c.span;
    });

    this.birds.forEach((b) => {
      const a = elapsed * b.speed + b.phase;
      b.mesh.position.set(Math.cos(a) * b.radius, b.y + Math.sin(a * 2) * 0.8, Math.sin(a) * b.radius);
      b.mesh.rotation.y = -a;
      const flap = Math.sin(elapsed * 9 + b.phase) * 0.5;
      b.mesh.children[0].rotation.z = flap;
      b.mesh.children[1].rotation.z = -flap;
    });

    this.motes.rotation.y = elapsed * 0.04;
    this.camera.position.x = Math.sin(elapsed * 0.12) * 5.0 * camMove + mouse.x * 3.8;
    this.camera.position.y = 7.5 + Math.sin(elapsed * 0.18) * 1.4 * camMove + mouse.y * 2.2;
    this.camera.lookAt(0, 1.5, 0);
  }

  applySettings(general: GeneralWallpaperSettings, specific: SpecificWallpaperSettings): void {
    this.general = general;
    this.specific = { ...this.specific, ...specific };
    const sky = String(this.specific.skyColor ?? '#1e3a5f');
    this.scene.background = new THREE.Color(sky);
    if (this.scene.fog instanceof THREE.Fog) {
      this.scene.fog.color.set(sky);
    }
    this.ambient.intensity = 0.85 * general.ambientLighting;
    const warm = Number(this.specific.sunWarmth ?? 0.7);
    this.sun.color.setHSL(0.11 + (1 - warm) * 0.42, 0.85, 0.78);
    this.rays.forEach((r) => {
      (r.material as THREE.MeshBasicMaterial).opacity = 0.04 + warm * 0.07;
    });
  }

  dispose(): void {
    disposeObject3D(this.scene);
    this.clouds = [];
    this.birds = [];
    this.rays = [];
  }
}
