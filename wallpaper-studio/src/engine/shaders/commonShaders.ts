export const SIMPLEX_NOISE_3D_GLSL = /* glsl */ `
vec4 permute(vec4 x){return mod(((x*34.0)+1.0)*x, 289.0);}
vec4 taylorInvSqrt(vec4 r){return 1.79284291400159 - 0.85373472095314 * r;}

float snoise(vec3 v){
  const vec2 C = vec2(1.0/6.0, 1.0/3.0);
  const vec4 D = vec4(0.0, 0.5, 1.0, 2.0);
  vec3 i  = floor(v + dot(v, C.yyy));
  vec3 x0 = v - i + dot(i, C.xxx);
  vec3 g = step(x0.yzx, x0.xyz);
  vec3 l = 1.0 - g;
  vec3 i1 = min(g.xyz, l.zxy);
  vec3 i2 = max(g.xyz, l.zxy);
  vec3 x1 = x0 - i1 + C.xxx;
  vec3 x2 = x0 - i2 + C.yyy;
  vec3 x3 = x0 - D.yyy;
  i = mod(i, 289.0);
  vec4 p = permute(permute(permute(
             i.z + vec4(0.0, i1.z, i2.z, 1.0))
           + i.y + vec4(0.0, i1.y, i2.y, 1.0))
           + i.x + vec4(0.0, i1.x, i2.x, 1.0));
  float n_ = 0.142857142857;
  vec3 ns = n_ * D.wyz - D.xzx;
  vec4 j = p - 49.0 * floor(p * ns.z * ns.z);
  vec4 x_ = floor(j * ns.z);
  vec4 y_ = floor(j - 7.0 * x_);
  vec4 x = x_ * ns.x + ns.yyyy;
  vec4 y = y_ * ns.x + ns.yyyy;
  vec4 h = 1.0 - abs(x) - abs(y);
  vec4 b0 = vec4(x.xy, y.xy);
  vec4 b1 = vec4(x.zw, y.zw);
  vec4 s0 = floor(b0)*2.0 + 1.0;
  vec4 s1 = floor(b1)*2.0 + 1.0;
  vec4 sh = -step(h, vec4(0.0));
  vec4 a0 = b0.xzyw + s0.xzyw*sh.xxyy;
  vec4 a1 = b1.xzyw + s1.xzyw*sh.zzww;
  vec3 p0 = vec3(a0.xy, h.x);
  vec3 p1 = vec3(a0.zw, h.y);
  vec3 p2 = vec3(a1.xy, h.z);
  vec3 p3 = vec3(a1.zw, h.w);
  vec4 norm = taylorInvSqrt(vec4(dot(p0,p0), dot(p1,p1), dot(p2,p2), dot(p3,p3)));
  p0 *= norm.x; p1 *= norm.y; p2 *= norm.z; p3 *= norm.w;
  vec4 m = max(0.6 - vec4(dot(x0,x0), dot(x1,x1), dot(x2,x2), dot(x3,x3)), 0.0);
  m = m * m;
  return 42.0 * dot(m*m, vec4(dot(p0,x0), dot(p1,x1), dot(p2,x2), dot(p3,x3)));
}

float fbm(vec3 p) {
  float value = 0.0;
  float amp = 0.5;
  for (int i = 0; i < 4; i++) {
    value += amp * snoise(p);
    p *= 2.02;
    amp *= 0.5;
  }
  return value;
}
`;

