import * as THREE from 'three';
import {
  GeneralWallpaperSettings,
  SpecificWallpaperSettings,
  WallpaperScene,
} from '../../types/wallpaper';
import { DIGITAL_TUNNEL_FRAGMENT, DIGITAL_TUNNEL_VERTEX } from '../../engine/shaders/commonShaders';
import { createSoftParticleTexture, disposeObject3D, seededRandom } from '../../engine/utils/sceneHelpers';

export class DigitalDimensionWallpaper implements WallpaperScene {
  private scene!: THREE.Scene;
  private camera!: THREE.PerspectiveCamera;
  private tunnelMat!: THREE.ShaderMaterial;
  private rings: THREE.Mesh[] = [];
  private polyhedra: { mesh: THREE.Mesh; speed: number; axis: THREE.Vector3 }[] = [];
  private streams!: THREE.Points;
  private streamPos!: Float32Array;
  private ambient!: THREE.AmbientLight;

  private general!: GeneralWallpaperSettings;
  private specific: SpecificWallpaperSettings = {
    colorA: '#00f0ff',
    colorB: '#a855f7',
    tunnelSpeed: 1.0,
    gridIntensity: 1.25,
  };

  createScene(): THREE.Scene {
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color('#040510');
    this.scene.fog = new THREE.FogExp2('#040510', 0.025);
    return this.scene;
  }

  createCamera(aspect: number): THREE.PerspectiveCamera {
    this.camera = new THREE.PerspectiveCamera(68, aspect, 0.2, 180);
    this.camera.position.set(0, 0, 12);
    this.camera.lookAt(0, 0, -30);
    return this.camera;
  }

  createLights(): void {
    this.ambient = new THREE.AmbientLight('#6366f1', 0.7);
    this.scene.add(this.ambient);
    const p1 = new THREE.PointLight('#00f0ff', 28, 60);
    p1.position.set(0, 0, 4);
    this.scene.add(p1);
  }

  createObjects(): void {
    const rand = seededRandom(1337);

    // Infinite GLSL neon cyber tunnel
    this.tunnelMat = new THREE.ShaderMaterial({
      vertexShader: DIGITAL_TUNNEL_VERTEX,
      fragmentShader: DIGITAL_TUNNEL_FRAGMENT,
      side: THREE.BackSide,
      transparent: true,
      uniforms: {
        uTime: { value: 0 },
        uGridIntensity: { value: 1.25 },
        uColorA: { value: new THREE.Color('#00f0ff') },
        uColorB: { value: new THREE.Color('#a855f7') },
      },
    });
    const tunnel = new THREE.Mesh(new THREE.CylinderGeometry(11, 11, 110, 32, 1, true), this.tunnelMat);
    tunnel.rotation.x = Math.PI / 2;
    tunnel.position.z = -38;
    this.scene.add(tunnel);

    // Pulsing geometric energy rings
    const ringGeo = new THREE.TorusGeometry(6.2, 0.12, 12, 6);
    for (let i = 0; i < 12; i++) {
      const mat = new THREE.MeshBasicMaterial({
        color: i % 2 === 0 ? '#00f0ff' : '#a855f7',
        transparent: true,
        opacity: 0.75,
      });
      const ring = new THREE.Mesh(ringGeo, mat);
      ring.position.z = 8 - i * 8.5;
      ring.rotation.z = i * 0.4;
      this.rings.push(ring);
      this.scene.add(ring);
    }

    // Floating wireframe digital polyhedra
    const shapes = [
      new THREE.OctahedronGeometry(1.1, 0),
      new THREE.IcosahedronGeometry(0.95, 0),
      new THREE.TetrahedronGeometry(1.2, 0),
    ];
    for (let i = 0; i < 10; i++) {
      const mesh = new THREE.Mesh(
        shapes[i % shapes.length],
        new THREE.MeshBasicMaterial({
          color: i % 2 === 0 ? '#38bdf8' : '#d8b4fe',
          wireframe: true,
          transparent: true,
          opacity: 0.85,
        })
      );
      const ang = (i / 10) * Math.PI * 2;
      const rad = 2.8 + rand() * 3.8;
      mesh.position.set(Math.cos(ang) * rad, Math.sin(ang) * rad, -4 - rand() * 38);
      this.polyhedra.push({
        mesh,
        speed: 0.5 + rand() * 1.1,
        axis: new THREE.Vector3(rand(), rand(), rand()).normalize(),
      });
      this.scene.add(mesh);
    }

    // High-speed data particle streams
    const count = 900;
    this.streamPos = new Float32Array(count * 3);
    for (let i = 0; i < count; i++) {
      const ang = rand() * Math.PI * 2;
      const rad = 1.5 + rand() * 8.8;
      this.streamPos[i * 3] = Math.cos(ang) * rad;
      this.streamPos[i * 3 + 1] = Math.sin(ang) * rad;
      this.streamPos[i * 3 + 2] = -70 + rand() * 88;
    }
    const sGeo = new THREE.BufferGeometry();
    sGeo.setAttribute('position', new THREE.BufferAttribute(this.streamPos, 3));
    this.streams = new THREE.Points(
      sGeo,
      new THREE.PointsMaterial({
        color: '#67e8f9',
        size: 0.3,
        transparent: true,
        opacity: 0.85,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
        map: createSoftParticleTexture(32) ?? undefined,
      })
    );
    this.scene.add(this.streams);
  }

