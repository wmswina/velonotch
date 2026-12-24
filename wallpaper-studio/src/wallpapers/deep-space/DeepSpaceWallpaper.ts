import * as THREE from 'three';
import {
  GeneralWallpaperSettings,
  SpecificWallpaperSettings,
  WallpaperScene,
} from '../../types/wallpaper';
import { NEBULA_DOME_FRAGMENT, NEBULA_DOME_VERTEX } from '../../engine/shaders/commonShaders';
import {
  createSoftParticleTexture,
  createStarfieldPoints,
  disposeObject3D,
  seededRandom,
} from '../../engine/utils/sceneHelpers';

export class DeepSpaceWallpaper implements WallpaperScene {
  private scene!: THREE.Scene;
  private camera!: THREE.PerspectiveCamera;
  private nebulaMat!: THREE.ShaderMaterial;
  private planet!: THREE.Mesh;
  private ringGroup!: THREE.Group;
  private stars!: THREE.Points;
  private asteroids!: THREE.InstancedMesh;
  private moon!: THREE.Mesh;
  private sunLight!: THREE.DirectionalLight;

  private general!: GeneralWallpaperSettings;
  private specific: SpecificWallpaperSettings = {
    planetColor: '#38bdf8',
    nebulaIntensity: 0.9,
    starDensity: 1.0,
    orbitSpeed: 1.0,
    cameraDistance: 19,
  };

  createScene(): THREE.Scene {
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color('#02040a');
    return this.scene;
  }

  createCamera(aspect: number): THREE.PerspectiveCamera {
    this.camera = new THREE.PerspectiveCamera(48, aspect, 0.2, 320);
    this.camera.position.set(0, 4.5, 19);
    this.camera.lookAt(0, 0, 0);
    return this.camera;
  }

  createLights(): void {
    this.scene.add(new THREE.AmbientLight('#1e293b', 0.45));
    this.sunLight = new THREE.DirectionalLight('#fef9c3', 2.4);
    this.sunLight.position.set(22, 10, 14);
    this.scene.add(this.sunLight);
    const rim = new THREE.DirectionalLight('#38bdf8', 0.75);
    rim.position.set(-18, -6, -12);
    this.scene.add(rim);
  }