export const LIQUID_CHROME_VERTEX = /* glsl */ `
uniform float uTime;
uniform float uAmplitude;
uniform float uFrequency;
varying vec3 vNormal;
varying vec3 vWorldPos;
varying float vNoise;

${SIMPLEX_NOISE_3D_GLSL}

void main() {
  vec3 p = position * uFrequency;
  float n = fbm(p + vec3(uTime * 0.25, uTime * 0.18, -uTime * 0.22));
  float n2 = snoise(p * 1.9 - vec3(0.0, uTime * 0.36, uTime * 0.28));
  float disp = (n * 0.72 + n2 * 0.28) * uAmplitude;
  vec3 displaced = position + normal * disp;

  vec3 tangent = normalize(cross(normal, abs(normal.y) > 0.9 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 1.0, 0.0)));
  vec3 bitangent = normalize(cross(normal, tangent));
  float eps = 0.06;
  vec3 pt = position + tangent * eps;
  vec3 pb = position + bitangent * eps;
  float dt = (fbm(pt * uFrequency + vec3(uTime * 0.25, uTime * 0.18, -uTime * 0.22)) * 0.72 + snoise(pt * uFrequency * 1.9 - vec3(0.0, uTime * 0.36, uTime * 0.28)) * 0.28) * uAmplitude;
  float db = (fbm(pb * uFrequency + vec3(uTime * 0.25, uTime * 0.18, -uTime * 0.22)) * 0.72 + snoise(pb * uFrequency * 1.9 - vec3(0.0, uTime * 0.36, uTime * 0.28)) * 0.28) * uAmplitude;
  vec3 dpt = pt + normal * dt;
  vec3 dpb = pb + normal * db;
  vec3 calcNormal = normalize(cross(dpt - displaced, dpb - displaced));

  vec4 world = modelMatrix * vec4(displaced, 1.0);
  vWorldPos = world.xyz;
  vNormal = normalize(mat3(modelMatrix) * mix(normal, calcNormal, 0.85));
  vNoise = disp;
  gl_Position = projectionMatrix * viewMatrix * world;
}
`;

export const LIQUID_CHROME_FRAGMENT = /* glsl */ `
uniform float uTime;
uniform float uIridescence;
uniform vec3 uBaseTint;
varying vec3 vNormal;
varying vec3 vWorldPos;
varying float vNoise;

vec3 palette(float t) {
  return 0.5 + 0.5 * cos(6.28318 * (vec3(1.0) * t + vec3(0.0, 0.33, 0.67)));
}

void main() {
  vec3 N = normalize(vNormal);
  vec3 V = normalize(cameraPosition - vWorldPos);
  vec3 R = reflect(-V, N);
  float fresnel = pow(1.0 - max(dot(N, V), 0.0), 3.0);

  vec3 l1 = normalize(vec3(1.2, 1.5, 1.0));
  vec3 l2 = normalize(vec3(-1.4, -0.4, 1.2));
  vec3 l3 = normalize(vec3(0.2, -1.6, -1.0));
  float spec1 = pow(max(dot(R, l1), 0.0), 48.0);
  float spec2 = pow(max(dot(R, l2), 0.0), 32.0);
  float spec3 = pow(max(dot(R, l3), 0.0), 22.0);

  float horizon = smoothstep(-0.35, 0.75, R.y);
  vec3 env = mix(vec3(0.04, 0.06, 0.11), vec3(0.75, 0.85, 0.98), horizon);
  env += smoothstep(0.65, 0.98, dot(R, normalize(vec3(0.3, 0.8, 0.5)))) * vec3(1.2, 1.25, 1.35);
  env += smoothstep(0.72, 0.99, dot(R, normalize(vec3(-0.9, 0.1, -0.4)))) * vec3(0.55, 0.35, 0.98);

  vec3 irid = palette(fresnel * 1.4 + vNoise * 1.8 + uTime * 0.08 + R.y * 0.35);
  vec3 col = env * uBaseTint;
  col = mix(col, irid * (0.85 + fresnel * 0.85), clamp(fresnel * uIridescence, 0.0, 0.92));
  col += spec1 * vec3(1.0, 0.98, 0.96) * 1.35;
  col += spec2 * vec3(0.45, 0.78, 1.0) * 0.95;
  col += spec3 * vec3(0.95, 0.38, 0.82) * 0.75;

  gl_FragColor = vec4(col, 1.0);
}
`;

