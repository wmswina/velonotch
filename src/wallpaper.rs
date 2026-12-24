use crate::config::WallpaperConfig;
use crate::gpu::GpuContext;
use crate::wallpaper_3d::D3D11WallpaperEngine;
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows_numerics::Vector2 as D2D_POINT_2F;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap1, ID2D1DeviceContext, ID2D1RenderTarget, ID2D1SolidColorBrush,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::{IDXGISwapChain1, DXGI_PRESENT};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFSample, MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromURL,
    MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_RGB32, MF_MT_FRAME_RATE,
    MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowExW, FindWindowW,
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowLongW,
    GetWindowRect, IsZoomed, RegisterClassExW, SendMessageTimeoutW, SetLayeredWindowAttributes,
    SetParent, SetWindowLongW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HMENU, HWND_BOTTOM, HWND_TOP,
    LWA_ALPHA, SMTO_NORMAL, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    SW_SHOWNOACTIVATE, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::BOOL;

const MF_FIRST_VIDEO_STREAM: u32 = 0xFFFF_FFFC;
const MF_FLAG_ENDOFSTREAM: u32 = 0x0000_0002;

static WORKERW_HWND: AtomicIsize = AtomicIsize::new(0);
static LIVE_WEATHER_SCENE: AtomicI32 = AtomicI32::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherScene {
    Clear = 0,
    Cloudy = 1,
    Drizzle = 2,
    Rain = 3,
    HeavyRain = 4,
    Storm = 5,
    Fog = 6,
    Snow = 7,
}

impl WeatherScene {
    pub fn from_condition_str(condition: &str) -> Self {
        let c = condition.to_ascii_lowercase();
        if c.contains("tiada hujan") || c.contains("no rain") {
            Self::Clear
        } else if c.contains("thunder") || c.contains("storm") || c.contains("lightning") || c.contains("ribut") || c.contains("petir") {
            Self::Storm
        } else if c.contains("snow") || c.contains("sleet") || c.contains("flurr") || c.contains("blizzard") {
            Self::Snow
        } else if c.contains("drizzle") || c.contains("sprinkle") || c.contains("light rain") || c.contains("gerimis") || c.contains("renyai") {
            Self::Drizzle
        } else if c.contains("heavy rain") || c.contains("downpour") || c.contains("violent") || c.contains("hujan lebat") {
            Self::HeavyRain
        } else if c.contains("rain") || c.contains("shower") || c.contains("hujan") {
            Self::Rain
        } else if c.contains("fog") || c.contains("mist") || c.contains("haze") || c.contains("smoke") || c.contains("jerebu") || c.contains("kabus") {
            Self::Fog
        } else if c.contains("cloud") || c.contains("overcast") || c.contains("breeze") || c.contains("mendung") || c.contains("berawan") {
            Self::Cloudy
        } else {
            Self::Clear
        }
    }

    pub fn from_id(id: i32) -> Self {
        match id {
            1 => Self::Cloudy,
            2 => Self::Drizzle,
            3 => Self::Rain,
            4 => Self::HeavyRain,
            5 => Self::Storm,
            6 => Self::Fog,
            7 => Self::Snow,
            _ => Self::Clear,
        }
    }
}

/// Updates the active weather scene used by `WallpaperMode::WeatherSync` from the MET Malaysia (`api.data.gov.my`) widget worker.
pub fn set_live_weather_condition(condition: &str) {
    let scene = WeatherScene::from_condition_str(condition);
    LIVE_WEATHER_SCENE.store(scene as i32, Ordering::SeqCst);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperMode {
    Aurora = 1,
    ObsidianBloom = 2,
    AlpineNight = 3,
    MidnightRain = 4,
    LiquidSilk = 5,
    CustomVideo = 6,
    WeatherSync = 7,
    Cyberpunk3D = 10,
    FloatingIsland3D = 11,
    LiquidChrome3D = 12,
    DeepSpace3D = 13,
    JapaneseDream3D = 14,
    DigitalDimension3D = 15,
    DeepOcean3D = 16,
    MinimalistMountains3D = 17,
    OrbitalMachine3D = 18,
    CosmicTree3D = 19,
}

impl WallpaperMode {
    pub fn from_str_name(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "weather_sync" | "weather" | "auto" => Self::WeatherSync,
            "live_aurora" | "aurora" => Self::Aurora,
            "obsidian_bloom" => Self::ObsidianBloom,
            "alpine_night" => Self::AlpineNight,
            "live_rain" => Self::MidnightRain,
            "live_fluid" => Self::LiquidSilk,
            "custom_video" | "video" => Self::CustomVideo,
            "3d_cyberpunk" => Self::Cyberpunk3D,
            "3d_floating_island" => Self::FloatingIsland3D,
            "3d_liquid_chrome" => Self::LiquidChrome3D,
            "3d_deep_space" => Self::DeepSpace3D,
            "3d_japanese_dream" => Self::JapaneseDream3D,
            "3d_digital_dimension" => Self::DigitalDimension3D,
            "3d_deep_ocean" => Self::DeepOcean3D,
            "3d_mountains" => Self::MinimalistMountains3D,
            "3d_orbital_machine" => Self::OrbitalMachine3D,
            "3d_cosmic_tree" => Self::CosmicTree3D,
            _ => Self::WeatherSync,
        }
    }

    pub fn from_id(id: i32) -> Self {
        match id {
            1 => Self::Aurora,
            2 => Self::ObsidianBloom,
            3 => Self::AlpineNight,
            4 => Self::MidnightRain,
            5 => Self::LiquidSilk,
            6 => Self::CustomVideo,
            10 => Self::Cyberpunk3D,
            11 => Self::FloatingIsland3D,
            12 => Self::LiquidChrome3D,
            13 => Self::DeepSpace3D,
            14 => Self::JapaneseDream3D,
            15 => Self::DigitalDimension3D,
            16 => Self::DeepOcean3D,
            17 => Self::MinimalistMountains3D,
            18 => Self::OrbitalMachine3D,
            19 => Self::CosmicTree3D,
            _ => Self::WeatherSync,
        }
    }

    pub fn scene_3d_index(self) -> Option<usize> {
        let id = self.id();
        if (10..=19).contains(&id) {
            Some((id - 10) as usize)
        } else {
            None
        }
    }

    pub fn id(self) -> i32 {
        self as i32
    }

    pub fn config_name(self) -> &'static str {
        match self {
            Self::WeatherSync => "weather_sync",
            Self::Aurora => "live_aurora",
            Self::ObsidianBloom => "obsidian_bloom",
            Self::AlpineNight => "alpine_night",
            Self::MidnightRain => "live_rain",
            Self::LiquidSilk => "live_fluid",
            Self::CustomVideo => "custom_video",
            Self::Cyberpunk3D => "3d_cyberpunk",
            Self::FloatingIsland3D => "3d_floating_island",
            Self::LiquidChrome3D => "3d_liquid_chrome",
            Self::DeepSpace3D => "3d_deep_space",
            Self::JapaneseDream3D => "3d_japanese_dream",
            Self::DigitalDimension3D => "3d_digital_dimension",
            Self::DeepOcean3D => "3d_deep_ocean",
            Self::MinimalistMountains3D => "3d_mountains",
            Self::OrbitalMachine3D => "3d_orbital_machine",
            Self::CosmicTree3D => "3d_cosmic_tree",
        }
    }
}

