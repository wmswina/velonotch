import * as THREE from 'three';
import {
  GeneralWallpaperSettings,
  SpecificWallpaperSettings,
  WallpaperScene,
} from '../../types/wallpaper';
import { createSoftParticleTexture, disposeObject3D, seededRandom } from '../../engine/utils/sceneHelpers';

export class DeepOceanWallpaper implements WallpaperScene {
  private scene!: THREE.Scene;
  private camera!: THREE.PerspectiveCamera;
  private ambient!: THREE.AmbientLight;
  private sunShafts: THREE.Mesh[] = [];
  private jellyfish: { group: THREE.Group; bell: THREE.Mesh; basePos: THREE.Vector3; phase: number; speed: number }[] = [];
  private fishSchool!: THREE.InstancedMesh;
  private fishData: { angle: number; radius: number; y: number; speed: number; bob: number }[] = [];
  private kelp: THREE.Mesh[] = [];
  private bubbles!: THREE.Points;
  private bubblePos!: Float32Array;
  private dummy = new THREE.Object3D();

  private general!: GeneralWallpaperSettings;
  private specific: SpecificWallpaperSettings = {
    waterColor: '#031d33',
    jellyGlow: '#22d3ee',
    rayIntensity: 0.9,
    fishSpeed: 1.0,
  };

  createScene(): THREE.Scene {
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color('#021324');
    this.scene.fog = new THREE.FogExp2('#031d33', 0.032);
    return this.scene;
  }

  createCamera(aspect: number): THREE.PerspectiveCamera {
    this.camera = new THREE.PerspectiveCamera(52, aspect, 0.2, 120);
    this.camera.position.set(0, 2.0, 22);
    this.camera.lookAt(0, 1.0, 0);
    return this.camera;
  }

  createLights(): void {
    this.ambient = new THREE.AmbientLight('#0ea5e9', 0.65);
    this.scene.add(this.ambient);
    const top = new THREE.DirectionalLight('#67e8f9', 1.7);
    top.position.set(4, 24, 6);
    this.scene.add(top);
  }

  createObjects(): void {
    const rand = seededRandom(505);

    // Sandy seabed
    const bed = new THREE.Mesh(
      new THREE.PlaneGeometry(90, 90, 24, 24),
      new THREE.MeshStandardMaterial({ color: '#082032', roughness: 0.95 })
    );
    bed.rotation.x = -Math.PI / 2;
    bed.position.y = -8;
    this.scene.add(bed);

    // Sunlight shafts filtering through surface
    for (let i = 0; i < 6; i++) {
      const shaft = new THREE.Mesh(
        new THREE.ConeGeometry(3.2 + rand() * 2.0, 34, 16, 1, true),
        new THREE.MeshBasicMaterial({
          color: '#67e8f9',
          transparent: true,
          opacity: 0.075,
          side: THREE.DoubleSide,
          depthWrite: false,
          blending: THREE.AdditiveBlending,
        })
      );
      shaft.position.set(-14 + i * 5.8, 9, -6 - (i % 2) * 4);
      shaft.rotation.z = -0.18 + rand() * 0.1;
      this.sunShafts.push(shaft);
      this.scene.add(shaft);
    }

    // Glowing coral formations
    const coralColors = ['#fb7185', '#c084fc', '#2dd4bf', '#38bdf8'];
    for (let i = 0; i < 16; i++) {
      const coral = new THREE.Mesh(
        new THREE.DodecahedronGeometry(0.9 + rand() * 1.4, 1),
        new THREE.MeshStandardMaterial({
          color: coralColors[i % coralColors.length],
          emissive: coralColors[i % coralColors.length],
          emissiveIntensity: 0.3,
          roughness: 0.72,
        })
      );
      coral.position.set((rand() - 0.5) * 32, -7.6 + rand() * 0.8, -12 + rand() * 18);
      coral.scale.y = 1.2 + rand() * 1.1;
      this.scene.add(coral);
    }

    // Swaying underwater kelp
    const kelpMat = new THREE.MeshStandardMaterial({ color: '#0d9488', roughness: 0.82 });
    for (let i = 0; i < 18; i++) {
      const h = 4 + rand() * 5.5;
      const blade = new THREE.Mesh(new THREE.CylinderGeometry(0.08, 0.18, h, 5), kelpMat);
      blade.position.set((rand() - 0.5) * 30, -8 + h * 0.5, -10 + rand() * 16);
      this.kelp.push(blade);
      this.scene.add(blade);
    }

    // Bioluminescent jellyfish
    for (let i = 0; i < 7; i++) {
      const g = new THREE.Group();
      const bellMat = new THREE.MeshStandardMaterial({
        color: '#22d3ee',
        emissive: '#06b6d4',
        emissiveIntensity: 1.1,
        transparent: true,
        opacity: 0.78,
        roughness: 0.2,
      });
      const bell = new THREE.Mesh(
        new THREE.SphereGeometry(1.0 + rand() * 0.55, 24, 16, 0, Math.PI * 2, 0, Math.PI * 0.58),
        bellMat
      );
      g.add(bell);
      for (let t = 0; t < 6; t++) {
        const ang = (t / 6) * Math.PI * 2;
        const tentacle = new THREE.Mesh(
          new THREE.CylinderGeometry(0.03, 0.015, 2.8 + rand() * 1.6, 4),
          new THREE.MeshBasicMaterial({
            color: '#a5f3fc',
            transparent: true,
            opacity: 0.55,
          })
        );
        tentacle.position.set(Math.cos(ang) * 0.52, -1.5, Math.sin(ang) * 0.52);
        g.add(tentacle);
      }
      const basePos = new THREE.Vector3(
        (rand() - 0.5) * 20,
        -1.5 + rand() * 8,
        -6 + rand() * 14
      );
      g.position.copy(basePos);
      this.jellyfish.push({
        group: g,
        bell,
        basePos,
        phase: rand() * Math.PI * 2,
        speed: 0.5 + rand() * 0.5,
      });
      this.scene.add(g);
    }

    // Instanced schooling fish
    const fCount = 64;
    const fGeo = new THREE.ConeGeometry(0.18, 0.72, 6);
    fGeo.rotateZ(-Math.PI / 2);
    const fMat = new THREE.MeshStandardMaterial({
      color: '#bae6fd',
      emissive: '#0284c7',
      emissiveIntensity: 0.45,
      roughness: 0.3,
      metalness: 0.6,
    });
    this.fishSchool = new THREE.InstancedMesh(fGeo, fMat, fCount);
    for (let i = 0; i < fCount; i++) {
      this.fishData.push({
        angle: rand() * Math.PI * 2,
        radius: 6 + rand() * 9,
        y: -3.5 + rand() * 8,
        speed: 0.25 + rand() * 0.3,
        bob: rand() * Math.PI * 2,
      });
    }
    this.scene.add(this.fishSchool);

    // Rising bubbles & bioluminescent plankton
    const bCount = 520;
    this.bubblePos = new Float32Array(bCount * 3);
    for (let i = 0; i < bCount; i++) {
      this.bubblePos[i * 3] = (rand() - 0.5) * 38;
      this.bubblePos[i * 3 + 1] = -8 + rand() * 24;
      this.bubblePos[i * 3 + 2] = -14 + rand() * 28;
    }
    const bGeo = new THREE.BufferGeometry();
    bGeo.setAttribute('position', new THREE.BufferAttribute(this.bubblePos, 3));
    this.bubbles = new THREE.Points(
      bGeo,
      new THREE.PointsMaterial({
        color: '#a5f3fc',
        size: 0.32,
        transparent: true,
        opacity: 0.68,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
        map: createSoftParticleTexture(32) ?? undefined,
      })
    );
    this.scene.add(this.bubbles);
  }

