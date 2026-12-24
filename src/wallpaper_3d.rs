use std::ffi::c_void;
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC,
    D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_WRITE, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE, D3D11_SAMPLER_DESC,
    D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP,
    D3D11_USAGE_DYNAMIC, D3D11_USAGE_IMMUTABLE, D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device,
    ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGISwapChain1;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{PCSTR, Result};

pub const SCENE_COUNT: usize = 10;

const SCENE_IMAGES: [&[u8]; SCENE_COUNT] = [
    include_bytes!("../assets/wallpapers/01_cyberpunk.jpg"),
    include_bytes!("../assets/wallpapers/02_floating_island.jpg"),
    include_bytes!("../assets/wallpapers/03_liquid_chrome.jpg"),
    include_bytes!("../assets/wallpapers/04_deep_space.jpg"),
    include_bytes!("../assets/wallpapers/05_japanese_dream.jpg"),
    include_bytes!("../assets/wallpapers/06_digital_dimension.jpg"),
    include_bytes!("../assets/wallpapers/07_deep_ocean.jpg"),
    include_bytes!("../assets/wallpapers/08_minimalist_mountains.jpg"),
    include_bytes!("../assets/wallpapers/09_orbital_machine.jpg"),
    include_bytes!("../assets/wallpapers/10_cosmic_tree.jpg"),
];

#[repr(C)]
#[derive(Clone, Copy)]
struct ShaderParams {
    time: f32,
    width: f32,
    height: f32,
    mouse_x: f32,
    mouse_y: f32,
    speed: f32,
    tex_w: f32,
    tex_h: f32,
}

/// Native Rust + Direct3D 11 HLSL Live Wallpaper Engine.
/// Pairs embedded high-detail reference artworks with 10 bespoke ps_5_0 animation shaders
/// (aspect-correct cover framing, 2.5D parallax, fluid water/waterfall advection, aurora,
/// rain, sakura petals, jellyfish pulsing, radial circuit surge, orbital HUD arcs, and chrome sheen).
pub struct D3D11WallpaperEngine {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    rtv: ID3D11RenderTargetView,
    vs: ID3D11VertexShader,
    cbuffer: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    viewport: D3D11_VIEWPORT,
    width: f32,
    height: f32,
    ps_cache: [Option<ID3D11PixelShader>; SCENE_COUNT],
    tex_cache: [Option<(ID3D11ShaderResourceView, f32, f32)>; SCENE_COUNT],
}

impl D3D11WallpaperEngine {
    pub fn new(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        swap_chain: &IDXGISwapChain1,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        unsafe {
            let back_buf: ID3D11Texture2D = swap_chain.GetBuffer(0)?;
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            device.CreateRenderTargetView(&back_buf, None, Some(&mut rtv))?;
            let rtv = rtv.unwrap();

            let vs_blob = compile_hlsl(HLSL_VS, "vs_main\0", "vs_5_0\0")
                .expect("fullscreen triangle VS failed to compile");
            let vs_slice = std::slice::from_raw_parts(
                vs_blob.GetBufferPointer() as *const u8,
                vs_blob.GetBufferSize(),
            );
            let mut vs: Option<ID3D11VertexShader> = None;
            device.CreateVertexShader(vs_slice, None, Some(&mut vs))?;
            let vs = vs.unwrap();

            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<ShaderParams>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                MiscFlags: 0,
                StructureByteStride: 0,
            };
            let mut cbuffer: Option<ID3D11Buffer> = None;
            device.CreateBuffer(&cb_desc, None, Some(&mut cbuffer))?;
            let cbuffer = cbuffer.unwrap();

            let samp_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MipLODBias: 0.0,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                BorderColor: [0.0; 4],
                MinLOD: 0.0,
                MaxLOD: f32::MAX,
            };
            let mut sampler: Option<ID3D11SamplerState> = None;
            device.CreateSamplerState(&samp_desc, Some(&mut sampler))?;
            let sampler = sampler.unwrap();

            let viewport = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: width as f32,
                Height: height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };

            Ok(Self {
                device: device.clone(),
                context: context.clone(),
                rtv,
                vs,
                cbuffer,
                sampler,
                viewport,
                width: width as f32,
                height: height as f32,
                ps_cache: std::array::from_fn(|_| None),
                tex_cache: std::array::from_fn(|_| None),
            })
        }
    }

    fn ensure_pixel_shader(&mut self, scene_idx: usize) -> bool {
        if scene_idx >= SCENE_COUNT {
            return false;
        }
        if self.ps_cache[scene_idx].is_some() {
            return true;
        }
        let src = format!("{HLSL_COMMON}\n{}", SCENE_SHADERS[scene_idx]);
        let Ok(blob) = compile_hlsl(&src, "ps_main\0", "ps_5_0\0") else {
            return false;
        };
        unsafe {
            let bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer() as *const u8,
                blob.GetBufferSize(),
            );
            let mut ps: Option<ID3D11PixelShader> = None;
            if self
                .device
                .CreatePixelShader(bytes, None, Some(&mut ps))
                .is_ok()
            {
                self.ps_cache[scene_idx] = ps;
                return self.ps_cache[scene_idx].is_some();
            }
        }
        false
    }

    fn ensure_texture(&mut self, scene_idx: usize) -> bool {
        if scene_idx >= SCENE_COUNT {
            return false;
        }
        if self.tex_cache[scene_idx].is_some() {
            return true;
        }
        if let Some(entry) = create_texture_srv(&self.device, SCENE_IMAGES[scene_idx]) {
            self.tex_cache[scene_idx] = Some(entry);
            return true;
        }
        false
    }

    pub fn render(&mut self, scene_idx: usize, time_secs: f32, mouse_x: f32, mouse_y: f32) -> bool {
        if !self.ensure_pixel_shader(scene_idx) || !self.ensure_texture(scene_idx) {
            return false;
        }
        let Some(ps) = self.ps_cache[scene_idx].as_ref() else {
            return false;
        };
        let Some((srv, tex_w, tex_h)) = self.tex_cache[scene_idx].as_ref() else {
            return false;
        };

        let params = ShaderParams {
            time: time_secs,
            width: self.width,
            height: self.height,
            mouse_x,
            mouse_y,
            speed: 1.0,
            tex_w: *tex_w,
            tex_h: *tex_h,
        };

        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(
                    &self.cbuffer,
                    0,
                    D3D11_MAP_WRITE_DISCARD,
                    0,
                    Some(&mut mapped),
                )
                .is_err()
            {
                return false;
            }
            std::ptr::copy_nonoverlapping(&params, mapped.pData as *mut ShaderParams, 1);
            self.context.Unmap(&self.cbuffer, 0);

            self.context
                .OMSetRenderTargets(Some(&[Some(self.rtv.clone())]), None);
            self.context.RSSetViewports(Some(&[self.viewport]));
            self.context
                .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.context.IASetInputLayout(None);
            self.context.VSSetShader(&self.vs, None);
            self.context.PSSetShader(ps, None);
            self.context
                .PSSetConstantBuffers(0, Some(&[Some(self.cbuffer.clone())]));
            self.context
                .PSSetShaderResources(0, Some(&[Some(srv.clone())]));
            self.context
                .PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            self.context.Draw(3, 0);
            // Unbind RTV and SRV immediately so Direct2D can share this swap chain safely if mode switches.
            self.context.PSSetShaderResources(0, Some(&[None]));
            self.context.OMSetRenderTargets(None, None);
        }
        true
    }
}