#[derive(Default)]
struct SharedVideoFrame {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    frame_seq: u64,
}

struct VideoDecoderHandle {
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    frame: Arc<Mutex<SharedVideoFrame>>,
}

impl VideoDecoderHandle {
    fn stop_worker(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Native GPU Live Wallpaper Engine for Windows 11 (22H2 / 23H2 WorkerW & 24H2+ Raised Progman).
/// Renders hardware-accelerated Direct2D procedural scenes AND loops local .mp4/.wmv/.mov videos
/// via Windows Media Foundation directly behind desktop icons, pausing at 0% CPU when fullscreen apps run.
pub struct LiveWallpaperWindow {
    hwnd: HWND,
    width: f32,
    height: f32,
    enabled: bool,
    mode: WallpaperMode,
    pause_on_fullscreen: bool,
    occluded: bool,
    last_occlusion_check: Instant,
    last_frame_time: Instant,
    start_time: Instant,
    swap_chain: IDXGISwapChain1,
    d2d_ctx: ID2D1DeviceContext,
    dyn_brush: ID2D1SolidColorBrush,
    engine_3d: Option<D3D11WallpaperEngine>,
    mouse_smooth: (f32, f32),
    screen_w: f32,
    screen_h: f32,
    video_decoder: Option<VideoDecoderHandle>,
    video_bitmap: Option<(u32, u32, ID2D1Bitmap1)>,
    last_uploaded_seq: u64,
}

impl LiveWallpaperWindow {
    pub fn new(gpu: &GpuContext, cfg: &WallpaperConfig) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("VeloNotchWallpaperClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wallpaper_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
            let screen_h = GetSystemMetrics(SM_CYSCREEN).max(600);
            // Cap wallpaper backbuffer to 1920x1080 (hardware-stretched via DXGI_SCALING_STRETCH)
            // for crisp Full HD reference-artwork rendering with low GPU/VRAM overhead.
            let render_w = screen_w.min(1920);
            let render_h = screen_h.min(1080);

            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                class_name,
                w!("VeloNotch Live Wallpaper"),
                WS_POPUP,
                0,
                0,
                screen_w,
                screen_h,
                Some(HWND::default()),
                Some(HMENU::default()),
                Some(hinstance.into()),
                None,
            )?;

            let (swap_chain, d2d_ctx) =
                gpu.create_hwnd_surface(hwnd, render_w as u32, render_h as u32)?;

            let engine_3d = D3D11WallpaperEngine::new(
                &gpu.d3d_device,
                &gpu.d3d_context,
                &swap_chain,
                render_w as u32,
                render_h as u32,
            )
            .ok();

            let dyn_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F { r: 0.05, g: 0.08, b: 0.14, a: 1.0 },
                None,
            )?;

            attach_to_desktop(hwnd, screen_w, screen_h);
            let _ = ShowWindow(hwnd, if cfg.enabled { SW_SHOWNOACTIVATE } else { SW_HIDE });

            let mut mode = WallpaperMode::from_str_name(&cfg.mode);
            let mut wp = Self {
                hwnd,
                width: render_w as f32,
                height: render_h as f32,
                enabled: cfg.enabled,
                mode,
                pause_on_fullscreen: cfg.pause_on_fullscreen,
                occluded: false,
                last_occlusion_check: Instant::now() - Duration::from_secs(2),
                last_frame_time: Instant::now() - Duration::from_secs(1),
                start_time: Instant::now(),
                swap_chain,
                d2d_ctx,
                dyn_brush,
                engine_3d,
                mouse_smooth: (0.0, 0.0),
                screen_w: screen_w as f32,
                screen_h: screen_h as f32,
                video_decoder: None,
                video_bitmap: None,
                last_uploaded_seq: 0,
            };

            if !cfg.video_path.trim().is_empty() && Path::new(cfg.video_path.trim()).exists() {
                wp.set_video_file(cfg.video_path.trim());
            } else if mode == WallpaperMode::CustomVideo {
                mode = WallpaperMode::Aurora;
                wp.mode = mode;
            }

            Ok(wp)
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn pause_on_fullscreen(&self) -> bool {
        self.pause_on_fullscreen
    }

    pub fn mode_id(&self) -> i32 {
        self.mode.id()
    }

    pub fn mode_config_name(&self) -> &'static str {
        self.mode.config_name()
    }