  update(dt: number, elapsed: number, mouse: { x: number; y: number }): void {
    const speed = Number(this.specific.tunnelSpeed ?? 1.0);
    const camMove = this.general?.cameraMovement ?? 1.0;

    this.tunnelMat.uniforms.uTime.value = elapsed * speed;

    this.rings.forEach((ring, i) => {
      ring.position.z += 12 * speed * dt;
      if (ring.position.z > 14) ring.position.z -= 102;
      ring.rotation.z += (i % 2 === 0 ? 0.35 : -0.35) * dt;
      const scale = 0.92 + 0.14 * Math.sin(elapsed * 2.5 + i);
      ring.scale.setScalar(scale);
    });

    this.polyhedra.forEach((p) => {
      p.mesh.rotateOnAxis(p.axis, p.speed * dt);
      p.mesh.position.z += 9 * speed * dt;
      if (p.mesh.position.z > 12) p.mesh.position.z = -46;
    });

    const attr = this.streams.geometry.getAttribute('position') as THREE.BufferAttribute;
    this.streams.geometry.setDrawRange(
      0,
      Math.floor(attr.count * Math.min(1, this.general?.particleDensity ?? 1.0))
    );
    for (let i = 0; i < attr.count; i++) {
      let z = this.streamPos[i * 3 + 2] + 24 * speed * dt;
      if (z > 14) z = -70;
      this.streamPos[i * 3 + 2] = z;
    }
    attr.needsUpdate = true;

    this.camera.position.x = Math.sin(elapsed * 0.4) * 1.1 * camMove + mouse.x * 2.4;
    this.camera.position.y = Math.cos(elapsed * 0.32) * 0.9 * camMove + mouse.y * 1.8;
    this.camera.lookAt(mouse.x * 1.2, mouse.y * 0.9, -30);
  }

  applySettings(general: GeneralWallpaperSettings, specific: SpecificWallpaperSettings): void {
    this.general = general;
    this.specific = { ...this.specific, ...specific };
    const ca = String(this.specific.colorA ?? '#00f0ff');
    const cb = String(this.specific.colorB ?? '#a855f7');
    this.tunnelMat.uniforms.uColorA.value.set(ca);
    this.tunnelMat.uniforms.uColorB.value.set(cb);
    this.tunnelMat.uniforms.uGridIntensity.value = Number(this.specific.gridIntensity ?? 1.25);
    this.rings.forEach((r, i) => {
      (r.material as THREE.MeshBasicMaterial).color.set(i % 2 === 0 ? ca : cb);
    });
    this.ambient.intensity = 0.7 * general.ambientLighting;
  }

  dispose(): void {
    disposeObject3D(this.scene);
    this.rings = [];
    this.polyhedra = [];
  }
}