  createObjects(): void {
    const rand = seededRandom(777);

    // Custom GLSL Nebula sky dome
    this.nebulaMat = new THREE.ShaderMaterial({
      vertexShader: NEBULA_DOME_VERTEX,
      fragmentShader: NEBULA_DOME_FRAGMENT,
      side: THREE.BackSide,
      depthWrite: false,
      uniforms: {
        uTime: { value: 0 },
        uIntensity: { value: 0.9 },
        uColorA: { value: new THREE.Color('#1d4ed8') },
        uColorB: { value: new THREE.Color('#9333ea') },
      },
    });
    this.scene.add(new THREE.Mesh(new THREE.SphereGeometry(120, 32, 32), this.nebulaMat));

    // Gas giant planet
    const planetMat = new THREE.MeshStandardMaterial({
      color: '#38bdf8',
      roughness: 0.62,
      metalness: 0.12,
    });
    this.planet = new THREE.Mesh(new THREE.SphereGeometry(4.2, 48, 48), planetMat);
    this.planet.rotation.z = 0.26;
    this.scene.add(this.planet);

    // Atmospheric Fresnel glow shell
    const halo = new THREE.Mesh(
      new THREE.SphereGeometry(4.48, 36, 36),
      new THREE.MeshBasicMaterial({
        color: '#7dd3fc',
        transparent: true,
        opacity: 0.16,
        side: THREE.BackSide,
        blending: THREE.AdditiveBlending,
      })
    );
    this.planet.add(halo);

    // Multi-band rotating particle planetary rings
    this.ringGroup = new THREE.Group();
    this.ringGroup.rotation.x = Math.PI * 0.42;
    this.ringGroup.rotation.y = 0.24;
    const ringCount = 2400;
    const rPos = new Float32Array(ringCount * 3);
    const rCol = new Float32Array(ringCount * 3);
    const c = new THREE.Color();
    for (let i = 0; i < ringCount; i++) {
      const a = rand() * Math.PI * 2;
      const band = rand() > 0.4 ? 5.6 + rand() * 2.2 : 8.2 + rand() * 1.4;
      rPos[i * 3] = Math.cos(a) * band;
      rPos[i * 3 + 1] = Math.sin(a) * band;
      rPos[i * 3 + 2] = (rand() - 0.5) * 0.14;
      c.set(rand() > 0.5 ? '#bae6fd' : '#c4b5fd');
      rCol[i * 3] = c.r;
      rCol[i * 3 + 1] = c.g;
      rCol[i * 3 + 2] = c.b;
    }
    const rGeo = new THREE.BufferGeometry();
    rGeo.setAttribute('position', new THREE.BufferAttribute(rPos, 3));
    rGeo.setAttribute('color', new THREE.BufferAttribute(rCol, 3));
    this.ringGroup.add(
      new THREE.Points(
        rGeo,
        new THREE.PointsMaterial({
          size: 0.18,
          vertexColors: true,
          transparent: true,
          opacity: 0.8,
          depthWrite: false,
          blending: THREE.AdditiveBlending,
          map: createSoftParticleTexture(32) ?? undefined,
        })
      )
    );
    this.scene.add(this.ringGroup);

    // Orbiting moon
    this.moon = new THREE.Mesh(
      new THREE.SphereGeometry(0.68, 24, 24),
      new THREE.MeshStandardMaterial({ color: '#cbd5e1', roughness: 0.9 })
    );
    this.scene.add(this.moon);

    // Instanced asteroid belt
    const aCount = 90;
    const aGeo = new THREE.DodecahedronGeometry(0.28, 0);
    const aMat = new THREE.MeshStandardMaterial({
      color: '#94a3b8',
      roughness: 0.92,
      flatShading: true,
    });
    this.asteroids = new THREE.InstancedMesh(aGeo, aMat, aCount);
    const dummy = new THREE.Object3D();
    for (let i = 0; i < aCount; i++) {
      const ang = rand() * Math.PI * 2;
      const rad = 11.2 + rand() * 5.0;
      dummy.position.set(Math.cos(ang) * rad, (rand() - 0.5) * 3.0, Math.sin(ang) * rad);
      dummy.rotation.set(rand() * 3, rand() * 3, rand() * 3);
      dummy.scale.setScalar(0.5 + rand() * 1.4);
      dummy.updateMatrix();
      this.asteroids.setMatrixAt(i, dummy.matrix);
    }
    this.asteroids.instanceMatrix.needsUpdate = true;
    this.scene.add(this.asteroids);

    // Starfield
    this.stars = createStarfieldPoints(2200, 32, 110);
    this.scene.add(this.stars);
  }

  update(_dt: number, elapsed: number, mouse: { x: number; y: number }): void {
    const orbit = Number(this.specific.orbitSpeed ?? 1.0);
    const camDist = Number(this.specific.cameraDistance ?? 19);
    const camMove = this.general?.cameraMovement ?? 1.0;

    this.nebulaMat.uniforms.uTime.value = elapsed;
    this.planet.rotation.y = elapsed * 0.08 * orbit;
    this.ringGroup.rotation.z = elapsed * 0.05 * orbit;
    this.asteroids.rotation.y = elapsed * 0.03 * orbit;
    this.stars.rotation.y = elapsed * 0.008;

    const mAngle = elapsed * 0.25 * orbit;
    this.moon.position.set(Math.cos(mAngle) * 10.2, Math.sin(mAngle * 0.7) * 2.2, Math.sin(mAngle) * 8.8);

    const starAttr = this.stars.geometry.getAttribute('position') as THREE.BufferAttribute;
    const starDens = Number(this.specific.starDensity ?? 1.0) * (this.general?.particleDensity ?? 1.0);
    this.stars.geometry.setDrawRange(0, Math.floor(starAttr.count * Math.min(1, Math.max(0.2, starDens))));

    this.camera.position.x = Math.sin(elapsed * 0.09) * 3.8 * camMove + mouse.x * 3.0;
    this.camera.position.y = 4.2 + Math.cos(elapsed * 0.08) * 1.4 * camMove + mouse.y * 2.0;
    this.camera.position.z = camDist;
    this.camera.lookAt(0, 0, 0);
  }

  applySettings(general: GeneralWallpaperSettings, specific: SpecificWallpaperSettings): void {
    this.general = general;
    this.specific = { ...this.specific, ...specific };
    (this.planet.material as THREE.MeshStandardMaterial).color.set(
      String(this.specific.planetColor ?? '#38bdf8')
    );
    this.nebulaMat.uniforms.uIntensity.value = Number(this.specific.nebulaIntensity ?? 0.9);
    this.sunLight.intensity = 2.0 * (0.65 + 0.35 * general.ambientLighting);
  }

  dispose(): void {
    disposeObject3D(this.scene);
  }
}