    pub fn is_active_unoccluded(&self) -> bool {
        self.enabled && !(self.pause_on_fullscreen && self.occluded)
    }

    pub fn toggle_enabled(&mut self) {
        self.enabled = !self.enabled;
        unsafe {
            let _ = ShowWindow(
                self.hwnd,
                if self.enabled { SW_SHOWNOACTIVATE } else { SW_HIDE },
            );
        }
        if let Some(dec) = &self.video_decoder {
            dec.paused.store(!self.enabled || (self.pause_on_fullscreen && self.occluded), Ordering::SeqCst);
        }
        self.last_frame_time = Instant::now() - Duration::from_secs(1);
    }

    pub fn toggle_pause_on_fullscreen(&mut self) {
        self.pause_on_fullscreen = !self.pause_on_fullscreen;
        if let Some(dec) = &self.video_decoder {
            dec.paused.store(!self.enabled || (self.pause_on_fullscreen && self.occluded), Ordering::SeqCst);
        }
    }

    pub fn set_mode_by_id(&mut self, id: i32) {
        let next = WallpaperMode::from_id(id);
        self.mode = next;
        if next != WallpaperMode::CustomVideo {
            if let Some(dec) = self.video_decoder.take() {
                dec.stop_worker();
            }
            self.video_bitmap = None;
        }
        if !self.enabled {
            self.toggle_enabled();
        }
        self.last_frame_time = Instant::now() - Duration::from_secs(1);
    }

    pub fn set_video_file(&mut self, path: &str) {
        if let Some(dec) = self.video_decoder.take() {
            dec.stop_worker();
        }
        self.video_bitmap = None;
        self.last_uploaded_seq = 0;

        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(!self.enabled || (self.pause_on_fullscreen && self.occluded)));
        let frame = Arc::new(Mutex::new(SharedVideoFrame::default()));