  update(dt: number, elapsed: number, mouse: { x: number; y: number }): void {
    const fSpeed = Number(this.specific.fishSpeed ?? 1.0);
    const camMove = this.general?.cameraMovement ?? 1.0;

    this.jellyfish.forEach((j) => {
      const pulse = Math.sin(elapsed * 2.1 * j.speed + j.phase);
      j.bell.scale.set(1 + pulse * 0.14, 1 - pulse * 0.18, 1 + pulse * 0.14);
      j.group.position.y = j.basePos.y + Math.sin(elapsed * 0.65 * j.speed + j.phase) * 1.4;
      j.group.position.x = j.basePos.x + Math.cos(elapsed * 0.4 + j.phase) * 0.9;
      j.group.rotation.z = Math.sin(elapsed * 0.55 + j.phase) * 0.1;
    });

    this.fishData.forEach((f, i) => {
      const a = f.angle + elapsed * f.speed * fSpeed;
      const x = Math.cos(a) * f.radius;
      const z = Math.sin(a) * (f.radius * 0.65);
      const y = f.y + Math.sin(elapsed * 1.4 + f.bob) * 0.45;
      this.dummy.position.set(x, y, z);
      this.dummy.rotation.set(0, -a, 0);
      this.dummy.updateMatrix();
      this.fishSchool.setMatrixAt(i, this.dummy.matrix);
    });
    this.fishSchool.instanceMatrix.needsUpdate = true;

    this.kelp.forEach((k, i) => {
      k.rotation.z = Math.sin(elapsed * 1.1 + i) * 0.14;
    });

    const attr = this.bubbles.geometry.getAttribute('position') as THREE.BufferAttribute;
    this.bubbles.geometry.setDrawRange(
      0,
      Math.floor(attr.count * Math.min(1, this.general?.particleDensity ?? 1.0))
    );
    for (let i = 0; i < attr.count; i++) {
      let y = this.bubblePos[i * 3 + 1] + (1.2 + (i % 4) * 0.35) * dt;
      if (y > 16) y = -8;
      this.bubblePos[i * 3 + 1] = y;
    }
    attr.needsUpdate = true;

    this.camera.position.x = Math.sin(elapsed * 0.12) * 2.8 * camMove + mouse.x * 2.8;
    this.camera.position.y = 2.0 + Math.cos(elapsed * 0.15) * 0.9 * camMove + mouse.y * 1.6;
    this.camera.lookAt(0, 0.5, 0);
  }

  applySettings(general: GeneralWallpaperSettings, specific: SpecificWallpaperSettings): void {
    this.general = general;
    this.specific = { ...this.specific, ...specific };
    const wc = String(this.specific.waterColor ?? '#031d33');
    this.scene.background = new THREE.Color(wc);
    if (this.scene.fog instanceof THREE.FogExp2) {
      this.scene.fog.color.set(wc);
    }
    const jg = String(this.specific.jellyGlow ?? '#22d3ee');
    this.jellyfish.forEach((j) => {
      const m = j.bell.material as THREE.MeshStandardMaterial;
      m.color.set(jg);
      m.emissive.set(jg);
    });
    const rayInt = Number(this.specific.rayIntensity ?? 0.9);
    this.sunShafts.forEach((s) => {
      (s.material as THREE.MeshBasicMaterial).opacity = 0.04 + 0.05 * rayInt;
    });
    this.ambient.intensity = 0.65 * general.ambientLighting;
  }

  dispose(): void {
    disposeObject3D(this.scene);
    this.jellyfish = [];
    this.fishData = [];
    this.sunShafts = [];
    this.kelp = [];
  }
}