export const NEBULA_DOME_VERTEX = /* glsl */ `
varying vec3 vDir;
void main() {
  vDir = normalize(position);
  gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
}
`;

export const NEBULA_DOME_FRAGMENT = /* glsl */ `
uniform float uTime;
uniform float uIntensity;
uniform vec3 uColorA;
uniform vec3 uColorB;
varying vec3 vDir;

${SIMPLEX_NOISE_3D_GLSL}

void main() {
  vec3 d = normalize(vDir);
  float n1 = fbm(d * 2.2 + vec3(uTime * 0.015, -uTime * 0.01, 0.0));
  float n2 = fbm(d * 4.1 - vec3(0.0, uTime * 0.02, uTime * 0.012));
  float band = exp(-pow(d.y * 2.4 + n1 * 0.45, 2.0));
  vec3 col = vec3(0.01, 0.015, 0.035);
  col += uColorA * smoothstep(-0.2, 0.7, n1) * (0.35 + band * 0.85) * uIntensity;
  col += uColorB * smoothstep(0.0, 0.85, n2) * (0.28 + band * 0.75) * uIntensity;
  float stars = pow(max(snoise(d * 72.0), 0.0), 18.0) * 1.25;
  col += vec3(0.88, 0.94, 1.0) * stars;
  gl_FragColor = vec4(col, 1.0);
}
`;

export const WATER_SHIMMER_VERTEX = /* glsl */ `
uniform float uTime;
uniform float uRippleSpeed;
varying vec2 vUv;
varying float vWave;
void main() {
  vUv = uv;
  vec3 p = position;
  float w = sin(p.x * 0.9 + uTime * uRippleSpeed) * 0.045
          + cos(p.y * 1.15 - uTime * uRippleSpeed * 0.8) * 0.035;
  p.z += w;
  vWave = w;
  gl_Position = projectionMatrix * modelViewMatrix * vec4(p, 1.0);
}
`;

export const WATER_SHIMMER_FRAGMENT = /* glsl */ `
uniform float uTime;
uniform vec3 uDeepColor;
uniform vec3 uGlowColor;
uniform float uMoonIntensity;
varying vec2 vUv;
varying float vWave;
void main() {
  vec2 centered = vUv - vec2(0.5, 0.2);
  float shimmer = sin(vUv.x * 95.0 + uTime * 1.8) * sin(vUv.y * 140.0 - uTime * 2.1);
  float path = exp(-pow((vUv.x - 0.5) * 6.5, 2.0)) * smoothstep(0.0, 0.85, 1.0 - abs(centered.y));
  vec3 col = mix(uDeepColor, uGlowColor, clamp(vWave * 6.0 + 0.3, 0.0, 0.6));
  col += uGlowColor * path * (0.35 + 0.25 * shimmer) * uMoonIntensity;
  float rim = smoothstep(0.45, 0.98, length(vUv - 0.5) * 1.8);
  col *= (1.0 - rim * 0.35);
  gl_FragColor = vec4(col, 0.92);
}
`;

export const DIGITAL_TUNNEL_VERTEX = /* glsl */ `
varying vec2 vUv;
varying vec3 vPos;
void main() {
  vUv = uv;
  vPos = position;
  gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
}
`;

export const DIGITAL_TUNNEL_FRAGMENT = /* glsl */ `
uniform float uTime;
uniform float uGridIntensity;
uniform vec3 uColorA;
uniform vec3 uColorB;
varying vec2 vUv;
varying vec3 vPos;
void main() {
  vec2 uv = vec2(vUv.x * 16.0, vUv.y * 28.0 - uTime * 2.8);
  vec2 grid = abs(fract(uv - 0.5) - 0.5) / fwidth(uv);
  float line = 1.0 - min(min(grid.x, grid.y), 1.0);
  float pulse = 0.5 + 0.5 * sin(vUv.y * 18.0 - uTime * 5.0);
  vec3 neon = mix(uColorA, uColorB, 0.5 + 0.5 * sin(vUv.x * 6.283 + uTime * 0.8));
  float depthFade = smoothstep(0.0, 0.28, vUv.y) * (1.0 - smoothstep(0.82, 1.0, vUv.y));
  vec3 col = neon * line * (0.75 + pulse * 0.9) * uGridIntensity * depthFade;
  col += neon * 0.06 * pulse * depthFade;
  gl_FragColor = vec4(col, clamp(line * 0.95 + 0.08, 0.0, 1.0));
}
`;