        spawn_video_decoder_thread(path.to_string(), stop.clone(), paused.clone(), frame.clone());
        self.video_decoder = Some(VideoDecoderHandle { stop, paused, frame });
        self.mode = WallpaperMode::CustomVideo;
        if !self.enabled {
            self.toggle_enabled();
        }
        self.last_frame_time = Instant::now() - Duration::from_secs(1);
    }

    pub fn tick_and_render(&mut self) -> windows::core::Result<()> {
        if !self.enabled {
            return Ok(());
        }

        if self.last_occlusion_check.elapsed() >= Duration::from_millis(500) {
            self.last_occlusion_check = Instant::now();
            self.occluded = is_desktop_occluded();
            if let Some(dec) = &self.video_decoder {
                dec.paused.store(self.pause_on_fullscreen && self.occluded, Ordering::SeqCst);
            }
        }

        if self.pause_on_fullscreen && self.occluded {
            return Ok(());
        }

        // Smooth 25 FPS cap keeps wallpaper silky while minimizing idle GPU load
        if self.last_frame_time.elapsed() < Duration::from_millis(40) {
            return Ok(());
        }
        self.last_frame_time = Instant::now();

        let t = self.start_time.elapsed().as_secs_f32();
        if let Some(scene_idx) = self.mode.scene_3d_index() {
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            let tx = (pt.x as f32 / self.screen_w.max(1.0)) * 2.0 - 1.0;
            let ty = -((pt.y as f32 / self.screen_h.max(1.0)) * 2.0 - 1.0);
            self.mouse_smooth.0 += (tx - self.mouse_smooth.0) * 0.08;
            self.mouse_smooth.1 += (ty - self.mouse_smooth.1) * 0.08;
            if let Some(engine) = self.engine_3d.as_mut() {
                if engine.render(scene_idx, t, self.mouse_smooth.0, self.mouse_smooth.1) {
                    unsafe {
                        let _ = self.swap_chain.Present(0, DXGI_PRESENT(0));
                    }
                    return Ok(());
                }
            }
            self.render_procedural(t)?;
        } else if self.mode == WallpaperMode::CustomVideo {
            self.render_video_frame(t)?;
        } else {
            self.render_procedural(t)?;
        }
        Ok(())
    }

    fn render_video_frame(&mut self, fallback_t: f32) -> windows::core::Result<()> {
        let mut uploaded = false;
        if let Some(dec) = &self.video_decoder {
            if let Ok(guard) = dec.frame.lock() {
                if guard.width > 0 && guard.height > 0 && !guard.pixels.is_empty() {
                    if guard.frame_seq != self.last_uploaded_seq {
                        let need_create = match &self.video_bitmap {
                            Some((bw, bh, _)) => *bw != guard.width || *bh != guard.height,
                            None => true,
                        };
                        unsafe {
                            if need_create {
                                let props = D2D1_BITMAP_PROPERTIES1 {
                                    pixelFormat: D2D1_PIXEL_FORMAT {
                                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                        alphaMode: D2D1_ALPHA_MODE_IGNORE,
                                    },
                                    bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                                    ..Default::default()
                                };
                                if let Ok(bmp) = self.d2d_ctx.CreateBitmap(
                                    D2D_SIZE_U { width: guard.width, height: guard.height },
                                    Some(guard.pixels.as_ptr() as *const c_void),
                                    guard.width * 4,
                                    &props,
                                ) {
                                    self.video_bitmap = Some((guard.width, guard.height, bmp));
                                }
                            } else if let Some((_, _, bmp)) = &self.video_bitmap {
                                let _ = bmp.CopyFromMemory(
                                    None,
                                    guard.pixels.as_ptr() as *const c_void,
                                    guard.width * 4,
                                );
                            }
                        }
                        self.last_uploaded_seq = guard.frame_seq;
                    }
                    uploaded = self.video_bitmap.is_some();
                }
            }
        }

        if !uploaded {
            return self.render_procedural(fallback_t);
        }

        if let Some((vw, vh, bmp)) = &self.video_bitmap {
            let vw = *vw as f32;
            let vh = *vh as f32;
            // Cover-fit scaling (preserves aspect ratio with zero black bars)
            let scale = (self.width / vw).max(self.height / vh);
            let dw = vw * scale;
            let dh = vh * scale;
            let dx = (self.width - dw) * 0.5;
            let dy = (self.height - dh) * 0.5;
            let dst = D2D_RECT_F { left: dx, top: dy, right: dx + dw, bottom: dy + dh };

            unsafe {
                self.d2d_ctx.BeginDraw();
                self.d2d_ctx.Clear(Some(&D2D1_COLOR_F { r: 0.02, g: 0.03, b: 0.05, a: 1.0 }));
                ID2D1RenderTarget::DrawBitmap(
                    &self.d2d_ctx,
                    bmp,
                    Some(&dst),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
                self.d2d_ctx.EndDraw(None, None)?;
                self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()?;
            }
        }
        Ok(())
    }

    fn render_procedural(&mut self, t: f32) -> windows::core::Result<()> {
        let w = self.width;
        let h = self.height;
        unsafe {
            self.d2d_ctx.BeginDraw();
            match self.mode {
                WallpaperMode::WeatherSync => {
                    let scene = WeatherScene::from_id(LIVE_WEATHER_SCENE.load(Ordering::SeqCst));
                    self.render_weather_scene(scene, t);
                }
                WallpaperMode::ObsidianBloom => {
                    self.d2d_ctx.Clear(Some(&D2D1_COLOR_F { r: 0.028, g: 0.032, b: 0.052, a: 1.0 }));
                    self.draw_glow_orb(w * (0.34 + 0.12 * (t * 0.21).sin()), h * 0.38, w * 0.46, h * 0.46, 0.30, 0.42, 0.98, 0.18);
                    self.draw_glow_orb(w * (0.70 + 0.10 * (t * 0.17 + 1.8).cos()), h * 0.58, w * 0.42, h * 0.42, 0.12, 0.74, 0.98, 0.16);
                    self.draw_glow_orb(w * (0.52 + 0.08 * (t * 0.25 + 3.1).sin()), h * 0.78, w * 0.50, h * 0.34, 0.58, 0.24, 0.88, 0.13);
                    self.draw_stars(t, 28);
                }
                WallpaperMode::AlpineNight => {
                    self.d2d_ctx.Clear(Some(&D2D1_COLOR_F { r: 0.018, g: 0.028, b: 0.058, a: 1.0 }));
                    self.draw_glow_orb(w * 0.50, h * 0.66, w * 0.78, h * 0.34, 0.20, 0.46, 0.88, 0.18);
                    self.draw_glow_orb(w * (0.76 + 0.04 * (t * 0.12).sin()), h * 0.22, w * 0.18, h * 0.24, 0.82, 0.90, 1.00, 0.14);
                    self.draw_stars(t, 64);
                    // Subtle layered nocturnal ridge bands
                    self.dyn_brush.SetColor(&D2D1_COLOR_F { r: 0.035, g: 0.055, b: 0.105, a: 0.92 });
                    self.d2d_ctx.FillRectangle(&D2D_RECT_F { left: 0.0, top: h * 0.72, right: w, bottom: h }, &self.dyn_brush);
                    self.dyn_brush.SetColor(&D2D1_COLOR_F { r: 0.016, g: 0.025, b: 0.048, a: 0.96 });
                    self.d2d_ctx.FillRectangle(&D2D_RECT_F { left: 0.0, top: h * 0.82, right: w, bottom: h }, &self.dyn_brush);
                }
                WallpaperMode::MidnightRain => {
                    self.draw_weather_rain(t, 76, 1.0, 0.09, 1.0, false);
                }
                WallpaperMode::LiquidSilk => {
                    self.d2d_ctx.Clear(Some(&D2D1_COLOR_F { r: 0.035, g: 0.020, b: 0.068, a: 1.0 }));
                    self.draw_glow_orb(w * (0.30 + 0.18 * (t * 0.30).sin()), h * (0.36 + 0.12 * (t * 0.22).cos()), w * 0.44, h * 0.44, 0.92, 0.26, 0.64, 0.22);
                    self.draw_glow_orb(w * (0.72 + 0.15 * (t * 0.25 + 1.2).cos()), h * (0.52 + 0.14 * (t * 0.28).sin()), w * 0.46, h * 0.46, 0.22, 0.66, 0.98, 0.22);
                    self.draw_glow_orb(w * (0.50 + 0.20 * (t * 0.18 + 2.4).sin()), h * (0.70 + 0.10 * (t * 0.24).cos()), w * 0.48, h * 0.38, 0.56, 0.28, 0.98, 0.20);
                }
                _ => {
                    self.d2d_ctx.Clear(Some(&D2D1_COLOR_F { r: 0.020, g: 0.032, b: 0.068, a: 1.0 }));
                    self.draw_glow_orb(w * (0.28 + 0.14 * (t * 0.24).sin()), h * 0.30, w * 0.48, h * 0.36, 0.06, 0.85, 0.65, 0.20);
                    self.draw_glow_orb(w * (0.68 + 0.12 * (t * 0.19 + 1.4).cos()), h * 0.24, w * 0.46, h * 0.34, 0.18, 0.62, 1.00, 0.20);
                    self.draw_glow_orb(w * (0.50 + 0.18 * (t * 0.15 + 2.8).sin()), h * 0.44, w * 0.56, h * 0.30, 0.48, 0.30, 0.96, 0.16);
                    self.draw_glow_orb(w * (0.22 + 0.10 * (t * 0.28 + 0.7).cos()), h * 0.72, w * 0.44, h * 0.32, 0.05, 0.45, 0.72, 0.14);
                    self.draw_stars(t, 42);
                }
            }
            self.d2d_ctx.EndDraw(None, None)?;
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        Ok(())
    }

    /// Renders 6 dedicated dark-obsidian atmospheric scenes synced to the live weather condition.
    unsafe fn render_weather_scene(&self, scene: WeatherScene, t: f32) {
        unsafe {
        let w = self.width;
        let h = self.height;
        match scene {
            WeatherScene::Clear => {
                // Obsidian Sunbeam: deep charcoal-obsidian canvas with warm amber-gold atmospheric rays
                self.d2d_ctx.Clear(Some(&D2D1_COLOR_F { r: 0.035, g: 0.036, b: 0.052, a: 1.0 }));
                self.draw_glow_orb(
                    w * (0.78 + 0.03 * (t * 0.14).sin()),
                    h * (0.20 + 0.02 * (t * 0.11).cos()),
                    w * 0.42,
                    h * 0.44,
                    0.98,
                    0.75,
                    0.18,
                    0.18,
                );
                self.draw_glow_orb(
                    w * (0.24 + 0.04 * (t * 0.12 + 1.2).cos()),
                    h * 0.74,
                    w * 0.38,
                    h * 0.34,
                    0.92,
                    0.56,
                    0.10,
                    0.10,
                );
                // Slow diagonal translucent amber sunbeam shafts
                for i in 0..4 {
                    let fi = i as f32;
                    let sway = (t * (0.18 + fi * 0.04) + fi * 1.6).sin() * w * 0.03;
                    let top_x = w * (0.54 + fi * 0.12) + sway;
                    self.dyn_brush.SetColor(&D2D1_COLOR_F {
                        r: 0.99,
                        g: 0.84,
                        b: 0.32,
                        a: 0.045,
                    });
                    self.d2d_ctx.DrawLine(
                        D2D_POINT_2F { X: top_x, Y: -20.0 },
                        D2D_POINT_2F { X: top_x - w * 0.28, Y: h + 20.0 },
                        &self.dyn_brush,
                        w * (0.045 + (i % 2) as f32 * 0.025),
                        None,
                    );
                }
                // Delicate rising golden dust motes
                for i in 0..48 {
                    let fi = i as f32;
                    let x = ((fi * 179.3 + (t * 0.4 + fi).sin() * 18.0) % w).abs();
                    let speed = 8.0 + (i % 5) as f32 * 3.5;
                    let y = h - (((fi * 73.1 + t * speed) % (h + 24.0)) - 12.0);
                    let pulse = 0.14 + 0.24 * (0.5 + 0.5 * (t * 1.1 + fi).sin());
                    let sz = if i % 4 == 0 { 2.8 } else { 1.8 };
                    self.dyn_brush.SetColor(&D2D1_COLOR_F { r: 0.99, g: 0.89, b: 0.54, a: pulse });
                    let mote = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: x, top: y, right: x + sz, bottom: y + sz },
                        radiusX: sz * 0.5,
                        radiusY: sz * 0.5,
                    };
                    self.d2d_ctx.FillRoundedRectangle(&mote, &self.dyn_brush);
                }
            }
            WeatherScene::Cloudy => {
                // Obsidian Clouds: multi-layered translucent slate cloud banks gliding smoothly
                self.d2d_ctx.Clear(Some(&D2D1_COLOR_F { r: 0.028, g: 0.040, b: 0.072, a: 1.0 }));
                self.draw_glow_orb(
                    w * (0.64 + 0.05 * (t * 0.12).sin()),
                    h * 0.22,
                    w * 0.36,
                    h * 0.32,
                    0.56,
                    0.72,
                    0.92,
                    0.15,
                );
                let layers = [
                    (0.24f32, 9.0f32, 0.30f32, 0.26f32, 0.22f32, 0.28f32, 0.38f32, 0.22f32),
                    (0.46, 14.0, 0.34, 0.28, 0.14, 0.20, 0.30, 0.32),
                    (0.70, 19.0, 0.40, 0.32, 0.08, 0.12, 0.20, 0.44),
                ];
                for (l_idx, &(y_frac, speed, rx_f, ry_f, cr, cg, cb, alpha)) in layers.iter().enumerate() {
                    let span = w + w * 0.42;
                    for i in 0..4 {
                        let fi = i as f32;
                        let cx = ((fi * span * 0.25 + t * speed) % span) - w * 0.21;
                        let cy = h * y_frac + (t * 0.22 + fi * 1.7 + l_idx as f32).sin() * h * 0.025;
                        self.draw_glow_orb(cx, cy, w * rx_f, h * ry_f, cr, cg, cb, alpha);
                    }
                }
            }
            WeatherScene::Drizzle => {
                self.draw_weather_rain(t, 44, 0.72, 0.06, 0.78, false);
            }
            WeatherScene::Rain => {
                self.draw_weather_rain(t, 88, 1.05, 0.10, 1.0, false);
            }
            WeatherScene::HeavyRain => {
                self.draw_weather_rain(t, 128, 1.32, 0.14, 1.22, false);
            }
            WeatherScene::Storm => {
                self.draw_weather_rain(t, 134, 1.44, 0.17, 1.24, true);
            }
            WeatherScene::Fog => {
                // Obsidian Mist: layered slow horizontal translucent mist ribbons
                self.d2d_ctx.Clear(Some(&D2D1_COLOR_F { r: 0.032, g: 0.044, b: 0.066, a: 1.0 }));
                self.draw_glow_orb(
                    w * (0.45 + 0.08 * (t * 0.10).sin()),
                    h * 0.42,
                    w * 0.52,
                    h * 0.44,
                    0.78,
                    0.83,
                    0.90,
                    0.12,
                );
                for i in 0..6 {
                    let fi = i as f32;
                    let ratio = fi / 6.0;
                    let span = w + w * 0.6;
                    let speed = 10.0 + fi * 3.2;
                    let cx = ((fi * 290.0 + t * speed) % span) - w * 0.3;
                    let cy = h * (0.18 + ratio * 0.66) + (t * 0.18 + fi).sin() * h * 0.02;
                    let alpha = 0.09 + (i % 3) as f32 * 0.035;
                    self.draw_glow_orb(cx, cy, w * 0.56, h * 0.12, 0.76, 0.82, 0.89, alpha);
                }
            }
            WeatherScene::Snow => {
                // Obsidian Snow: deep arctic-obsidian twilight with gentle swaying snowflakes
                self.d2d_ctx.Clear(Some(&D2D1_COLOR_F { r: 0.020, g: 0.036, b: 0.070, a: 1.0 }));
                self.draw_glow_orb(w * 0.28, h * 0.26, w * 0.42, h * 0.36, 0.38, 0.74, 0.98, 0.12);
                self.draw_glow_orb(w * 0.76, h * 0.74, w * 0.38, h * 0.34, 0.68, 0.88, 1.00, 0.09);
                for i in 0..92 {
                    let fi = i as f32;
                    let depth = 0.38 + (i % 6) as f32 * 0.11;
                    let speed = 22.0 + depth * 46.0;
                    let base_x = (fi * 173.7 + 29.0) % w;
                    let sway = (t * (0.45 + (i % 4) as f32 * 0.16) + fi).sin() * (14.0 + depth * 22.0);
                    let x = (base_x + sway).clamp(-8.0, w + 8.0);
                    let y = ((fi * 83.1 + t * speed) % (h + 24.0)) - 12.0;
                    let sz = 2.0 + depth * 3.4;
                    let alpha = 0.18 + depth * 0.44;
                    self.dyn_brush.SetColor(&D2D1_COLOR_F { r: 0.88, g: 0.95, b: 1.0, a: alpha });
                    let flake = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: x, top: y, right: x + sz, bottom: y + sz },
                        radiusX: sz * 0.5,
                        radiusY: sz * 0.5,
                    };
                    self.d2d_ctx.FillRoundedRectangle(&flake, &self.dyn_brush);
                }
            }
        }
        }
    }

    unsafe fn draw_weather_rain(
        &self,
        t: f32,
        count: usize,
        speed_mult: f32,
        slant: f32,
        alpha_mult: f32,
        storm_mode: bool,
    ) {
        unsafe {
        let w = self.width;
        let h = self.height;
        if storm_mode {
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F { r: 0.020, g: 0.028, b: 0.052, a: 1.0 }));
            self.draw_glow_orb(w * 0.28, h * 0.24, w * 0.42, h * 0.34, 0.20, 0.46, 0.78, 0.12);
            self.draw_glow_orb(w * 0.72, h * 0.28, w * 0.44, h * 0.36, 0.34, 0.34, 0.78, 0.12);
            // Rolling dark storm cloud banks along upper sky
            for i in 0..4 {
                let fi = i as f32;
                let span = w + 320.0;
                let cx = ((fi * span * 0.25 + t * (12.0 + fi * 3.0)) % span) - 160.0;
                let cy = h * (0.14 + (i % 2) as f32 * 0.08);
                self.draw_glow_orb(cx, cy, w * 0.30, h * 0.20, 0.10, 0.15, 0.24, 0.36);
            }
            // Periodic diffused upper-cloud sheet lightning (soft atmospheric glow, never harsh strobe)
            let cycle = t % 8.4;
            if cycle < 0.38 {
                let env = (1.0 - (cycle / 0.38)).powf(1.6);
                let flash_x = w * (0.28 + (((t / 8.4).floor() * 0.37) % 0.46));
                self.draw_glow_orb(
                    flash_x,
                    h * 0.18,
                    w * 0.56,
                    h * 0.42,
                    0.74,
                    0.89,
                    1.00,
                    0.26 * env,
                );
            }
        } else {
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F { r: 0.024, g: 0.036, b: 0.058, a: 1.0 }));
            self.draw_glow_orb(w * 0.24, h * 0.32, w * 0.36, h * 0.36, 0.18, 0.54, 0.86, 0.14);
            self.draw_glow_orb(w * 0.78, h * 0.62, w * 0.40, h * 0.38, 0.38, 0.34, 0.84, 0.14);
        }

        // Angled glass rain streaks
        for i in 0..count {
            let fi = i as f32;
            let speed = (240.0 + (i % 7) as f32 * 54.0) * speed_mult;
            let y = ((fi * 91.3 + t * speed) % (h + 90.0)) - 45.0;
            let x_raw = (fi * 137.5 - y * slant) % (w + 120.0);
            let x = if x_raw < -40.0 { x_raw + w + 120.0 } else { x_raw };
            let len = (18.0 + (i % 5) as f32 * 8.0) * (0.8 + speed_mult * 0.22);
            let alpha = ((0.09 + (i % 4) as f32 * 0.05) * alpha_mult).min(0.42);
            let stroke_w = 1.0 + (i % 3) as f32 * 0.35;
            self.dyn_brush.SetColor(&D2D1_COLOR_F { r: 0.72, g: 0.89, b: 1.0, a: alpha });
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F { X: x, Y: y },
                D2D_POINT_2F { X: x - len * slant, Y: y + len },
                &self.dyn_brush,
                stroke_w,
                None,
            );
        }
        }
    }

    unsafe fn draw_glow_orb(&self, cx: f32, cy: f32, rx: f32, ry: f32, r: f32, g: f32, b: f32, a: f32) {
        unsafe {
        // 3 concentric translucent ovals approximate a smooth radial bloom at near-zero GPU cost
        for (scale, mult) in [(1.0f32, 0.30f32), (0.68, 0.45), (0.38, 0.65)] {
            let hrw = rx * scale;
            let hrh = ry * scale;
            self.dyn_brush.SetColor(&D2D1_COLOR_F { r, g, b, a: a * mult });
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - hrw,
                    top: cy - hrh,
                    right: cx + hrw,
                    bottom: cy + hrh,
                },
                radiusX: hrw,
                radiusY: hrh,
            };
            self.d2d_ctx.FillRoundedRectangle(&rr, &self.dyn_brush);
        }
        }
    }

    unsafe fn draw_stars(&self, t: f32, count: usize) {
        unsafe {
        for i in 0..count {
            let fi = i as f32;
            let x = ((fi * 223.7 + 41.0) % (self.width - 20.0)) + 10.0;
            let y = ((fi * 119.3 + 27.0) % (self.height * 0.72)) + 12.0;
            let twinkle = 0.22 + 0.55 * (0.5 + 0.5 * (t * (0.9 + (i % 5) as f32 * 0.28) + fi).sin());
            let sz = if i % 6 == 0 { 2.6 } else { 1.6 };
            self.dyn_brush.SetColor(&D2D1_COLOR_F { r: 0.92, g: 0.96, b: 1.0, a: twinkle });
            let dot = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: x, top: y, right: x + sz, bottom: y + sz },
                radiusX: sz * 0.5,
                radiusY: sz * 0.5,
            };
            self.d2d_ctx.FillRoundedRectangle(&dot, &self.dyn_brush);
        }
        }
    }
}

