import * as THREE from 'three';

export function disposeObject3D(root: THREE.Object3D): { geometries: number; materials: number; textures: number } {
  const geoSet = new Set<THREE.BufferGeometry>();
  const matSet = new Set<THREE.Material>();
  const texSet = new Set<THREE.Texture>();

  root.traverse((obj) => {
    const mesh = obj as THREE.Mesh & {
      geometry?: THREE.BufferGeometry;
      material?: THREE.Material | THREE.Material[];
    };
    if (mesh.geometry) {
      geoSet.add(mesh.geometry);
    }
    if (mesh.material) {
      const mats = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
      for (const m of mats) {
        matSet.add(m);
        for (const value of Object.values(m)) {
          if (value instanceof THREE.Texture) {
            texSet.add(value);
          }
        }
      }
    }
  });

  for (const t of texSet) t.dispose();
  for (const m of matSet) m.dispose();
  for (const g of geoSet) g.dispose();

  return {
    geometries: geoSet.size,
    materials: matSet.size,
    textures: texSet.size,
  };
}

export function createSoftParticleTexture(size = 64): THREE.CanvasTexture | null {
  if (typeof document === 'undefined') return null;
  const canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;
  const grad = ctx.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
  grad.addColorStop(0, 'rgba(255,255,255,1)');
  grad.addColorStop(0.28, 'rgba(255,255,255,0.72)');
  grad.addColorStop(0.65, 'rgba(255,255,255,0.16)');
  grad.addColorStop(1, 'rgba(255,255,255,0)');
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, size, size);
  const tex = new THREE.CanvasTexture(canvas);
  tex.needsUpdate = true;
  return tex;
}

export function createBuildingWindowTexture(accentA = '#38bdf8', accentB = '#ec4899'): THREE.CanvasTexture | null {
  if (typeof document === 'undefined') return null;
  const canvas = document.createElement('canvas');
  canvas.width = 256;
  canvas.height = 512;
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;
  ctx.fillStyle = '#050814';
  ctx.fillRect(0, 0, 256, 512);

  for (let row = 0; row < 48; row++) {
    const litRow = Math.random() > 0.25;
    for (let col = 0; col < 16; col++) {
      if (!litRow || Math.random() > 0.58) continue;
      const roll = Math.random();
      ctx.fillStyle =
        roll > 0.72 ? accentA : roll > 0.45 ? accentB : roll > 0.2 ? '#fef08a' : '#93c5fd';
      ctx.globalAlpha = 0.45 + Math.random() * 0.55;
      ctx.fillRect(col * 16 + 3, row * 10.6 + 2, 10, 6);
    }
  }
  ctx.globalAlpha = 1;
  const tex = new THREE.CanvasTexture(canvas);
  tex.wrapS = THREE.RepeatWrapping;
  tex.wrapT = THREE.RepeatWrapping;
  tex.colorSpace = THREE.SRGBColorSpace;
  return tex;
}

export function createStarfieldPoints(
  count: number,
  radiusMin: number,
  radiusMax: number,
  colorHexes: string[] = ['#e0f2fe', '#93c5fd', '#c4b5fd', '#fde68a']
): THREE.Points {
  const positions = new Float32Array(count * 3);
  const colors = new Float32Array(count * 3);
  const c = new THREE.Color();

  for (let i = 0; i < count; i++) {
    const r = radiusMin + Math.random() * (radiusMax - radiusMin);
    const theta = Math.random() * Math.PI * 2;
    const phi = Math.acos(2 * Math.random() - 1);
    positions[i * 3] = r * Math.sin(phi) * Math.cos(theta);
    positions[i * 3 + 1] = r * Math.sin(phi) * Math.sin(theta);
    positions[i * 3 + 2] = r * Math.cos(phi);

    c.set(colorHexes[i % colorHexes.length]);
    const bright = 0.55 + Math.random() * 0.45;
    colors[i * 3] = c.r * bright;
    colors[i * 3 + 1] = c.g * bright;
    colors[i * 3 + 2] = c.b * bright;
  }

  const geo = new THREE.BufferGeometry();
  geo.setAttribute('position', new THREE.BufferAttribute(positions, 3));
  geo.setAttribute('color', new THREE.BufferAttribute(colors, 3));
  const mat = new THREE.PointsMaterial({
    size: 0.45,
    vertexColors: true,
    transparent: true,
    opacity: 0.9,
    depthWrite: false,
    blending: THREE.AdditiveBlending,
    sizeAttenuation: true,
    map: createSoftParticleTexture() ?? undefined,
  });
  return new THREE.Points(geo, mat);
}

export interface WebGLCheckResult {
  supported: boolean;
  version: string;
  renderer: string;
  reason?: string;
}

export function checkWebGLSupport(): WebGLCheckResult {
  if (typeof document === 'undefined') {
    return { supported: false, version: 'none', renderer: 'headless', reason: 'No DOM available' };
  }
  try {
    const canvas = document.createElement('canvas');
    const gl =
      canvas.getContext('webgl2', { antialias: true, powerPreference: 'high-performance' }) ||
      canvas.getContext('webgl');
    if (!gl) {
      return {
        supported: false,
        version: 'none',
        renderer: 'unavailable',
        reason: 'WebGL context could not be initialized on this GPU/driver.',
      };
    }
    const ext = gl.getExtension('WEBGL_debug_renderer_info');
    const renderer = ext
      ? String(gl.getParameter(ext.UNMASKED_RENDERER_WEBGL))
      : String(gl.getParameter(gl.RENDERER));
    const version = String(gl.getParameter(gl.VERSION));
    return { supported: true, version, renderer };
  } catch (err) {
    return {
      supported: false,
      version: 'none',
      renderer: 'error',
      reason: err instanceof Error ? err.message : String(err),
    };
  }
}

export function seededRandom(seed: number): () => number {
  let s = seed % 2147483647;
  if (s <= 0) s += 2147483646;
  return () => {
    s = (s * 16807) % 2147483647;
    return (s - 1) / 2147483646;
  };
}