export const ENERGY_CORE_VERTEX = /* glsl */ `
uniform float uTime;
uniform float uPulse;
varying vec3 vNormal;
varying vec3 vPos;
${SIMPLEX_NOISE_3D_GLSL}
void main() {
  float n = snoise(normal * 2.6 + vec3(uTime * 0.9, -uTime * 0.7, uTime * 0.6));
  vec3 displaced = position + normal * (n * 0.08 * uPulse);
  vNormal = normalize(normalMatrix * normal);
  vPos = displaced;
  gl_Position = projectionMatrix * modelViewMatrix * vec4(displaced, 1.0);
}
`;

export const ENERGY_CORE_FRAGMENT = /* glsl */ `
uniform float uTime;
uniform float uPulse;
uniform vec3 uCoreColor;
varying vec3 vNormal;
varying vec3 vPos;
void main() {
  vec3 N = normalize(vNormal);
  float fresnel = pow(1.0 - abs(N.z), 2.4);
  float bands = 0.5 + 0.5 * sin(vPos.y * 14.0 - uTime * 5.5 + vPos.x * 6.0);
  vec3 col = uCoreColor * (0.9 + fresnel * 1.6 + bands * 0.6) * (0.85 + 0.25 * uPulse);
  col += vec3(1.0) * pow(fresnel, 3.0) * 0.9;
  gl_FragColor = vec4(col, 1.0);
}
`;

export const COMPOSITE_POST_SHADER = {
  uniforms: {
    tDiffuse: { value: null },
    uBrightness: { value: 0.0 },
    uContrast: { value: 1.04 },
    uVignette: { value: 0.28 },
    uGrain: { value: 0.025 },
    uChromatic: { value: 0.001 },
    uTime: { value: 0.0 },
    uFade: { value: 1.0 },
  },
  vertexShader: /* glsl */ `
    varying vec2 vUv;
    void main() {
      vUv = uv;
      gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
    }
  `,
  fragmentShader: /* glsl */ `
    uniform sampler2D tDiffuse;
    uniform float uBrightness;
    uniform float uContrast;
    uniform float uVignette;
    uniform float uGrain;
    uniform float uChromatic;
    uniform float uTime;
    uniform float uFade;
    varying vec2 vUv;

    float rand(vec2 co) {
      return fract(sin(dot(co.xy, vec2(12.9898, 78.233))) * 43758.5453);
    }

    void main() {
      vec2 dir = vUv - 0.5;
      float dist = length(dir);
      vec2 offset = dir * uChromatic * (0.4 + dist * 1.4);

      float r = texture2D(tDiffuse, vUv + offset).r;
      float g = texture2D(tDiffuse, vUv).g;
      float b = texture2D(tDiffuse, vUv - offset).b;
      vec3 col = vec3(r, g, b);

      col = (col - 0.5) * uContrast + 0.5 + uBrightness;
      col = max(col, vec3(0.0));

      float vig = smoothstep(0.92, 0.28, dist * (1.0 + uVignette * 0.45));
      col *= mix(1.0, vig, uVignette);

      float grain = (rand(vUv + fract(uTime * 0.37)) - 0.5) * uGrain;
      col += grain;

      col *= uFade;
      gl_FragColor = vec4(col, 1.0);
    }
  `,
};