impl Drop for LiveWallpaperWindow {
    fn drop(&mut self) {
        if let Some(dec) = self.video_decoder.take() {
            dec.stop_worker();
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Attaches the live wallpaper window behind desktop icons on BOTH Windows 11 24H2+ (Raised Progman)
/// and Windows 10 / Windows 11 22H2-23H2 (top-level WorkerW).
unsafe fn attach_to_desktop(hwnd: HWND, screen_w: i32, screen_h: i32) {
    unsafe {
    let Ok(progman) = FindWindowW(w!("Progman"), PCWSTR::null()) else {
        let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, screen_w, screen_h, SWP_NOACTIVATE);
        return;
    };

    let mut _res: usize = 0;
    let _ = SendMessageTimeoutW(
        progman,
        0x052C,
        WPARAM(0x0000_000D),
        LPARAM(0x0000_0001),
        SMTO_NORMAL,
        1000,
        Some(&mut _res),
    );

    // Path A: Windows 11 24H2+ Raised Desktop (SHELLDLL_DefView is a direct child of Progman)
    if let Ok(defview) = FindWindowExW(Some(progman), Some(HWND::default()), w!("SHELLDLL_DefView"), PCWSTR::null()) {
        if !defview.0.is_null() {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let _ = SetWindowLongW(
                hwnd,
                GWL_EXSTYLE,
                ex | (WS_EX_LAYERED.0 as i32) | (WS_EX_TRANSPARENT.0 as i32),
            );
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetParent(hwnd, Some(progman));
            let _ = SetWindowPos(
                hwnd,
                Some(defview),
                0,
                0,
                screen_w,
                screen_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            return;
        }
    }

    // Path B: Windows 10 & Windows 11 22H2/23H2 (WorkerW sibling behind SHELLDLL_DefView)
    WORKERW_HWND.store(0, Ordering::SeqCst);
    let _ = EnumWindows(Some(enum_workerw_proc), LPARAM(0));
    let raw = WORKERW_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        let workerw = HWND(raw as *mut _);
        let _ = SetParent(hwnd, Some(workerw));
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            0,
            0,
            screen_w,
            screen_h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        return;
    }

    let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, screen_w, screen_h, SWP_NOACTIVATE);
    }
}

fn spawn_video_decoder_thread(
    path: String,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    out_frame: Arc<Mutex<SharedVideoFrame>>,
) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if MFStartup(MF_VERSION, 0).is_err() {
            CoUninitialize();
            return;
        }