fn decode_image_bgra(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;

        let mut w = 0u32;
        let mut h = 0u32;
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }

        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;

        let stride = w.checked_mul(4)?;
        let total = (stride as usize).checked_mul(h as usize)?;
        let mut pixels = vec![0u8; total];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut pixels)
            .ok()?;
        Some((w, h, pixels))
    }
}

fn create_texture_srv(
    device: &ID3D11Device,
    bytes: &[u8],
) -> Option<(ID3D11ShaderResourceView, f32, f32)> {
    let (w, h, pixels) = decode_image_bgra(bytes)?;
    unsafe {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init_data = D3D11_SUBRESOURCE_DATA {
            pSysMem: pixels.as_ptr() as *const c_void,
            SysMemPitch: w * 4,
            SysMemSlicePitch: 0,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        device
            .CreateTexture2D(&desc, Some(&init_data), Some(&mut tex))
            .ok()?;
        let tex = tex?;
        let mut srv: Option<ID3D11ShaderResourceView> = None;
        device
            .CreateShaderResourceView(&tex, None, Some(&mut srv))
            .ok()?;
        Some((srv?, w as f32, h as f32))
    }
}

fn compile_hlsl(
    source: &str,
    entry_null_terminated: &str,
    target_null_terminated: &str,
) -> std::result::Result<ID3DBlob, String> {
    let mut code: Option<ID3DBlob> = None;
    let mut err: Option<ID3DBlob> = None;
    unsafe {
        let hr = D3DCompile(
            source.as_ptr() as *const c_void,
            source.len(),
            PCSTR::null(),
            None,
            None,
            PCSTR(entry_null_terminated.as_ptr()),
            PCSTR(target_null_terminated.as_ptr()),
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut err),
        );
        if hr.is_err() {
            let msg = err
                .map(|b| {
                    let s = std::slice::from_raw_parts(
                        b.GetBufferPointer() as *const u8,
                        b.GetBufferSize(),
                    );
                    String::from_utf8_lossy(s).to_string()
                })
                .unwrap_or_else(|| format!("D3DCompile failed: {hr:?}"));
            return Err(msg);
        }
        code.ok_or_else(|| "D3DCompile returned null blob".to_string())
    }
}

