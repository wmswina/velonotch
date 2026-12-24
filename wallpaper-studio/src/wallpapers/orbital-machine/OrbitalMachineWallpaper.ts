import * as THREE from 'three';
import {
  GeneralWallpaperSettings,
  SpecificWallpaperSettings,
  WallpaperScene,
} from '../../types/wallpaper';
import { ENERGY_CORE_FRAGMENT, ENERGY_CORE_VERTEX } from '../../engine/shaders/commonShaders';
import { createSoftParticleTexture, disposeObject3D, seededRandom } from '../../engine/utils/sceneHelpers';

export class OrbitalMachineWallpaper implements WallpaperScene {
  private scene!: THREE.Scene;
  private camera!: THREE.PerspectiveCamera;
  private coreMat!: THREE.ShaderMaterial;
  private rings: THREE.Group[] = [];
  private sparks!: THREE.Points;
  private ambient!: THREE.AmbientLight;
  private coreLight!: THREE.PointLight;

  private general!: GeneralWallpaperSettings;
  private specific: SpecificWallpaperSettings = {
    coreColor: '#38bdf8',
    ringSpeed: 1.0,
    energyPulse: 1.0,
    metalTone: '#94a3b8',
  };

  createScene(): THREE.Scene {
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color('#04060d');
    this.scene.fog = new THREE.FogExp2('#04060d', 0.035);
    return this.scene;
  }

  createCamera(aspect: number): THREE.PerspectiveCamera {
    this.camera = new THREE.PerspectiveCamera(46, aspect, 0.1, 120);
    this.camera.position.set(0, 2.2, 13.5);
    this.camera.lookAt(0, 0, 0);
    return this.camera;
  }

  createLights(): void {
    this.ambient = new THREE.AmbientLight('#475569', 0.7);
    this.scene.add(this.ambient);
    this.coreLight = new THREE.PointLight('#38bdf8', 35, 34);
    this.scene.add(this.coreLight);
    const rim = new THREE.DirectionalLight('#e2e8f0', 1.4);
    rim.position.set(10, 12, 8);
    this.scene.add(rim);
  }

  createObjects(): void {
    const rand = seededRandom(9001);

    // Central plasma energy core
    this.coreMat = new THREE.ShaderMaterial({
      vertexShader: ENERGY_CORE_VERTEX,
      fragmentShader: ENERGY_CORE_FRAGMENT,
      uniforms: {
        uTime: { value: 0 },
        uPulse: { value: 1.0 },
        uCoreColor: { value: new THREE.Color('#38bdf8') },
      },
    });
    this.scene.add(new THREE.Mesh(new THREE.SphereGeometry(1.55, 48, 48), this.coreMat));

    // 4 independently rotating gyroscopic mechanical rings
    const metalMat = new THREE.MeshStandardMaterial({
      color: '#94a3b8',
      roughness: 0.24,
      metalness: 0.92,
    });
    const accentMat = new THREE.MeshBasicMaterial({
      color: '#38bdf8',
      transparent: true,
      opacity: 0.85,
    });

    const radii = [2.6, 3.6, 4.6, 5.6];
    for (let i = 0; i < radii.length; i++) {
      const g = new THREE.Group();
      const r = radii[i];
      const torus = new THREE.Mesh(new THREE.TorusGeometry(r, 0.14 + (i % 2) * 0.06, 16, 72), metalMat);
      g.add(torus);

      // Mechanical nodes / energy capacitors
      const nodeCount = 6 + i * 2;
      for (let n = 0; n < nodeCount; n++) {
        const a = (n / nodeCount) * Math.PI * 2;
        const node = new THREE.Mesh(new THREE.BoxGeometry(0.28, 0.42, 0.34), metalMat);
        node.position.set(Math.cos(a) * r, Math.sin(a) * r, 0);
        node.rotation.z = a;
        g.add(node);

        if (n % 2 === 0) {
          const glow = new THREE.Mesh(new THREE.SphereGeometry(0.11, 8, 8), accentMat);
          glow.position.set(Math.cos(a) * (r + 0.24), Math.sin(a) * (r + 0.24), 0);
          g.add(glow);
        }
      }
      g.rotation.set(rand() * Math.PI, rand() * Math.PI, 0);
      this.rings.push(g);
      this.scene.add(g);
    }

    // Orbiting energy sparks
    const sCount = 680;
    const sPos = new Float32Array(sCount * 3);
    for (let i = 0; i < sCount; i++) {
      const r = 2.0 + rand() * 6.5;
      const t = rand() * Math.PI * 2;
      const p = Math.acos(2 * rand() - 1);
      sPos[i * 3] = r * Math.sin(p) * Math.cos(t);
      sPos[i * 3 + 1] = r * Math.sin(p) * Math.sin(t);
      sPos[i * 3 + 2] = r * Math.cos(p);
    }
    const sGeo = new THREE.BufferGeometry();
    sGeo.setAttribute('position', new THREE.BufferAttribute(sPos, 3));
    this.sparks = new THREE.Points(
      sGeo,
      new THREE.PointsMaterial({
        color: '#7dd3fc',
        size: 0.22,
        transparent: true,
        opacity: 0.85,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
        map: createSoftParticleTexture(32) ?? undefined,
      })
    );
    this.scene.add(this.sparks);
  }

  update(dt: number, elapsed: number, mouse: { x: number; y: number }): void {
    const ringSpeed = Number(this.specific.ringSpeed ?? 1.0);
    const pulse = Number(this.specific.energyPulse ?? 1.0);
    const camMove = this.general?.cameraMovement ?? 1.0;

    this.coreMat.uniforms.uTime.value = elapsed;
    this.coreMat.uniforms.uPulse.value = pulse * (0.85 + 0.25 * Math.sin(elapsed * 3.0));
    this.coreLight.intensity = 28 + 14 * Math.sin(elapsed * 3.0) * pulse;

    this.rings.forEach((r, i) => {
      const dir = i % 2 === 0 ? 1 : -1;
      r.rotation.x += (0.28 + i * 0.08) * dir * ringSpeed * dt;
      r.rotation.y += (0.36 - i * 0.05) * -dir * ringSpeed * dt;
    });

    const attr = this.sparks.geometry.getAttribute('position') as THREE.BufferAttribute;
    this.sparks.geometry.setDrawRange(
      0,
      Math.floor(attr.count * Math.min(1, this.general?.particleDensity ?? 1.0))
    );
    this.sparks.rotation.y = elapsed * 0.14;
    this.sparks.rotation.x = Math.sin(elapsed * 0.18) * 0.2;

    this.camera.position.x = Math.sin(elapsed * 0.15) * 2.8 * camMove + mouse.x * 2.8;
    this.camera.position.y = 2.0 + Math.cos(elapsed * 0.14) * 1.1 * camMove + mouse.y * 1.8;
    this.camera.lookAt(0, 0, 0);
  }

  applySettings(general: GeneralWallpaperSettings, specific: SpecificWallpaperSettings): void {
    this.general = general;
    this.specific = { ...this.specific, ...specific };
    const cc = String(this.specific.coreColor ?? '#38bdf8');
    this.coreMat.uniforms.uCoreColor.value.set(cc);
    this.coreLight.color.set(cc);
    (this.sparks.material as THREE.PointsMaterial).color.set(cc);
    this.ambient.intensity = 0.7 * general.ambientLighting;
  }

  dispose(): void {
    disposeObject3D(this.scene);
    this.rings = [];
  }
}