        let url_h = HSTRING::from(path);
        let mut seq: u64 = 0;

        while !stop.load(Ordering::SeqCst) {
            if paused.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(120));
                continue;
            }

            let mut attrs: Option<IMFAttributes> = None;
            if MFCreateAttributes(&mut attrs, 1).is_err() {
                break;
            }
            let Some(attrs) = attrs else { break };
            let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);

            let Ok(reader) = MFCreateSourceReaderFromURL(PCWSTR(url_h.as_ptr()), &attrs) else {
                break;
            };
            let Ok(mt) = MFCreateMediaType() else { break };
            let _ = mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
            let _ = mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32);
            if reader.SetCurrentMediaType(MF_FIRST_VIDEO_STREAM, None, &mt).is_err() {
                break;
            }

            let Ok(cur_mt) = reader.GetCurrentMediaType(MF_FIRST_VIDEO_STREAM) else {
                break;
            };
            let frame_size = cur_mt.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
            let width = (frame_size >> 32) as u32;
            let height = (frame_size & 0xFFFF_FFFF) as u32;
            if width == 0 || height == 0 {
                break;
            }

            let fps_packed = cur_mt.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or((30u64 << 32) | 1);
            let num = (fps_packed >> 32).max(1);
            let den = (fps_packed & 0xFFFF_FFFF).max(1);
            let frame_delay = Duration::from_millis(
                ((den as f64 / num as f64) * 1000.0).clamp(16.0, 80.0) as u64,
            );
            let expected_bytes = (width as usize) * (height as usize) * 4;

            while !stop.load(Ordering::SeqCst) {
                if paused.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(120));
                    continue;
                }

                let t0 = Instant::now();
                let mut flags: u32 = 0;
                let mut sample: Option<IMFSample> = None;
                let read_res = reader.ReadSample(
                    MF_FIRST_VIDEO_STREAM,
                    0,
                    None,
                    Some(&mut flags),
                    None,
                    Some(&mut sample),
                );
                if read_res.is_err() || (flags & MF_FLAG_ENDOFSTREAM) != 0 {
                    // Loop seamlessly by reopening at frame 0
                    break;
                }

                if let Some(s) = sample {
                    if let Ok(buf) = s.ConvertToContiguousBuffer() {
                        let mut ptr: *mut u8 = std::ptr::null_mut();
                        let mut cur_len: u32 = 0;
                        if buf.Lock(&mut ptr, None, Some(&mut cur_len)).is_ok() {
                            if !ptr.is_null() && (cur_len as usize) >= expected_bytes {
                                let slice = std::slice::from_raw_parts(ptr, expected_bytes);
                                if let Ok(mut guard) = out_frame.lock() {
                                    guard.width = width;
                                    guard.height = height;
                                    guard.pixels.clear();
                                    guard.pixels.extend_from_slice(slice);
                                    seq = seq.wrapping_add(1);
                                    guard.frame_seq = seq;
                                }
                            }
                            let _ = buf.Unlock();
                        }
                    }
                }

                let elapsed = t0.elapsed();
                if elapsed < frame_delay {
                    std::thread::sleep(frame_delay - elapsed);
                }
            }
        }

        let _ = MFShutdown();
        CoUninitialize();
    });
}