const HLSL_VS: &str = r#"
struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};
VSOut vs_main(uint id : SV_VertexID) {
    VSOut o;
    float2 p = float2((id << 1) & 2, id & 2);
    o.uv = p;
    o.pos = float4(p * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}
"#;

const HLSL_COMMON: &str = r#"
Texture2D gTex : register(t0);
SamplerState gSampler : register(s0);

cbuffer Params : register(b0) {
    float uTime;
    float uWidth;
    float uHeight;
    float uMouseX;
    float uMouseY;
    float uSpeed;
    float uTexW;
    float uTexH;
};

struct PSIn {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

static const float PI = 3.14159265;

float hash12(float2 p) {
    float3 p3 = frac(float3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return frac((p3.x + p3.y) * p3.z);
}

float noise2(float2 p) {
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    float a = hash12(i);
    float b = hash12(i + float2(1.0, 0.0));
    float c = hash12(i + float2(0.0, 1.0));
    float d = hash12(i + float2(1.0, 1.0));
    return lerp(lerp(a, b, u.x), lerp(c, d, u.x), u.y);
}

float fbm2(float2 p) {
    float v = 0.0;
    float a = 0.5;
    [unroll]
    for (int i = 0; i < 4; i++) {
        v += a * noise2(p);
        p = p * 2.03 + float2(17.1, 31.7);
        a *= 0.5;
    }
    return v;
}

float2x2 rot2(float a) {
    float s = sin(a), c = cos(a);
    return float2x2(c, -s, s, c);
}

float luma(float3 c) {
    return dot(c, float3(0.2126, 0.7152, 0.0722));
}

float3 aces(float3 x) {
    return saturate((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14));
}

float2 coverUV(float2 uv, float zoom, float2 pan, float focusY) {
    float screenAsp = uWidth / max(uHeight, 1.0);
    float texAsp = max(uTexW, 1.0) / max(uTexH, 1.0);
    float2 sc = float2(1.0, 1.0);
    if (screenAsp > texAsp) {
        sc.y = texAsp / screenAsp;
    } else {
        sc.x = screenAsp / texAsp;
    }
    float2 center = float2(0.5, focusY);
    float2 res = (uv - 0.5) * (sc / max(zoom, 1.0)) + center + pan;
    return clamp(res, float2(0.002, 0.002), float2(0.998, 0.998));
}

float3 sampleTex(float2 uv) {
    return gTex.SampleLevel(gSampler, clamp(uv, float2(0.002, 0.002), float2(0.998, 0.998)), 0.0).rgb;
}

float3 flowSample(float2 uv, float2 flowDir, float speed, float scale) {
    float ph0 = frac(uTime * speed);
    float ph1 = frac(ph0 + 0.5);
    float blend = abs(ph0 * 2.0 - 1.0);
    float2 d0 = flowDir * ((ph0 - 0.5) * scale);
    float2 d1 = flowDir * ((ph1 - 0.5) * scale);
    float3 c0 = sampleTex(uv - d0);
    float3 c1 = sampleTex(uv - d1);
    return lerp(c0, c1, blend);
}

float2 aspectDelta(float2 a, float2 b) {
    float asp = uWidth / max(uHeight, 1.0);
    return float2((a.x - b.x) * asp, a.y - b.y);
}
"#;

// 01: Cyberpunk City (rainy neon boulevard, wet puddle ripples, hologram pulse, flying traffic, falling rain)
const SHADER_CYBERPUNK: &str = r#"
float4 ps_main(PSIn inp) : SV_TARGET {
    float t = uTime * uSpeed;
    float2 pan = float2(uMouseX * 0.012 + sin(t * 0.17) * 0.003, -uMouseY * 0.008 + cos(t * 0.13) * 0.002);
    float2 uv = coverUV(inp.uv, 1.04, pan, 0.50);

    // Gentle breeze sway on foreground corner foliage
    float foliageLeft = smoothstep(0.24, 0.04, uv.x) * smoothstep(0.38, 0.06, uv.y);
    float foliageRight = smoothstep(0.76, 0.96, uv.x) * smoothstep(0.96, 0.52, uv.y);
    float foliageMask = saturate(foliageLeft + foliageRight);
    float2 sway = float2(sin(t * 1.4 + uv.y * 12.0), cos(t * 1.1 + uv.x * 10.0)) * 0.0032 * foliageMask;

    // Animated wet-boulevard puddle ripples & neon sheen
    float roadMask = smoothstep(0.52, 0.64, uv.y) * smoothstep(0.99, 0.78, uv.y)
        * smoothstep(0.06, 0.25, uv.x) * smoothstep(0.96, 0.72, uv.x);
    float rWave = sin(uv.x * 82.0 + uv.y * 165.0 - t * 3.8)
        + 0.6 * cos(uv.x * 128.0 - uv.y * 130.0 + t * 4.5);
    float2 puddleOff = float2(rWave * 0.0014, sin(uv.y * 180.0 + t * 3.1) * 0.0009) * roadMask;

    float2 sampleCoord = uv + sway + puddleOff;
    float3 col = sampleTex(sampleCoord);

    // Luminance-keyed magenta & cyan billboard holographic pulse / bloom
    float lum = luma(col);
    float isMag = saturate((col.r * 0.65 + col.b * 0.75 - col.g * 0.95) * 2.2) * smoothstep(0.28, 0.68, lum);
    float isCyn = saturate((col.b * 0.68 + col.g * 0.62 - col.r * 0.85) * 2.2) * smoothstep(0.28, 0.68, lum);
    float scan = 0.88 + 0.12 * sin(uv.y * 220.0 - t * 9.0);
    float magPulse = 0.55 + 0.45 * sin(t * 2.4 + uv.x * 14.0);
    float cynPulse = 0.55 + 0.45 * cos(t * 1.9 + uv.x * 11.0 + 1.3);
    col += float3(0.42, 0.08, 0.52) * isMag * magPulse * scan * 0.36;
    col += float3(0.06, 0.36, 0.50) * isCyn * cynPulse * scan * 0.32;

    // Wet street neon reflection flicker
    float roadGlow = roadMask * smoothstep(0.22, 0.65, lum);
    float shimmer = 0.5 + 0.5 * sin(uv.x * 48.0 + t * 3.2 + noise2(uv * 28.0 + float2(0.0, t * 0.8)) * 4.0);
    col += (float3(0.08, 0.32, 0.48) * isCyn + float3(0.45, 0.08, 0.48) * isMag) * roadGlow * shimmer * 0.42;

    // Animated hovercar light streaks gliding through upper misty skyline
    [unroll]
    for (int j = 0; j < 5; j++) {
        float fj = (float)j;
        float dir = fmod(fj, 2.0) < 0.5 ? 1.0 : -1.0;
        float spd = 0.055 + fj * 0.014;
        float cx = frac(hash12(float2(fj, 1.7)) + t * spd * dir);
        float cy = 0.16 + 0.19 * frac(fj * 0.37);
        float2 d = inp.uv - float2(cx, cy);
        float streak = exp(-abs(d.x) * 26.0) * exp(-abs(d.y) * 260.0);
        float head = exp(-length(aspectDelta(inp.uv, float2(cx, cy))) * 140.0);
        float3 carCol = dir > 0.0 ? float3(0.35, 0.95, 1.0) : float3(1.0, 0.25, 0.58);
        col += carCol * (streak * 0.55 + head * 0.85);
    }

    // Subtle rain splash rings on the lower wet asphalt
    float2 splashUv = uv * float2(18.0, 12.0);
    float2 sCell = floor(splashUv);
    float2 sLocal = frac(splashUv) - 0.5;
    float sRnd = hash12(sCell);
    float sPh = frac(t * 1.9 + sRnd * 7.0);
    float sRing = smoothstep(0.04, 0.0, abs(length(sLocal) - sPh * 0.42)) * (1.0 - sPh) * step(0.62, sRnd);
    col += float3(0.42, 0.78, 1.0) * sRing * roadMask * 0.25;

    // Multi-layer diagonal neon-lit rain streaks
    [unroll]
    for (int k = 0; k < 2; k++) {
        float fk = (float)k;
        float2 ruv = inp.uv * float2(lerp(56.0, 92.0, fk), lerp(5.0, 8.5, fk));
        ruv.x += inp.uv.y * lerp(10.0, 16.0, fk);
        ruv.y -= t * lerp(7.5, 12.0, fk);
        float rid = hash12(float2(floor(ruv.x), fk * 19.0));
        float rMask = step(lerp(0.55, 0.62, fk), rid);
        float rStreak = smoothstep(0.90, 0.995, sin(ruv.y * 2.2 + rid * 41.0))
            * smoothstep(0.42, 0.0, abs(frac(ruv.x) - 0.5));
        float3 rTint = lerp(float3(0.32, 0.88, 1.0), float3(1.0, 0.34, 0.86), saturate((inp.uv.x - 0.4) * 1.5));
        col += rTint * rStreak * rMask * lerp(0.18, 0.13, fk);
    }

    return float4(saturate(col), 1.0);
}
"#;

// 02: Floating Island (bobbing castle island, dual-phase flowing waterfalls, mist, sunbeams, birds)
const SHADER_FLOATING_ISLAND: &str = r#"
float4 ps_main(PSIn inp) : SV_TARGET {
    float t = uTime * uSpeed;
    float bob = sin(t * 0.55) * 0.009;
    float2 basePan = float2(uMouseX * 0.011, -uMouseY * 0.008);
    float2 skyUV = coverUV(inp.uv, 1.05, basePan * 0.45, 0.50);

    // Drifting ambient clouds in the background sky & lower cloud sea
    float3 cloudDrift = flowSample(skyUV, float2(1.0, 0.0), 0.025, 0.032);
    float skyLuma = luma(cloudDrift);

    // Gentle vertical floating bob applied smoothly to the central island region
    float2 islandD = float2((skyUV.x - 0.50) * 1.18, skyUV.y - 0.48);
    float islandMask = smoothstep(0.42, 0.16, length(islandD))
        * smoothstep(0.08, 0.22, skyUV.y) * smoothstep(0.99, 0.85, skyUV.y);
    float2 islUV = coverUV(inp.uv, 1.05, basePan + float2(0.0, bob * islandMask), 0.50);
    float3 col = sampleTex(islUV);

    // Blend softly drifting clouds in outer cloud sea
    float cloudSea = (1.0 - islandMask * 0.85) * smoothstep(0.42, 0.86, skyLuma);
    col = lerp(col, cloudDrift, cloudSea * 0.42);

    // Dual-phase flowing waterfall advection masked strictly to bright low-saturation white cascades
    float cLum = luma(col);
    float cMax = max(col.r, max(col.g, col.b));
    float cMin = min(col.r, min(col.g, col.b));
    float sat = (cMax - cMin) / max(cMax, 0.001);
    float wfZone = smoothstep(0.28, 0.36, islUV.x) * smoothstep(0.70, 0.61, islUV.x)
        * smoothstep(0.20, 0.30, islUV.y) * smoothstep(0.99, 0.90, islUV.y);
    float wfKey = wfZone * smoothstep(0.42, 0.72, cLum) * smoothstep(0.38, 0.12, sat);
    float3 wfFlow = flowSample(islUV, float2(0.0, 1.0), 0.38, 0.055);
    float wfFoam = 0.5 + 0.5 * sin(islUV.y * 85.0 - t * 9.5 + noise2(islUV * 36.0) * 5.0);
    col = lerp(col, wfFlow + float3(0.08, 0.10, 0.12) * wfFoam, wfKey * 0.78);

    // Rising translucent waterfall mist around cascade ledges & underside
    float mistBand = wfZone * (exp(-abs(islUV.y - 0.50) * 18.0) + exp(-abs(islUV.y - 0.86) * 9.0));
    float mistNoise = fbm2(float2(islUV.x * 11.0 + t * 0.12, islUV.y * 8.0 + t * 0.22));
    col += float3(0.88, 0.90, 0.94) * mistBand * mistNoise * 0.24;

    // Warm diagonal golden god-rays from upper-left sun
    float rayCoord = (inp.uv.x * 0.85 - inp.uv.y * 0.55);
    float rays = pow(saturate(sin(rayCoord * 16.0 + t * 0.28) * 0.5 + 0.5), 3.0);
    float sunFalloff = exp(-length(aspectDelta(inp.uv, float2(0.08, 0.36))) * 1.45);
    col += float3(1.0, 0.82, 0.52) * rays * sunFalloff * 0.18;

    // 3 gentle soaring silhouette birds gliding across the upper-right sky
    [unroll]
    for (int i = 0; i < 3; i++) {
        float fi = (float)i;
        float bx = frac(0.62 + fi * 0.12 + t * (0.018 + fi * 0.005));
        float by = 0.14 + fi * 0.06 + sin(t * 1.2 + fi * 2.3) * 0.012;
        float2 bd = aspectDelta(inp.uv, float2(bx, by));
        float flap = sin(t * (5.2 + fi * 0.8) + fi * 1.9) * 0.006;
        float wingY = abs(bd.x) * (0.45 + flap * 45.0) - bd.x * bd.x * 14.0;
        float bird = smoothstep(0.0032, 0.0008, abs(bd.y - wingY)) * smoothstep(0.022, 0.005, abs(bd.x));
        col = lerp(col, float3(0.10, 0.14, 0.20), bird * 0.72);
    }

    // Soft floating golden sunlit dust motes
    [unroll]
    for (int m = 0; m < 10; m++) {
        float fm = (float)m;
        float mx = frac(hash12(float2(fm, 3.1)) + t * (0.008 + 0.004 * frac(fm * 0.3)));
        float my = frac(hash12(float2(fm, 7.9)) - t * 0.010 + sin(t * 0.7 + fm) * 0.015);
        float md = length(aspectDelta(inp.uv, float2(mx, my)));
        col += float3(1.0, 0.90, 0.65) * smoothstep(0.008, 0.001, md) * 0.38;
    }

    return float4(saturate(col), 1.0);
}
"#;

// 03: Liquid Chrome (viscous liquid-metal deformation, iridescent cyan/cobalt/magenta studio sheen)
const SHADER_LIQUID_CHROME: &str = r#"
float4 ps_main(PSIn inp) : SV_TARGET {
    float t = uTime * uSpeed;
    float2 pan = float2(uMouseX * 0.014, -uMouseY * 0.010);
    float2 uv = coverUV(inp.uv, 1.05, pan, 0.49);

    float3 probe = sampleTex(uv);
    float pLum = luma(probe);
    float sculpMask = smoothstep(0.05, 0.20, pLum) * smoothstep(0.96, 0.80, uv.y);

    // Smooth viscous organic wave displacement localized to the metallic sculpture
    float n1 = sin(uv.x * 11.0 + t * 0.95) * cos(uv.y * 9.0 - t * 0.75);
    float n2 = cos(uv.x * 17.0 - uv.y * 14.0 + t * 1.15);
    float2 disp = float2(n1 + n2 * 0.5, cos(uv.x * 13.0 + t * 0.8) - n1 * 0.5) * 0.0055 * sculpMask;

    // Gentle reflective floor ripple shimmer
    float floorMask = smoothstep(0.83, 0.92, uv.y);
    float2 floorDisp = float2(sin(uv.y * 110.0 - t * 2.4) * 0.0016, 0.0) * floorMask;

    float3 col = sampleTex(uv + disp + floorDisp);
    float lum = luma(col);

    // Dynamic sweeping iridescent metallic highlight sheen reacting to time and mouse angle
    float angle = atan2(uv.y - 0.48, uv.x - 0.50);
    float sweepPhase = uv.x * 3.1 - uv.y * 1.9 + t * 0.65 + uMouseX * 0.9 + uMouseY * 0.5;
    float band = pow(saturate(sin(sweepPhase) * 0.5 + 0.5), 5.0);
    float band2 = pow(saturate(cos(sweepPhase * 1.35 + angle * 0.8 - t * 0.45) * 0.5 + 0.5), 6.0);
    float specMask = smoothstep(0.16, 0.72, lum) * sculpMask;

    float3 cynSheen = float3(0.18, 0.86, 1.0);
    float3 magSheen = float3(0.86, 0.18, 0.96);
    float3 irid = lerp(cynSheen, magSheen, 0.5 + 0.5 * sin(uv.x * 4.5 + t * 0.5));
    col += irid * band * specMask * 0.28;
    col += float3(0.55, 0.78, 1.0) * band2 * smoothstep(0.38, 0.86, lum) * sculpMask * 0.22;

    // Subtle breathing reflection shimmer on studio floor
    float floorPulse = 0.88 + 0.12 * sin(t * 1.4 + uv.x * 9.0);
    col = lerp(col, col * floorPulse + float3(0.03, 0.06, 0.10) * smoothstep(0.12, 0.5, lum), floorMask * 0.45);

    return float4(saturate(col), 1.0);
}
"#;

// 04: Deep Space (billowing magenta/cerulean nebula, drifting planet bands, crescent rim glow, shooting stars)
const SHADER_DEEP_SPACE: &str = r#"
float4 ps_main(PSIn inp) : SV_TARGET {
    float t = uTime * uSpeed;
    float2 pan = float2(uMouseX * 0.012, -uMouseY * 0.008);
    float2 uv = coverUV(inp.uv, 1.04, pan, 0.50);

    // Planet geometry aligned to reference artwork (center 0.65, 0.37)
    float2 pd = float2((uv.x - 0.65) * (uTexW / max(uTexH, 1.0)), uv.y - 0.37);
    float pr = length(pd);
    float pRad = 0.242;
    float outsidePlanet = smoothstep(pRad - 0.012, pRad + 0.025, pr);
    float insidePlanet = 1.0 - smoothstep(pRad - 0.022, pRad + 0.006, pr);

    // Gently billowing volumetric nebula outside planet disc
    float3 nebFlow = flowSample(uv, float2(0.85, -0.35), 0.022, 0.026);
    float3 baseCol = sampleTex(uv);
    float3 col = lerp(baseCol, nebFlow, outsidePlanet * 0.62);

    // Breathing magenta & cerulean nebula cloud illumination
    float nebLuma = luma(col);
    float isPink = saturate((col.r * 0.8 + col.b * 0.5 - col.g * 0.9) * 2.1);
    float isBlue = saturate((col.b * 0.8 + col.g * 0.35 - col.r * 0.85) * 2.1);
    float breathe = 0.5 + 0.5 * sin(t * 0.85 + fbm2(uv * 5.0 + t * 0.04) * 3.0);
    col += (float3(0.45, 0.12, 0.42) * isPink + float3(0.08, 0.28, 0.56) * isBlue)
        * outsidePlanet * smoothstep(0.18, 0.72, nebLuma) * breathe * 0.24;

    // Subtle horizontal atmospheric cloud-band drift inside planet
    float bandOff = sin(pd.y * 28.0 + t * 0.35) * 0.0022 * insidePlanet;
    float3 planetSample = sampleTex(uv + float2(bandOff, 0.0));
    col = lerp(col, planetSample, insidePlanet * 0.85);

    // Blazing shimmering blue-white atmospheric crescent rim-light on sunlit left edge
    float rimRing = exp(-abs(pr - pRad) * 68.0);
    float sunlitSide = smoothstep(0.25, -0.55, pd.x / max(pr, 0.001));
    float rimShimmer = 0.78 + 0.22 * sin(atan2(pd.y, pd.x) * 8.0 + t * 2.1);
    col += float3(0.42, 0.82, 1.0) * rimRing * sunlitSide * rimShimmer * 0.46;

    // Multi-layer twinkling stars & drifting stardust
    [unroll]
    for (int i = 0; i < 2; i++) {
        float fi = (float)i;
        float scale = lerp(52.0, 96.0, fi);
        float2 st = uv * scale + float2(t * lerp(0.06, 0.14, fi), 0.0);
        float2 sid = floor(st);
        float2 sf = frac(st) - 0.5;
        float sr = hash12(sid + fi * 13.7);
        float tw = 0.45 + 0.55 * sin(t * (2.0 + sr * 3.0) + sr * 50.0);
        float dotM = smoothstep(0.18, 0.02, length(sf)) * step(lerp(0.986, 0.990, fi), sr);
        float3 sCol = lerp(float3(0.68, 0.88, 1.0), float3(1.0, 0.78, 0.95), frac(sr * 17.3));
        col += sCol * dotM * tw * outsidePlanet * 0.95;
    }

    // Occasional soft shooting star gliding diagonally
    float shootCycle = frac(t * 0.13);
    float shootLife = smoothstep(0.0, 0.05, shootCycle) * smoothstep(0.28, 0.06, shootCycle);
    float2 sStart = float2(0.12, 0.14);
    float2 sDir = float2(0.55, 0.28);
    float2 sHead = sStart + sDir * (shootCycle * 2.2);
    float2 rel = inp.uv - sHead;
    float proj = dot(rel, normalize(sDir));
    float perp = abs(dot(rel, normalize(float2(-sDir.y, sDir.x))));
    float trail = smoothstep(0.0045, 0.0005, perp) * smoothstep(-0.18, 0.0, proj) * smoothstep(0.01, 0.0, proj);
    col += float3(0.85, 0.94, 1.0) * trail * shootLife * outsidePlanet * 0.85;

    return float4(saturate(col), 1.0);
}
"#;

// 05: Japanese Dream (rippling lake & Torii reflections, swaying sakura branches, flickering lanterns, falling petals)
const SHADER_JAPANESE_DREAM: &str = r#"
float4 ps_main(PSIn inp) : SV_TARGET {
    float t = uTime * uSpeed;
    float2 pan = float2(uMouseX * 0.010, -uMouseY * 0.007);
    float2 uv = coverUV(inp.uv, 1.04, pan, 0.50);

    // Subtle breeze sway on overhanging left & right sakura branches
    float upperMask = smoothstep(0.50, 0.12, uv.y);
    float branchSide = smoothstep(0.36, 0.08, uv.x) + smoothstep(0.64, 0.92, uv.x);
    float branchMask = saturate(branchSide) * upperMask;
    float2 branchSway = float2(sin(t * 1.15 + uv.y * 9.0), cos(t * 0.92 + uv.x * 7.0)) * 0.0038 * branchMask;

    // Live rippling water reflection refraction across the lower lake (uv.y > 0.55)
    float waterMask = smoothstep(0.53, 0.62, uv.y);
    float depth = saturate((uv.y - 0.54) * 2.1);
    float rip1 = sin(uv.y * 145.0 - t * 3.1 + sin(uv.x * 26.0 + t * 1.0) * 1.6);
    float rip2 = cos(uv.y * 95.0 + uv.x * 42.0 - t * 2.4);
    float2 waterOff = float2((rip1 * 0.0042 + rip2 * 0.0018) * (0.35 + depth * 0.9), rip2 * 0.0012) * waterMask;

    float3 col = sampleTex(uv + branchSway + waterOff);

    // Moonlight reflection shimmer on water
    float moonSparkle = waterMask * smoothstep(0.55, 0.92, luma(col)) * (0.5 + 0.5 * rip1);
    col += float3(0.45, 0.72, 1.0) * moonSparkle * 0.18;

    // Soft breathing halo around full moon (0.39, 0.27)
    float md = length(aspectDelta(uv, float2(0.39, 0.27)));
    float moonPulse = 0.7 + 0.3 * sin(t * 1.1);
    col += float3(0.35, 0.72, 1.0) * exp(-md * 5.2) * moonPulse * 0.12;

    // Warm flickering candlelight glow on hanging lanterns & pier lights
    float cLum = luma(col);
    float warmKey = saturate((col.r - col.b * 0.72) * 2.3) * smoothstep(0.50, 0.90, cLum) * smoothstep(0.56, 0.14, uv.y);
    float flicker = 0.78 + 0.22 * sin(t * 4.8 + uv.x * 37.0) * cos(t * 3.1 + uv.y * 19.0);
    col += float3(1.0, 0.62, 0.36) * warmKey * flicker * 0.36;

    // 18 tumbling glowing sakura petals drifting diagonally across the scene
    [unroll]
    for (int i = 0; i < 18; i++) {
        float fi = (float)i;
        float speedY = 0.065 + 0.035 * frac(fi * 0.31);
        float px = frac(hash12(float2(fi, 2.3)) + t * (0.025 + 0.015 * frac(fi * 0.53)) + sin(t * 1.1 + fi * 1.7) * 0.045);
        float py = frac(hash12(float2(fi, 6.7)) + t * speedY);
        float2 d = aspectDelta(inp.uv, float2(px, py));
        d = mul(rot2(t * (1.2 + frac(fi * 0.4) * 1.4) + fi), d);
        float petal = smoothstep(0.011, 0.003, length(d * float2(1.0, 1.95)));
        float3 pCol = lerp(float3(1.0, 0.70, 0.86), float3(1.0, 0.86, 0.94), frac(fi * 0.27));
        col += pCol * petal * 0.78;
    }

    return float4(saturate(col), 1.0);
}
"#;

// 06: Digital Dimension (radial tunnel surge, counter-rotating holographic rings, flickering data tiles, warp sparks)
const SHADER_DIGITAL_DIMENSION: &str = r#"
float4 ps_main(PSIn inp) : SV_TARGET {
    float t = uTime * uSpeed;
    float2 pan = float2(uMouseX * 0.010, -uMouseY * 0.008);
    float2 uv = coverUV(inp.uv, 1.04, pan, 0.50);

    float2 c = uv - 0.5;
    float2 cd = aspectDelta(uv, float2(0.5, 0.5));
    float r = max(length(cd), 0.001);
    float ang = atan2(cd.y, cd.x);

    // Seamless dual-phase radial tunnel surge pulsing outward from the center singularity
    float ph0 = frac(t * 0.16);
    float ph1 = frac(ph0 + 0.5);
    float blend = abs(ph0 * 2.0 - 1.0);
    float s0 = exp(-ph0 * 0.42);
    float s1 = exp(-ph1 * 0.42);
    float3 surge0 = sampleTex(0.5 + c * s0);
    float3 surge1 = sampleTex(0.5 + c * s1);
    float3 sharp = sampleTex(uv);
    float3 col = lerp(sharp, lerp(surge0, surge1, blend), 0.48);

    // Flickering bright cyan data-tile highlights
    float lum = luma(col);
    float tilePulse = 0.6 + 0.4 * sin(ang * 14.0 + r * 28.0 - t * 3.8);
    col += float3(0.08, 0.85, 0.95) * smoothstep(0.45, 0.85, lum) * tilePulse * 0.24;

    // Counter-rotating holographic cyan energy arcs & scanning rings
    float ring1 = exp(-abs(r - (0.28 + 0.015 * sin(t * 0.9))) * 95.0)
        * smoothstep(0.1, 0.9, sin(ang * 3.0 + t * 1.4));
    float ring2 = exp(-abs(r - (0.42 + 0.015 * cos(t * 0.7))) * 85.0)
        * smoothstep(0.2, 0.95, cos(ang * 5.0 - t * 1.0));
    float scanWave = exp(-abs(r - frac(t * 0.28) * 0.95) * 40.0);
    col += float3(0.18, 0.94, 1.0) * (ring1 * 0.35 + ring2 * 0.28 + scanWave * 0.32 * smoothstep(0.06, 0.22, r));

    // Breathing central singularity bloom
    float corePulse = 0.82 + 0.18 * sin(t * 2.6);
    col += float3(0.42, 0.95, 1.0) * exp(-r * 7.5) * corePulse * 0.26;

    // Outward warp sparks streaking from core
    float segId = floor((ang + PI) / (PI * 2.0) * 32.0);
    float segFrac = abs(frac((ang + PI) / (PI * 2.0) * 32.0) - 0.5);
    float sr = hash12(float2(segId, 4.1));
    float sparkPos = frac(sr + t * (0.45 + sr * 0.4));
    float spark = smoothstep(0.06, 0.0, abs(r - sparkPos * 0.95)) * smoothstep(0.28, 0.0, segFrac) * step(0.60, sr);
    col += float3(0.55, 1.0, 1.0) * spark * smoothstep(0.05, 0.25, r) * 0.55;

    return float4(saturate(col), 1.0);
}
"#;

// 07: Deep Ocean (bell-pulsing hero jellyfish, undulating tentacles, underwater god-rays, bioluminescence, plankton)
const SHADER_DEEP_OCEAN: &str = r#"
float4 ps_main(PSIn inp) : SV_TARGET {
    float t = uTime * uSpeed;
    float2 pan = float2(uMouseX * 0.011, -uMouseY * 0.008);
    float2 uv = coverUV(inp.uv, 1.05, pan, 0.49);

    // Smooth rhythmic bell-pulsing centered on hero jellyfish (0.38, 0.32)
    float2 jd = aspectDelta(uv, float2(0.38, 0.32));
    float bellMask = smoothstep(0.42, 0.10, length(jd)) * smoothstep(0.62, 0.30, uv.y);
    float pulse = sin(t * 1.95) * 0.018 * bellMask;
    float2 bellScale = float2(jd.x * (1.0 - pulse), jd.y * (1.0 + pulse * 1.25));
    float asp = uWidth / max(uHeight, 1.0);
    float2 jellyUV = float2(0.38 + bellScale.x / asp, 0.32 + bellScale.y);

    // Gentle undulating wave drift along trailing filaments & background school
    float tentZone = smoothstep(0.36, 0.56, uv.y) * smoothstep(0.62, 0.36, uv.x);
    float bgDrift = 1.0 - bellMask * 0.7;
    float2 wave = float2(
        sin(uv.y * 14.0 - t * 1.85) * (0.0085 * tentZone + 0.0028 * bgDrift),
        cos(uv.x * 12.0 + t * 1.15) * 0.0022
    );

    float3 col = sampleTex(jellyUV + wave);

    // Swaying underwater sunlight god-rays & caustics from top center
    float rayAngle = (uv.x - 0.54) + (uv.y - 0.0) * 0.28;
    float rays = pow(saturate(sin(rayAngle * 14.0 + sin(t * 0.55) * 1.8) * 0.5 + 0.5), 3.0);
    rays *= smoothstep(0.88, 0.0, uv.y) * exp(-abs(rayAngle) * 2.2);
    col += float3(0.24, 0.72, 0.92) * rays * 0.22;

    // Pulsing bioluminescent cyan rim & warm amber-gold inner glow
    float lum = luma(col);
    float isBlue = saturate((col.b * 0.95 + col.g * 0.3 - col.r * 0.8) * 2.0);
    float isWarm = saturate((col.r * 1.1 - col.b * 0.7) * 2.2);
    float bioPulse = 0.55 + 0.45 * sin(t * 2.2 + uv.x * 5.0);
    col += float3(0.08, 0.62, 1.0) * isBlue * smoothstep(0.30, 0.78, lum) * bioPulse * 0.26;
    col += float3(1.0, 0.62, 0.22) * isWarm * smoothstep(0.26, 0.72, lum) * (0.65 + 0.35 * sin(t * 3.1 + uv.y * 15.0)) * 0.38;

    // Rising glowing plankton & micro bubbles
    [unroll]
    for (int i = 0; i < 16; i++) {
        float fi = (float)i;
        float bx = frac(hash12(float2(fi, 1.9)) + sin(t * 0.55 + fi) * 0.025);
        float by = frac(hash12(float2(fi, 8.3)) - t * (0.045 + 0.028 * frac(fi * 0.41)));
        float bd = length(aspectDelta(inp.uv, float2(bx, by)));
        float sz = lerp(0.005, 0.011, frac(fi * 0.33));
        float glow = smoothstep(sz, sz * 0.15, bd);
        float3 bCol = lerp(float3(0.35, 0.88, 1.0), float3(1.0, 0.82, 0.52), step(0.75, frac(fi * 0.29)));
        col += bCol * glow * 0.68;
    }

    return float4(saturate(col), 1.0);
}
"#;

// 08: Minimalist Mountains (drifting pink-peach sea of clouds, warm sunrise pulse, coral mist shimmer, dust motes)
const SHADER_MINIMALIST_MOUNTAINS: &str = r#"
float4 ps_main(PSIn inp) : SV_TARGET {
    float t = uTime * uSpeed;
    float2 pan = float2(uMouseX * 0.010, -uMouseY * 0.006);
    float2 uv = coverUV(inp.uv, 1.04, pan, 0.50);

    float3 col = sampleTex(uv);
    float lum = luma(col);

    // Dual-phase horizontal drifting flow across luminous pink-peach valley sea of clouds
    float cloudBand = smoothstep(0.26, 0.42, uv.x)
        * smoothstep(0.41, 0.49, uv.y) * smoothstep(0.75, 0.62, uv.y)
        * smoothstep(0.36, 0.72, lum);
    float3 cloudFlow = flowSample(uv, float2(1.0, 0.0), 0.032, 0.055);
    col = lerp(col, cloudFlow, cloudBand * 0.78);

    // Soft additive drifting mist wisps over the valley clouds
    float wisp = fbm2(float2(uv.x * 6.5 - t * 0.06, uv.y * 12.0));
    col += float3(1.0, 0.76, 0.68) * cloudBand * smoothstep(0.45, 0.88, wisp) * 0.16;

    // Breathing golden-yellow sunrise glow on the far right horizon
    float sunD = length(aspectDelta(uv, float2(0.92, 0.26)));
    float sunPulse = 0.75 + 0.25 * sin(t * 0.75);
    col += float3(1.0, 0.80, 0.36) * exp(-sunD * 2.8) * sunPulse * 0.16;

    // Warm fiery coral valley mist shimmer in lower-center basin
    float coralZone = smoothstep(0.55, 0.72, uv.y) * smoothstep(0.94, 0.76, uv.y)
        * smoothstep(0.22, 0.52, uv.x) * smoothstep(0.84, 0.56, uv.x);
    float coralGlow = saturate((col.r - col.b * 0.8) * 1.9);
    float mistBreath = 0.55 + 0.45 * sin(t * 0.9 + uv.x * 5.0);
    col += float3(1.0, 0.36, 0.22) * coralZone * coralGlow * mistBreath * 0.20;

    // Subtle twilight atmospheric dust motes
    [unroll]
    for (int i = 0; i < 10; i++) {
        float fi = (float)i;
        float mx = frac(hash12(float2(fi, 4.7)) + t * (0.008 + 0.003 * frac(fi * 0.37)));
        float my = frac(hash12(float2(fi, 9.1)) + sin(t * 0.5 + fi * 1.7) * 0.02);
        float md = length(aspectDelta(inp.uv, float2(mx, my)));
        col += float3(1.0, 0.86, 0.72) * smoothstep(0.007, 0.001, md) * 0.28;
    }

    return float4(saturate(col), 1.0);
}
"#;

// 09: Orbital Machine (tilted elliptical holographic ring arcs, orbiting sparks, pulsing core & amber rim)
const SHADER_ORBITAL_MACHINE: &str = r#"
float4 ps_main(PSIn inp) : SV_TARGET {
    float t = uTime * uSpeed;
    float hoverY = sin(t * 0.75) * 0.005;
    float2 pan = float2(uMouseX * 0.012, -uMouseY * 0.009 + hoverY);
    float2 uv = coverUV(inp.uv, 1.05, pan, 0.50);

    float3 col = sampleTex(uv);

    // Center & tilted elliptical orbital plane matching the artwork's ring perspective
    float2 d = aspectDelta(uv, float2(0.51, 0.50));
    float rSphere = length(d);

    // Sweeping specular sheen across the central glossy sphere
    float sphereMask = smoothstep(0.42, 0.36, rSphere);
    float sweep = pow(saturate(sin(d.x * 5.0 - d.y * 4.0 + t * 0.85 + uMouseX * 0.8) * 0.5 + 0.5), 6.0);
    col += float3(0.45, 0.85, 1.0) * sphereMask * sweep * smoothstep(0.25, 0.75, luma(col)) * 0.22;

    // Pulsating cyan-white inner core halo & warm amber-gold rim shimmer
    float coreRing = exp(-abs(rSphere - 0.19) * 32.0);
    float outerRim = exp(-abs(rSphere - 0.39) * 38.0);
    float corePulse = 0.70 + 0.30 * sin(t * 2.2);
    float goldMask = smoothstep(0.0, 0.45, d.x / max(rSphere, 0.001));
    col += float3(0.25, 0.90, 1.0) * coreRing * corePulse * 0.22;
    col += float3(1.0, 0.62, 0.24) * outerRim * goldMask * (0.7 + 0.3 * cos(t * 1.6)) * 0.26;

    // Tilted elliptical coordinates (tilt -0.22 rad, aspect 3.8:1)
    float2 ePos = mul(rot2(0.22), d);
    ePos.y *= 3.8;
    float eR = length(ePos);
    float eAng = atan2(ePos.y, ePos.x);

    // Sweeping cyan & gold HUD energy arcs along the orbital ring plane
    float frontHalf = smoothstep(-0.15, 0.25, sin(eAng));
    float arc1 = exp(-abs(eR - 0.68) * 42.0) * pow(saturate(sin(eAng * 2.0 - t * 1.3) * 0.5 + 0.5), 4.0);
    float arc2 = exp(-abs(eR - 0.56) * 52.0) * pow(saturate(cos(eAng * 3.0 + t * 1.8) * 0.5 + 0.5), 5.0);
    col += float3(0.22, 0.95, 1.0) * arc1 * (0.45 + 0.55 * frontHalf) * 0.42;
    col += float3(1.0, 0.72, 0.30) * arc2 * (0.45 + 0.55 * frontHalf) * 0.32;

    // Orbiting glowing data sparks around the ring
    [unroll]
    for (int i = 0; i < 8; i++) {
        float fi = (float)i;
        float spAng = fi * (PI * 2.0 / 8.0) + t * (0.55 + 0.15 * frac(fi * 0.3));
        float spRad = 0.50 + 0.24 * frac(fi * 0.43);
        float2 spPos = float2(cos(spAng) * spRad, sin(spAng) * spRad);
        float sd = length(ePos - spPos);
        float spGlow = smoothstep(0.036, 0.005, sd);
        float3 spCol = lerp(float3(0.28, 0.95, 1.0), float3(1.0, 0.76, 0.34), fmod(fi, 2.0));
        col += spCol * spGlow * 0.85;
    }

    return float4(saturate(col), 1.0);
}
"#;

// 10: Cosmic Tree (square art aspect-framed cleanly, aurora curtains, waterfalls, lake ripples, canopy sparkles, fireflies)
const SHADER_COSMIC_TREE: &str = r#"
float4 ps_main(PSIn inp) : SV_TARGET {
    float t = uTime * uSpeed;
    float2 pan = float2(uMouseX * 0.010 + sin(t * 0.16) * 0.004, -uMouseY * 0.008 + cos(t * 0.14) * 0.004);
    // Focus cleanly on the crystalline tree, floating island, aurora & lake reflection
    float2 uv = coverUV(inp.uv, 1.03, pan, 0.49);

    // Subtle breeze shimmer inside the luminous crystalline canopy
    float canopyMask = smoothstep(0.56, 0.12, uv.y) * smoothstep(0.18, 0.42, uv.x) * smoothstep(0.95, 0.72, uv.x);
    float2 treeSway = float2(sin(t * 1.1 + uv.y * 10.0), cos(t * 0.9 + uv.x * 8.0)) * 0.0022 * canopyMask;

    // Rippling twilight lake reflection below (uv.y > 0.70)
    float lakeMask = smoothstep(0.68, 0.75, uv.y);
    float rip = sin(uv.y * 135.0 - t * 2.8 + sin(uv.x * 28.0) * 1.4);
    float2 lakeOff = float2(rip * 0.0032 * smoothstep(0.68, 0.96, uv.y), 0.0) * lakeMask;

    float3 col = sampleTex(uv + treeSway + lakeOff);
    float lum = luma(col);

    // Flowing white/cyan waterfall streams cascading off the floating island
    float wfZone = smoothstep(0.35, 0.42, uv.x) * smoothstep(0.84, 0.76, uv.x)
        * smoothstep(0.60, 0.66, uv.y) * smoothstep(0.83, 0.74, uv.y);
    float wfKey = wfZone * smoothstep(0.45, 0.78, lum);
    float3 wfFlow = flowSample(uv, float2(0.0, 1.0), 0.42, 0.048);
    col = lerp(col, wfFlow + float3(0.08, 0.14, 0.22) * (0.5 + 0.5 * sin(uv.y * 90.0 - t * 9.0)), wfKey * 0.72);

    // Undulating teal-green & violet aurora borealis curtains in upper-left sky
    float auroraZone = smoothstep(0.48, 0.04, uv.x) * smoothstep(0.56, 0.12, uv.y);
    float waveX = uv.x * 16.0 + sin(uv.y * 8.0 + t * 0.7) * 1.6;
    float curtain = pow(saturate(sin(waveX - t * 0.55) * 0.5 + 0.5), 2.5)
        * fbm2(float2(uv.x * 6.0 + t * 0.08, uv.y * 4.0 - t * 0.05));
    float3 aCol = lerp(float3(0.14, 0.92, 0.76), float3(0.68, 0.32, 1.0), saturate(uv.x * 2.2));
    col += aCol * curtain * auroraZone * 0.26;

    // Twinkling crystalline canopy sparkles & glowing hanging lanterns
    float sparkleGrid = hash12(floor(uv * 115.0));
    float tw = pow(saturate(sin(t * 2.9 + sparkleGrid * 55.0) * 0.5 + 0.5), 6.0);
    col += float3(0.88, 0.80, 1.0) * step(0.95, sparkleGrid) * tw * canopyMask * smoothstep(0.45, 0.85, lum) * 0.95;

    float goldLantern = saturate((col.r * 0.9 + col.g * 0.4 - col.b * 0.85) * 2.0) * smoothstep(0.55, 0.92, lum);
    col += float3(1.0, 0.72, 0.36) * goldLantern * (0.65 + 0.35 * sin(t * 3.4 + uv.x * 28.0)) * 0.34;

    // Lake shimmer reflection
    col += float3(0.45, 0.62, 1.0) * lakeMask * smoothstep(0.42, 0.85, lum) * (0.5 + 0.5 * rip) * 0.16;

    // Rising violet-cyan magical fireflies
    [unroll]
    for (int f = 0; f < 16; f++) {
        float ff = (float)f;
        float fx = frac(hash12(float2(ff, 3.7)) + sin(t * 0.65 + ff * 1.9) * 0.04);
        float fy = frac(hash12(float2(ff, 9.3)) - t * (0.038 + 0.025 * frac(ff * 0.31)));
        float fd = length(aspectDelta(inp.uv, float2(fx, fy)));
        float pulse = 0.55 + 0.45 * sin(t * 2.8 + ff * 2.3);
        float3 fCol = lerp(float3(0.48, 0.92, 1.0), float3(0.86, 0.52, 1.0), frac(ff * 0.47));
        col += fCol * smoothstep(0.011, 0.0018, fd) * pulse * 0.85;
    }

    return float4(saturate(col), 1.0);
}
"#;

const SCENE_SHADERS: [&str; SCENE_COUNT] = [
    SHADER_CYBERPUNK,
    SHADER_FLOATING_ISLAND,
    SHADER_LIQUID_CHROME,
    SHADER_DEEP_SPACE,
    SHADER_JAPANESE_DREAM,
    SHADER_DIGITAL_DIMENSION,
    SHADER_DEEP_OCEAN,
    SHADER_MINIMALIST_MOUNTAINS,
    SHADER_ORBITAL_MACHINE,
    SHADER_COSMIC_TREE,
];

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    #[test]
    fn all_hlsl_3d_shaders_compile_cleanly() {
        compile_hlsl(HLSL_VS, "vs_main\0", "vs_5_0\0")
            .expect("Fullscreen triangle vertex shader failed to compile");

        let names = [
            "Cyberpunk City",
            "Floating Island",
            "Liquid Chrome",
            "Deep Space",
            "Japanese Dream",
            "Digital Dimension",
            "Deep Ocean",
            "Minimalist Mountains",
            "Orbital Machine",
            "Cosmic Tree",
        ];
        for (i, name) in names.iter().enumerate() {
            let src = format!("{HLSL_COMMON}\n{}", SCENE_SHADERS[i]);
            if let Err(err) = compile_hlsl(&src, "ps_main\0", "ps_5_0\0") {
                panic!("HLSL shader [{i}] {name} failed to compile:\n{err}");
            }
        }
    }

    #[test]
    fn all_embedded_reference_wallpapers_decode_cleanly() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        for (i, bytes) in SCENE_IMAGES.iter().enumerate() {
            let (w, h, pixels) =
                decode_image_bgra(bytes).unwrap_or_else(|| panic!("Failed to decode scene [{i}]"));
            assert!(w > 0 && h > 0, "Scene [{i}] decoded with zero dimension");
            assert_eq!(
                pixels.len(),
                (w * h * 4) as usize,
                "Scene [{i}] pixel buffer size mismatch"
            );
        }
    }
}
