import * as THREE from 'three';
import {
  GeneralWallpaperSettings,
  SpecificWallpaperSettings,
  WallpaperScene,
} from '../../types/wallpaper';
import { LIQUID_CHROME_FRAGMENT, LIQUID_CHROME_VERTEX } from '../../engine/shaders/commonShaders';
import { disposeObject3D } from '../../engine/utils/sceneHelpers';

export class LiquidChromeWallpaper implements WallpaperScene {
  private scene!: THREE.Scene;
  private camera!: THREE.PerspectiveCamera;
  private chromeMat!: THREE.ShaderMaterial;
  private heroMesh!: THREE.Mesh;
  private orbs: { mesh: THREE.Mesh; radius: number; speed: number; phase: number; y: number }[] = [];
  private ambient!: THREE.AmbientLight;
  private general!: GeneralWallpaperSettings;
  private specific: SpecificWallpaperSettings = {
    chromeTint: '#dce8f8',
    iridescence: 0.65,
    morphSpeed: 1.0,
    amplitude: 0.48,
  };

  createScene(): THREE.Scene {
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color('#05070e');
    this.scene.fog = new THREE.FogExp2('#05070e', 0.045);
    return this.scene;
  }

  createCamera(aspect: number): THREE.PerspectiveCamera {
    this.camera = new THREE.PerspectiveCamera(44, aspect, 0.1, 100);
    this.camera.position.set(0, 0.6, 8.2);
    this.camera.lookAt(0, 0, 0);
    return this.camera;
  }

  createLights(): void {
    this.ambient = new THREE.AmbientLight('#94a3b8', 0.6);
    this.scene.add(this.ambient);
    const l1 = new THREE.PointLight('#38bdf8', 35, 30);
    l1.position.set(5, 4, 4);
    const l2 = new THREE.PointLight('#c084fc', 30, 30);
    l2.position.set(-5, -3, 3);
    this.scene.add(l1, l2);
  }

  createObjects(): void {
    this.chromeMat = new THREE.ShaderMaterial({
      vertexShader: LIQUID_CHROME_VERTEX,
      fragmentShader: LIQUID_CHROME_FRAGMENT,
      uniforms: {
        uTime: { value: 0 },
        uAmplitude: { value: 0.48 },
        uFrequency: { value: 0.92 },
        uIridescence: { value: 0.65 },
        uBaseTint: { value: new THREE.Color('#dce8f8') },
      },
    });

    this.heroMesh = new THREE.Mesh(new THREE.IcosahedronGeometry(2.0, 5), this.chromeMat);
    this.scene.add(this.heroMesh);

    const orbGeo = new THREE.SphereGeometry(0.45, 32, 32);
    for (let i = 0; i < 6; i++) {
      const m = new THREE.Mesh(orbGeo, this.chromeMat);
      const radius = 3.2 + (i % 3) * 0.7;
      this.orbs.push({
        mesh: m,
        radius,
        speed: 0.35 + i * 0.08,
        phase: (i / 6) * Math.PI * 2,
        y: (i % 2 === 0 ? 1 : -1) * (0.4 + (i % 3) * 0.5),
      });
      this.scene.add(m);
    }

    // Subtle dark studio reflective floor
    const floor = new THREE.Mesh(
      new THREE.CircleGeometry(14, 48),
      new THREE.MeshStandardMaterial({
        color: '#070a14',
        roughness: 0.16,
        metalness: 0.9,
      })
    );
    floor.rotation.x = -Math.PI / 2;
    floor.position.y = -3.4;
    this.scene.add(floor);
  }

  update(_dt: number, elapsed: number, mouse: { x: number; y: number }): void {
    const morphSpeed = Number(this.specific.morphSpeed ?? 1.0);
    const camMove = this.general?.cameraMovement ?? 1.0;

    this.chromeMat.uniforms.uTime.value = elapsed * morphSpeed;
    this.heroMesh.rotation.y = elapsed * 0.18;
    this.heroMesh.rotation.x = Math.sin(elapsed * 0.25) * 0.16;

    this.orbs.forEach((o) => {
      const a = elapsed * o.speed + o.phase;
      o.mesh.position.set(
        Math.cos(a) * o.radius,
        o.y + Math.sin(elapsed * 0.9 + o.phase) * 0.55,
        Math.sin(a) * o.radius * 0.7
      );
      const s = 0.65 + 0.35 * Math.sin(elapsed * 1.1 + o.phase);
      o.mesh.scale.setScalar(s);
    });

    this.camera.position.x = Math.sin(elapsed * 0.15) * 1.2 * camMove + mouse.x * 1.8;
    this.camera.position.y = 0.5 + Math.cos(elapsed * 0.12) * 0.6 * camMove + mouse.y * 1.2;
    this.camera.lookAt(0, 0, 0);
  }

  applySettings(general: GeneralWallpaperSettings, specific: SpecificWallpaperSettings): void {
    this.general = general;
    this.specific = { ...this.specific, ...specific };
    this.chromeMat.uniforms.uAmplitude.value = Number(this.specific.amplitude ?? 0.48);
    this.chromeMat.uniforms.uIridescence.value = Number(this.specific.iridescence ?? 0.65);
    this.chromeMat.uniforms.uBaseTint.value.set(String(this.specific.chromeTint ?? '#dce8f8'));
    this.ambient.intensity = 0.6 * general.ambientLighting;
  }

  dispose(): void {
    disposeObject3D(this.scene);
    this.orbs = [];
  }
}