/// Opens the native Windows 11 File Picker dialog to select a local video wallpaper (.mp4 / .wmv / .mov).
pub fn pick_video_file_dialog(owner: HWND) -> Option<String> {
    let mut filter: Vec<u16> = Vec::new();
    for part in [
        "Video Files (*.mp4;*.wmv;*.mov;*.avi)",
        "*.mp4;*.wmv;*.mov;*.avi",
        "All Files (*.*)",
        "*.*",
    ] {
        filter.extend(part.encode_utf16());
        filter.push(0);
    }
    filter.push(0);

    let mut file_buf = vec![0u16; 1024];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: w!("Choose Live Wallpaper Video"),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    if unsafe { GetOpenFileNameW(&mut ofn).as_bool() } {
        let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
        if len > 0 {
            return Some(String::from_utf16_lossy(&file_buf[..len]));
        }
    }
    None
}

/// Detects whether a fullscreen or maximized app completely covers the primary monitor.
/// Ignores desktop shell windows and VeloNotch's own overlays so widgets never trigger false pauses.
pub fn is_desktop_occluded() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut cls_buf = [0u16; 64];
        let cls_len = GetClassNameW(fg, &mut cls_buf) as usize;
        if cls_len > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..cls_len]);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "VeloNotchHostClass"
                    | "VeloNotchDockClass"
                    | "VeloNotchWidgetCardClass"
                    | "VeloNotchLyricsClass"
                    | "VeloNotchWallpaperClass"
            ) {
                return false;
            }
        }
        if IsZoomed(fg).as_bool() {
            return true;
        }
        let mut rect = RECT::default();
        if GetWindowRect(fg, &mut rect).is_err() {
            return false;
        }
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let win_w = rect.right - rect.left;
        let win_h = rect.bottom - rect.top;
        win_w >= screen_w - 8 && win_h >= screen_h - 48
    }
}

unsafe extern "system" fn enum_workerw_proc(top_hwnd: HWND, _lparam: LPARAM) -> BOOL {
    unsafe {
    let shell_view = FindWindowExW(Some(top_hwnd), Some(HWND::default()), w!("SHELLDLL_DefView"), PCWSTR::null());
    if let Ok(sv) = shell_view {
        if !sv.0.is_null() {
            if let Ok(worker) = FindWindowExW(Some(HWND::default()), Some(top_hwnd), w!("WorkerW"), PCWSTR::null()) {
                if !worker.0.is_null() {
                    WORKERW_HWND.store(worker.0 as isize, Ordering::SeqCst);
                    return BOOL(0);
                }
            }
        }
    }
    BOOL(1)
    }
}

unsafe extern "system" fn wallpaper_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
