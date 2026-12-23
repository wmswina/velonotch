use crate::config::LyricsConfig;
use crate::gpu::GpuContext;
use crate::media::{MediaCommand, MediaSnapshot};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_END_CLOSED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1DeviceContext,
    ID2D1Factory1, ID2D1Image, ID2D1PathGeometry, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::{DXGI_SWAP_CHAIN_FLAG, IDXGISurface, IDXGISwapChain1};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GWL_EXSTYLE, GetCursorPos, GetSystemMetrics, GetWindowLongW,
    GetWindowRect, HMENU, HTCAPTION, HTCLIENT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_SIZEWE,
    LoadCursorW, MA_NOACTIVATE, RegisterClassExW, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW,
    SetCursor, SetWindowLongW, SetWindowPos, ShowWindow, WM_CAPTURECHANGED, WM_EXITSIZEMOVE,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCHITTEST, WM_NCLBUTTONDOWN,
    WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;
use windows_numerics::Vector2 as D2D_POINT_2F;

const LYRICS_MIN_WIDTH_PX: i32 = 460;
const LYRICS_MAX_WIDTH_PX: i32 = 1280;
const LYRICS_MIN_HEIGHT_PX: i32 = 96;
const LYRICS_MAX_HEIGHT_PX: i32 = 220;

static LYRICS_WINDOW_LOCKED: AtomicBool = AtomicBool::new(false);
static LYRICS_ALWAYS_ON_TOP: AtomicBool = AtomicBool::new(true);
static LYRICS_WIN_WIDTH: AtomicI32 = AtomicI32::new(640);
static LYRICS_WIN_HEIGHT: AtomicI32 = AtomicI32::new(LYRICS_MIN_HEIGHT_PX);
static LYRICS_SLIDER_DRAGGING: AtomicBool = AtomicBool::new(false);
static LYRICS_SLIDER_OPACITY_PCT: AtomicI32 = AtomicI32::new(-1);
static LYRICS_SLIDER_COMMIT: AtomicBool = AtomicBool::new(false);
static LYRICS_BTN_TOGGLE_TOP: AtomicBool = AtomicBool::new(false);
static LYRICS_BTN_CYCLE_POS: AtomicBool = AtomicBool::new(false);
static LYRICS_MEDIA_CMD: AtomicI32 = AtomicI32::new(0);
static LYRICS_RESIZING_W: AtomicBool = AtomicBool::new(false);
static LYRICS_RESIZE_TARGET_W: AtomicI32 = AtomicI32::new(0);
static LYRICS_RESIZE_COMMIT: AtomicBool = AtomicBool::new(false);

/// Dedicated Windows 11 Synced Lyrics Display with click-through Always-On-Top,
/// media transport shortcuts, Position & Opacity controls.
/// Shares the single process-wide GpuContext with zero focus stealing (`SW_SHOWNOACTIVATE`).
pub struct LyricsWindow {
    hwnd: HWND,
    width_px: f32,
    height_px: f32,
    enabled: bool,
    always_on_top: bool,
    auto_hide_when_paused: bool,
    click_through_locked: bool,
    current_click_through: bool,
    visible: bool,
    pos_preset_idx: u8,
    panel_opacity: f32,
    d2d_factory: ID2D1Factory1,
    dwrite: IDWriteFactory,
    dcomp_device: IDCompositionDevice,
    d2d_ctx: ID2D1DeviceContext,
    fill_brush: ID2D1SolidColorBrush,
    rim_brush: ID2D1SolidColorBrush,
    rim_unlocked_brush: ID2D1SolidColorBrush,
    pill_bg: ID2D1SolidColorBrush,
    pill_active_bg: ID2D1SolidColorBrush,
    pill_active_rim: ID2D1SolidColorBrush,
    text_active: ID2D1SolidColorBrush,
    lyric_active_brush: ID2D1SolidColorBrush,
    text_shadow: ID2D1SolidColorBrush,
    text_next: ID2D1SolidColorBrush,
    text_meta: ID2D1SolidColorBrush,
    accent_brush: ID2D1SolidColorBrush,
    track_bg_brush: ID2D1SolidColorBrush,
    fmt_active: IDWriteTextFormat,
    fmt_next: IDWriteTextFormat,
    fmt_meta_left: IDWriteTextFormat,
    fmt_meta_right: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    swap_chain: IDXGISwapChain1,
    _dcomp_target: IDCompositionTarget,
    dcomp_visual: IDCompositionVisual,
    last_render_hash: u64,
}

impl LyricsWindow {
    pub fn new(
        gpu: &GpuContext,
        cfg: &LyricsConfig,
        saved_pos: [i32; 2],
    ) -> windows::core::Result<Self> {
        let width_px = cfg.width_px.clamp(LYRICS_MIN_WIDTH_PX, LYRICS_MAX_WIDTH_PX);
        let height_px = LYRICS_MIN_HEIGHT_PX;
        LYRICS_WINDOW_LOCKED.store(cfg.click_through_locked, Ordering::SeqCst);
        LYRICS_ALWAYS_ON_TOP.store(cfg.always_on_top, Ordering::SeqCst);
        LYRICS_WIN_WIDTH.store(width_px, Ordering::SeqCst);
        LYRICS_WIN_HEIGHT.store(height_px, Ordering::SeqCst);

        let hwnd = create_lyrics_hwnd(
            width_px,
            height_px,
            cfg.always_on_top,
            cfg.click_through_locked,
            saved_pos,
        )?;

        unsafe {
            let (swap_chain, d2d_ctx, dcomp_target, dcomp_visual) =
                gpu.create_composition_surface(hwnd, width_px as u32, height_px as u32)?;

            let fill_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.04,
                    g: 0.05,
                    b: 0.08,
                    a: 0.88,
                },
                None,
            )?;
            let rim_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.14,
                },
                None,
            )?;
            let rim_unlocked_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.38,
                    g: 0.80,
                    b: 1.0,
                    a: 0.34,
                },
                None,
            )?;
            let pill_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.08,
                },
                None,
            )?;
            let pill_active_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.38,
                    g: 0.80,
                    b: 1.0,
                    a: 0.22,
                },
                None,
            )?;
            let pill_active_rim = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.38,
                    g: 0.80,
                    b: 1.0,
                    a: 0.58,
                },
                None,
            )?;
            let text_active = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.99,
                    b: 1.0,
                    a: 0.98,
                },
                None,
            )?;
            let lyric_active_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.91,
                    b: 0.16,
                    a: 0.50,
                },
                None,
            )?;
            let text_shadow = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.62,
                },
                None,
            )?;
            let text_next = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.72,
                    g: 0.76,
                    b: 0.85,
                    a: 0.78,
                },
                None,
            )?;
            let text_meta = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.58,
                    g: 0.65,
                    b: 0.76,
                    a: 0.92,
                },
                None,
            )?;
            let accent_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.38,
                    g: 0.80,
                    b: 1.0,
                    a: 0.96,
                },
                None,
            )?;
            let track_bg_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.10,
                },
                None,
            )?;

            let fmt_active = gpu.dwrite.CreateTextFormat(
                w!("Segoe UI Variable Display"),
                None,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                18.5,
                w!("en-us"),
            )?;
            fmt_active.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            fmt_active.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt_active.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;

            let fmt_next = gpu.dwrite.CreateTextFormat(
                w!("Segoe UI Variable Text"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                12.5,
                w!("en-us"),
            )?;
            fmt_next.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            fmt_next.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt_next.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;

            let fmt_meta_left = gpu.dwrite.CreateTextFormat(
                w!("Segoe UI Variable Small"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                10.5,
                w!("en-us"),
            )?;
            fmt_meta_left.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            fmt_meta_left.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt_meta_left.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;

            let fmt_meta_right = gpu.dwrite.CreateTextFormat(
                w!("Cascadia Mono"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                10.5,
                w!("en-us"),
            )?;
            fmt_meta_right.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            fmt_meta_right.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt_meta_right.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;

            let fmt_btn = gpu.dwrite.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                9.5,
                w!("en-us"),
            )?;
            fmt_btn.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            fmt_btn.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt_btn.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;

            Ok(Self {
                hwnd,
                width_px: width_px as f32,
                height_px: height_px as f32,
                enabled: cfg.enabled,
                always_on_top: cfg.always_on_top,
                auto_hide_when_paused: cfg.auto_hide_when_paused,
                click_through_locked: cfg.click_through_locked,
                current_click_through: cfg.always_on_top || cfg.click_through_locked,
                visible: false,
                pos_preset_idx: 0,
                panel_opacity: cfg.panel_opacity.clamp(0.05, 0.90),
                d2d_factory: gpu.d2d_factory.clone(),
                dwrite: gpu.dwrite.clone(),
                dcomp_device: gpu.dcomp_device.clone(),
                d2d_ctx,
                fill_brush,
                rim_brush,
                rim_unlocked_brush,
                pill_bg,
                pill_active_bg,
                pill_active_rim,
                text_active,
                lyric_active_brush,
                text_shadow,
                text_next,
                text_meta,
                accent_brush,
                track_bg_brush,
                fmt_active,
                fmt_next,
                fmt_meta_left,
                fmt_meta_right,
                fmt_btn,
                swap_chain,
                _dcomp_target: dcomp_target,
                dcomp_visual,
                last_render_hash: 0,
            })
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled && self.visible {
            self.set_visible(false);
        }
    }

    pub fn is_always_on_top(&self) -> bool {
        self.always_on_top
    }

    pub fn panel_opacity(&self) -> f32 {
        self.panel_opacity
    }

    pub fn set_panel_opacity_live(&mut self, opacity: f32) {
        self.panel_opacity = opacity.clamp(0.05, 0.90);
    }

    pub fn set_panel_opacity(&mut self, opacity: f32) {
        self.panel_opacity = opacity.clamp(0.05, 0.90);
        crate::config::VeloConfig::save_lyrics_opacity(self.panel_opacity);
    }

    pub fn set_always_on_top(&mut self, on_top: bool) {
        self.always_on_top = on_top;
        LYRICS_ALWAYS_ON_TOP.store(on_top, Ordering::SeqCst);
        crate::config::VeloConfig::save_lyrics_on_top(on_top);
        unsafe {
            let z_order = if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
            let _ = SetWindowPos(
                self.hwnd,
                Some(z_order),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        self.set_window_click_through(self.click_through_locked || on_top);
    }

    pub fn is_click_through_locked(&self) -> bool {
        self.click_through_locked
    }

    pub fn set_click_through_locked(&mut self, locked: bool) {
        self.click_through_locked = locked;
        LYRICS_WINDOW_LOCKED.store(locked, Ordering::SeqCst);
        self.set_window_click_through(locked || self.always_on_top);
    }

    fn set_window_click_through(&mut self, click_through: bool) {
        if self.current_click_through == click_through {
            return;
        }
        self.current_click_through = click_through;
        unsafe {
            let mask = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as i32;
            let cur = GetWindowLongW(self.hwnd, GWL_EXSTYLE);
            let next = if click_through {
                cur | mask
            } else {
                cur & !mask
            };
            let _ = SetWindowLongW(self.hwnd, GWL_EXSTYLE, next);
            let z_order = if self.always_on_top {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            let _ = SetWindowPos(
                self.hwnd,
                Some(z_order),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    pub fn take_media_command(&self) -> Option<MediaCommand> {
        match LYRICS_MEDIA_CMD.swap(0, Ordering::SeqCst) {
            1 => Some(MediaCommand::PreviousTrack),
            2 => Some(MediaCommand::TogglePlayPause),
            3 => Some(MediaCommand::NextTrack),
            _ => None,
        }
    }

    fn set_visible(&mut self, show: bool) {
        if self.visible == show {
            return;
        }
        self.visible = show;
        unsafe {
            let _ = ShowWindow(self.hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    fn resize_surface(
        &mut self,
        new_w: i32,
        new_h: i32,
        anchor_vertical: bool,
    ) -> windows::core::Result<()> {
        let clamped_w = new_w.clamp(LYRICS_MIN_WIDTH_PX, LYRICS_MAX_WIDTH_PX);
        let clamped_h = new_h.clamp(LYRICS_MIN_HEIGHT_PX, LYRICS_MAX_HEIGHT_PX);
        let old_w = self.width_px as i32;
        let old_h = self.height_px as i32;
        if clamped_w == old_w && clamped_h == old_h {
            return Ok(());
        }
        unsafe {
            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(800);
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(600);
            let mut rect = RECT::default();
            if GetWindowRect(self.hwnd, &mut rect).is_ok() {
                let desired_y = if anchor_vertical && (rect.top + old_h / 2) > (vy + vh / 2) {
                    rect.bottom - clamped_h
                } else {
                    rect.top
                };
                let max_x = (vx + vw - clamped_w).max(vx);
                let min_y = vy + 40;
                let max_y = (vy + vh - clamped_h - 8).max(min_y);
                let new_x = rect.left.clamp(vx, max_x);
                let new_y = desired_y.clamp(min_y, max_y);
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND::default()),
                    new_x,
                    new_y,
                    clamped_w,
                    clamped_h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            } else {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND::default()),
                    0,
                    0,
                    clamped_w,
                    clamped_h,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }

            self.d2d_ctx.SetTarget(Option::<&ID2D1Image>::None);
            self.swap_chain.ResizeBuffers(
                2,
                clamped_w as u32,
                clamped_h as u32,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
            let surface: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let bmp_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let target_bmp = self
                .d2d_ctx
                .CreateBitmapFromDxgiSurface(&surface, Some(&bmp_props))?;
            self.d2d_ctx.SetTarget(&target_bmp);
            self.dcomp_visual.SetContent(&self.swap_chain)?;
            self.dcomp_device.Commit()?;

            self.width_px = clamped_w as f32;
            self.height_px = clamped_h as f32;
            LYRICS_WIN_WIDTH.store(clamped_w, Ordering::SeqCst);
            LYRICS_WIN_HEIGHT.store(clamped_h, Ordering::SeqCst);
            self.last_render_hash = 0;
        }
        Ok(())
    }

    /// Handles clicks/drags on the inline Opacity slider, Pin icon, right-edge width resize, and "Pos ↕" button.
    /// Returns `Some(new_always_on_top)` if the Always-on-Top state toggled.
    pub fn handle_button_actions(&mut self) -> Option<bool> {
        let target_w = LYRICS_RESIZE_TARGET_W.swap(0, Ordering::SeqCst);
        if target_w >= LYRICS_MIN_WIDTH_PX {
            let _ = self.resize_surface(target_w, self.height_px as i32, false);
        }
        if LYRICS_RESIZE_COMMIT.swap(false, Ordering::SeqCst) {
            crate::config::VeloConfig::save_lyrics_width(self.width_px as i32);
        }
        let pct = LYRICS_SLIDER_OPACITY_PCT.swap(-1, Ordering::SeqCst);
        if pct >= 5 {
            self.panel_opacity = (pct as f32 / 100.0).clamp(0.05, 0.90);
        }
        if LYRICS_SLIDER_COMMIT.swap(false, Ordering::SeqCst) {
            crate::config::VeloConfig::save_lyrics_opacity(self.panel_opacity);
        }
        let mut toggled_top = None;
        if LYRICS_BTN_TOGGLE_TOP.swap(false, Ordering::SeqCst) {
            let next = !self.always_on_top;
            self.set_always_on_top(next);
            toggled_top = Some(next);
        }
        if LYRICS_BTN_CYCLE_POS.swap(false, Ordering::SeqCst) {
            self.pos_preset_idx = (self.pos_preset_idx + 1) % 3;
            unsafe {
                let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
                let screen_h = GetSystemMetrics(SM_CYSCREEN).max(600);
                let w_i = self.width_px as i32;
                let h_i = self.height_px as i32;
                let x = (screen_w - w_i) / 2;
                let y = match self.pos_preset_idx {
                    0 => (screen_h - h_i - 108).max(48),
                    1 => 52,
                    _ => ((screen_h - h_i) / 2).max(52),
                };
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND::default()),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
                crate::config::VeloConfig::save_widget_position("lyrics", x, y);
            }
        }
        toggled_top
    }

    pub fn render(
        &mut self,
        media: &MediaSnapshot,
        sync_offset_ms: i32,
        cursor: POINT,
    ) -> windows::core::Result<()> {
        let should_show = self.enabled
            && (!self.auto_hide_when_paused || media.playing)
            && !media.title.is_empty()
            && media.title != "No Active Media";

        if !should_show {
            self.last_render_hash = 0;
            self.set_visible(false);
            return Ok(());
        }

        self.set_visible(true);

        let pad = 6.0f32;
        let left_meta = if media.artist.is_empty() {
            format!("♪  {}", media.title)
        } else {
            format!("♪  {} — {}", media.title, media.artist)
        };

        let time_label = format!(
            "{} / {}",
            format_mm_ss(media.position_secs),
            format_mm_ss(media.duration_secs)
        );
        let right_meta = if sync_offset_ms != 0 {
            let sign = if sync_offset_ms > 0 { "+" } else { "" };
            format!(
                "{}{:.2}s  •  {}",
                sign,
                sync_offset_ms as f32 / 1000.0,
                time_label
            )
        } else {
            time_label
        };

        let primary_line = if !media.active_lyric.is_empty() {
            media.active_lyric.clone()
        } else if media.has_lyrics {
            "♪  •  •  •".to_string()
        } else {
            format!("{} — {}", media.title, media.artist)
        };

        let secondary_line = if !media.next_lyric.is_empty() {
            media.next_lyric.clone()
        } else if !media.has_lyrics {
            "No synced LRC found on LRCLIB for this track".to_string()
        } else {
            String::new()
        };

        let song_ratio = if media.duration_secs > 0.5 {
            (media.position_secs / media.duration_secs).clamp(0.0, 1.0) as f32
        } else {
            media.line_progress
        };

        let (primary_h, secondary_h) = unsafe {
            let ph = measure_wrapped_height(
                &self.dwrite,
                &self.fmt_active,
                &primary_line,
                (self.width_px - 2.0 * pad - 36.0).max(160.0),
            )
            .clamp(28.0, 118.0);
            let sh = if secondary_line.is_empty() {
                0.0
            } else {
                measure_wrapped_height(
                    &self.dwrite,
                    &self.fmt_next,
                    &secondary_line,
                    (self.width_px - 2.0 * pad - 48.0).max(160.0),
                )
                .clamp(18.0, 48.0)
            };
            (ph, sh)
        };
        let desired_h = (pad
            + 26.0
            + primary_h
            + if secondary_h > 0.0 {
                4.0 + secondary_h
            } else {
                4.0
            }
            + 16.0
            + pad)
            .ceil() as i32;
        let desired_h = desired_h.clamp(LYRICS_MIN_HEIGHT_PX, LYRICS_MAX_HEIGHT_PX);
        if desired_h != self.height_px as i32 {
            let _ = self.resize_surface(self.width_px as i32, desired_h, true);
        }

        let w = self.width_px;
        let h = self.height_px;
        let card = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: pad,
                top: pad,
                right: w - pad,
                bottom: h - pad,
            },
            radiusX: 18.0,
            radiusY: 18.0,
        };

        unsafe {
            let mut win_rect = RECT::default();
            let (local_x, local_y) = if GetWindowRect(self.hwnd, &mut win_rect).is_ok() {
                (
                    (cursor.x - win_rect.left) as f32,
                    (cursor.y - win_rect.top) as f32,
                )
            } else {
                (-1.0, -1.0)
            };
            let over_controls = !self.click_through_locked
                && hit_lyrics_control(local_x as i32, local_y as i32, self.width_px as i32)
                    .is_some();
            let dragging_slider = LYRICS_SLIDER_DRAGGING.load(Ordering::SeqCst);
            let want_click_through = if self.click_through_locked {
                true
            } else if self.always_on_top {
                !(over_controls || dragging_slider)
            } else {
                false
            };
            self.set_window_click_through(want_click_through);

            let panel_hovered = !self.click_through_locked
                && local_x >= pad
                && local_x <= w - pad
                && local_y >= pad
                && local_y <= h - pad;
            let chrome_bright = if self.always_on_top {
                over_controls || dragging_slider
            } else {
                panel_hovered || dragging_slider
            };

            let hovered_ctrl = if self.click_through_locked {
                None
            } else {
                hit_lyrics_control(local_x as i32, local_y as i32, self.width_px as i32)
            };
            let sl_hovered_pre = dragging_slider
                || (local_x >= w - 192.0
                    && local_x <= w - 102.0
                    && local_y >= pad + 2.0
                    && local_y <= pad + 24.0);

            let mut hasher = DefaultHasher::new();
            (self.width_px as i32).hash(&mut hasher);
            (self.height_px as i32).hash(&mut hasher);
            self.always_on_top.hash(&mut hasher);
            self.click_through_locked.hash(&mut hasher);
            ((self.panel_opacity * 100.0).round() as i32).hash(&mut hasher);
            chrome_bright.hash(&mut hasher);
            hovered_ctrl.hash(&mut hasher);
            sl_hovered_pre.hash(&mut hasher);
            media.playing.hash(&mut hasher);
            left_meta.hash(&mut hasher);
            right_meta.hash(&mut hasher);
            primary_line.hash(&mut hasher);
            secondary_line.hash(&mut hasher);
            ((song_ratio * 400.0).round() as i32).hash(&mut hasher);
            let frame_hash = hasher.finish();
            if frame_hash == self.last_render_hash {
                return Ok(());
            }
            self.last_render_hash = frame_hash;

            // Keep the panel subtle & low-opacity when resting, brightening slightly on control hover,
            // while keeping the ongoing active lyric line crisp and high-opacity at all times.
            let panel_alpha = if chrome_bright {
                (self.panel_opacity + 0.28).clamp(0.45, 0.82)
            } else {
                self.panel_opacity
            };
            self.fill_brush.SetColor(&D2D1_COLOR_F {
                r: 0.04,
                g: 0.05,
                b: 0.08,
                a: panel_alpha,
            });
            self.rim_brush.SetColor(&D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: if chrome_bright { 0.18 } else { 0.07 },
            });
            self.rim_unlocked_brush.SetColor(&D2D1_COLOR_F {
                r: 0.38,
                g: 0.80,
                b: 1.0,
                a: if chrome_bright { 0.36 } else { 0.14 },
            });
            self.pill_bg.SetColor(&D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: if chrome_bright { 0.12 } else { 0.05 },
            });
            self.pill_active_bg.SetColor(&D2D1_COLOR_F {
                r: 0.38,
                g: 0.80,
                b: 1.0,
                a: if chrome_bright { 0.28 } else { 0.14 },
            });
            self.pill_active_rim.SetColor(&D2D1_COLOR_F {
                r: 0.38,
                g: 0.80,
                b: 1.0,
                a: if chrome_bright { 0.65 } else { 0.32 },
            });
            self.text_active.SetColor(&D2D1_COLOR_F {
                r: 0.98,
                g: 0.99,
                b: 1.0,
                a: if chrome_bright { 1.0 } else { 0.98 },
            });
            self.lyric_active_brush.SetColor(&D2D1_COLOR_F {
                r: 1.0,
                g: 0.91,
                b: 0.16,
                a: 0.50,
            });
            self.text_shadow.SetColor(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.96,
            });
            self.text_next.SetColor(&D2D1_COLOR_F {
                r: 0.78,
                g: 0.82,
                b: 0.90,
                a: if chrome_bright { 0.78 } else { 0.46 },
            });
            self.text_meta.SetColor(&D2D1_COLOR_F {
                r: 0.66,
                g: 0.73,
                b: 0.84,
                a: if chrome_bright { 0.92 } else { 0.44 },
            });
            self.track_bg_brush.SetColor(&D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: if chrome_bright { 0.12 } else { 0.07 },
            });
            self.accent_brush.SetColor(&D2D1_COLOR_F {
                r: 0.38,
                g: 0.80,
                b: 1.0,
                a: if chrome_bright { 0.95 } else { 0.58 },
            });

            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            self.d2d_ctx.FillRoundedRectangle(&card, &self.fill_brush);
            let rim = if self.click_through_locked || self.always_on_top {
                &self.rim_brush
            } else {
                &self.rim_unlocked_brush
            };
            self.d2d_ctx.DrawRoundedRectangle(&card, rim, 1.0, None);

            // Subtle 6-dot drag grip on top-left and 3-dot width resize grip on right edge when unlocked & unpinned
            if !self.click_through_locked && !self.always_on_top {
                for row in 0..2 {
                    for col in 0..3 {
                        let dot = D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                X: pad + 9.0 + (col as f32) * 3.5,
                                Y: pad + 11.0 + (row as f32) * 4.0,
                            },
                            radiusX: 1.0,
                            radiusY: 1.0,
                        };
                        self.d2d_ctx.FillEllipse(&dot, &self.text_meta);
                    }
                }
                let cy_mid = h * 0.5;
                for row in -1..=1 {
                    let dot = D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            X: w - pad - 4.0,
                            Y: cy_mid + (row as f32) * 5.0,
                        },
                        radiusX: 1.1,
                        radiusY: 1.1,
                    };
                    self.d2d_ctx.FillEllipse(&dot, &self.text_meta);
                }
            }

            // Top-left media transport shortcuts: Prev | Play/Pause | Next (y: pad + 4 .. pad + 22)
            let prev_rect = D2D_RECT_F {
                left: 30.0,
                top: pad + 4.0,
                right: 52.0,
                bottom: pad + 22.0,
            };
            let play_rect = D2D_RECT_F {
                left: 56.0,
                top: pad + 4.0,
                right: 82.0,
                bottom: pad + 22.0,
            };
            let next_rect = D2D_RECT_F {
                left: 86.0,
                top: pad + 4.0,
                right: 108.0,
                bottom: pad + 22.0,
            };

            let prev_hov =
                local_x >= 28.0 && local_x <= 53.0 && local_y >= pad + 2.0 && local_y <= pad + 24.0;
            let play_hov =
                local_x >= 55.0 && local_x <= 83.0 && local_y >= pad + 2.0 && local_y <= pad + 24.0;
            let next_hov = local_x >= 85.0
                && local_x <= 110.0
                && local_y >= pad + 2.0
                && local_y <= pad + 24.0;

            let draw_ctrl_pill = |r: D2D_RECT_F, active: bool, hovered: bool| {
                let rr = D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: 6.0,
                    radiusY: 6.0,
                };
                self.d2d_ctx.FillRoundedRectangle(
                    &rr,
                    if active {
                        &self.pill_active_bg
                    } else {
                        &self.pill_bg
                    },
                );
                self.d2d_ctx.DrawRoundedRectangle(
                    &rr,
                    if active || hovered {
                        &self.pill_active_rim
                    } else {
                        &self.rim_brush
                    },
                    1.0,
                    None,
                );
            };

            draw_ctrl_pill(prev_rect, false, prev_hov);
            let pcx = (prev_rect.left + prev_rect.right) * 0.5;
            let pcy = (prev_rect.top + prev_rect.bottom) * 0.5;
            let p_brush = if prev_hov {
                &self.accent_brush
            } else {
                &self.text_meta
            };
            let pbar = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: pcx - 4.5,
                    top: pcy - 3.5,
                    right: pcx - 3.0,
                    bottom: pcy + 3.5,
                },
                radiusX: 0.7,
                radiusY: 0.7,
            };
            self.d2d_ctx.FillRoundedRectangle(&pbar, p_brush);
            fill_lyrics_triangle(
                &self.d2d_factory,
                &self.d2d_ctx,
                D2D_POINT_2F {
                    X: pcx - 2.0,
                    Y: pcy,
                },
                D2D_POINT_2F {
                    X: pcx + 4.0,
                    Y: pcy - 3.8,
                },
                D2D_POINT_2F {
                    X: pcx + 4.0,
                    Y: pcy + 3.8,
                },
                p_brush,
            );

            draw_ctrl_pill(play_rect, true, play_hov);
            let plcx = (play_rect.left + play_rect.right) * 0.5;
            let plcy = (play_rect.top + play_rect.bottom) * 0.5;
            let pl_brush = if play_hov {
                &self.text_active
            } else {
                &self.accent_brush
            };
            if media.playing {
                let b1 = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: plcx - 3.2,
                        top: plcy - 3.8,
                        right: plcx - 1.0,
                        bottom: plcy + 3.8,
                    },
                    radiusX: 0.8,
                    radiusY: 0.8,
                };
                let b2 = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: plcx + 1.0,
                        top: plcy - 3.8,
                        right: plcx + 3.2,
                        bottom: plcy + 3.8,
                    },
                    radiusX: 0.8,
                    radiusY: 0.8,
                };
                self.d2d_ctx.FillRoundedRectangle(&b1, pl_brush);
                self.d2d_ctx.FillRoundedRectangle(&b2, pl_brush);
            } else {
                fill_lyrics_triangle(
                    &self.d2d_factory,
                    &self.d2d_ctx,
                    D2D_POINT_2F {
                        X: plcx + 4.2,
                        Y: plcy,
                    },
                    D2D_POINT_2F {
                        X: plcx - 3.0,
                        Y: plcy - 4.2,
                    },
                    D2D_POINT_2F {
                        X: plcx - 3.0,
                        Y: plcy + 4.2,
                    },
                    pl_brush,
                );
            }

            draw_ctrl_pill(next_rect, false, next_hov);
            let ncx = (next_rect.left + next_rect.right) * 0.5;
            let ncy = (next_rect.top + next_rect.bottom) * 0.5;
            let n_brush = if next_hov {
                &self.accent_brush
            } else {
                &self.text_meta
            };
            fill_lyrics_triangle(
                &self.d2d_factory,
                &self.d2d_ctx,
                D2D_POINT_2F {
                    X: ncx + 2.0,
                    Y: ncy,
                },
                D2D_POINT_2F {
                    X: ncx - 4.0,
                    Y: ncy - 3.8,
                },
                D2D_POINT_2F {
                    X: ncx - 4.0,
                    Y: ncy + 3.8,
                },
                n_brush,
            );
            let nbar = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: ncx + 3.0,
                    top: ncy - 3.5,
                    right: ncx + 4.5,
                    bottom: ncy + 3.5,
                },
                radiusX: 0.7,
                radiusY: 0.7,
            };
            self.d2d_ctx.FillRoundedRectangle(&nbar, n_brush);

            // Top metadata row (Song/Artist after media buttons, MM:SS, Opacity Slider, Pin & Pos)
            let meta_left_rect = D2D_RECT_F {
                left: 116.0,
                top: pad + 4.0,
                right: w - 298.0,
                bottom: pad + 22.0,
            };
            draw_text_line(
                &self.d2d_ctx,
                &left_meta,
                &self.fmt_meta_left,
                &meta_left_rect,
                &self.text_meta,
            );

            let meta_right_rect = D2D_RECT_F {
                left: w - 294.0,
                top: pad + 4.0,
                right: w - 196.0,
                bottom: pad + 22.0,
            };
            draw_text_line(
                &self.d2d_ctx,
                &right_meta,
                &self.fmt_meta_right,
                &meta_right_rect,
                &self.text_meta,
            );

            // Inline Opacity Slider (track: w - 186 .. w - 134, readout: w - 130 .. w - 102)
            let sl_left = w - 186.0;
            let sl_w = 52.0f32;
            let sl_right = sl_left + sl_w;
            let sl_cy = pad + 13.0;
            let sl_hovered = LYRICS_SLIDER_DRAGGING.load(Ordering::SeqCst)
                || (local_x >= w - 192.0
                    && local_x <= w - 102.0
                    && local_y >= pad + 2.0
                    && local_y <= pad + 24.0);
            let op_frac = ((self.panel_opacity - 0.05) / 0.85).clamp(0.0, 1.0);
            let knob_x = sl_left + op_frac * sl_w;

            let sl_track = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: sl_left,
                    top: sl_cy - 1.5,
                    right: sl_right,
                    bottom: sl_cy + 1.5,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&sl_track, &self.track_bg_brush);
            if knob_x > sl_left + 1.5 {
                let sl_fill = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: sl_left,
                        top: sl_cy - 1.5,
                        right: knob_x,
                        bottom: sl_cy + 1.5,
                    },
                    radiusX: 1.5,
                    radiusY: 1.5,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&sl_fill, &self.accent_brush);
            }
            let knob = D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    X: knob_x,
                    Y: sl_cy,
                },
                radiusX: if sl_hovered { 4.8 } else { 4.0 },
                radiusY: if sl_hovered { 4.8 } else { 4.0 },
            };
            self.d2d_ctx.FillEllipse(
                &knob,
                if sl_hovered {
                    &self.text_active
                } else {
                    &self.accent_brush
                },
            );
            let op_label = format!("{}%", (self.panel_opacity * 100.0).round() as i32);
            let op_text_rect = D2D_RECT_F {
                left: w - 130.0,
                top: pad + 4.0,
                right: w - 102.0,
                bottom: pad + 22.0,
            };
            draw_text_line(
                &self.d2d_ctx,
                &op_label,
                &self.fmt_btn,
                &op_text_rect,
                if sl_hovered {
                    &self.accent_brush
                } else {
                    &self.text_meta
                },
            );

            // Always-on-Top Pin Icon button (w - 96 .. w - 72, y: pad + 4 .. pad + 22)
            let top_btn_rect = D2D_RECT_F {
                left: w - 96.0,
                top: pad + 4.0,
                right: w - 72.0,
                bottom: pad + 22.0,
            };
            let top_hovered = local_x >= top_btn_rect.left
                && local_x <= top_btn_rect.right
                && local_y >= top_btn_rect.top
                && local_y <= top_btn_rect.bottom;
            let top_rr = D2D1_ROUNDED_RECT {
                rect: top_btn_rect,
                radiusX: 6.0,
                radiusY: 6.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &top_rr,
                if self.always_on_top {
                    &self.pill_active_bg
                } else {
                    &self.pill_bg
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &top_rr,
                if self.always_on_top || top_hovered {
                    &self.pill_active_rim
                } else {
                    &self.rim_brush
                },
                1.0,
                None,
            );
            draw_lyrics_pin_icon(
                &self.d2d_ctx,
                (top_btn_rect.left + top_btn_rect.right) * 0.5,
                (top_btn_rect.top + top_btn_rect.bottom) * 0.5,
                self.always_on_top,
                if self.always_on_top || top_hovered {
                    &self.accent_brush
                } else {
                    &self.text_meta
                },
            );

            // Position cycle button (w - 66 .. w - 14, y: pad + 4 .. pad + 22)
            let pos_btn_rect = D2D_RECT_F {
                left: w - 66.0,
                top: pad + 4.0,
                right: w - 14.0,
                bottom: pad + 22.0,
            };
            let pos_hovered = local_x >= pos_btn_rect.left
                && local_x <= pos_btn_rect.right
                && local_y >= pos_btn_rect.top
                && local_y <= pos_btn_rect.bottom;
            let pos_rr = D2D1_ROUNDED_RECT {
                rect: pos_btn_rect,
                radiusX: 6.0,
                radiusY: 6.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &pos_rr,
                if pos_hovered {
                    &self.pill_active_bg
                } else {
                    &self.pill_bg
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &pos_rr,
                if pos_hovered {
                    &self.pill_active_rim
                } else {
                    &self.rim_brush
                },
                1.0,
                None,
            );
            draw_text_line(
                &self.d2d_ctx,
                "Pos ↕",
                &self.fmt_btn,
                &pos_btn_rect,
                if pos_hovered {
                    &self.accent_brush
                } else {
                    &self.text_active
                },
            );

            // Active synced lyric line (wrapped & centered with crisp 2px black stroke)
            let active_top = pad + 24.0;
            let active_bottom = active_top + primary_h + 2.0;
            let stroke_offsets: [(f32, f32); 8] = [
                (-2.0, 0.0),
                (2.0, 0.0),
                (0.0, -2.0),
                (0.0, 2.0),
                (-1.5, -1.5),
                (1.5, -1.5),
                (-1.5, 1.5),
                (1.5, 1.5),
            ];
            for (dx, dy) in stroke_offsets {
                let stroke_rect = D2D_RECT_F {
                    left: pad + 18.0 + dx,
                    top: active_top + dy,
                    right: w - pad - 18.0 + dx,
                    bottom: active_bottom + dy,
                };
                draw_text_line(
                    &self.d2d_ctx,
                    &primary_line,
                    &self.fmt_active,
                    &stroke_rect,
                    &self.text_shadow,
                );
            }
            let active_rect = D2D_RECT_F {
                left: pad + 18.0,
                top: active_top,
                right: w - pad - 18.0,
                bottom: active_bottom,
            };
            draw_text_line(
                &self.d2d_ctx,
                &primary_line,
                &self.fmt_active,
                &active_rect,
                &self.lyric_active_brush,
            );

            // Upcoming lyric line preview (wrapped & muted centered)
            if !secondary_line.is_empty() {
                let next_top = active_bottom + 2.0;
                let next_bottom = (next_top + secondary_h + 2.0).min(h - pad - 12.0);
                let next_rect = D2D_RECT_F {
                    left: pad + 24.0,
                    top: next_top,
                    right: w - pad - 24.0,
                    bottom: next_bottom,
                };
                draw_text_line(
                    &self.d2d_ctx,
                    &secondary_line,
                    &self.fmt_next,
                    &next_rect,
                    &self.text_next,
                );
            }

            // Bottom song progress rail (2.5px Fluent Azure fill)
            let rail_left = pad + 20.0;
            let rail_right = w - pad - 20.0;
            let rail_top = h - pad - 7.5;
            let rail_bottom = h - pad - 5.0;
            let rail_bg = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: rail_left,
                    top: rail_top,
                    right: rail_right,
                    bottom: rail_bottom,
                },
                radiusX: 1.25,
                radiusY: 1.25,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&rail_bg, &self.track_bg_brush);

            let fill_w = (rail_right - rail_left) * song_ratio;
            if fill_w > 2.0 {
                let rail_fg = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: rail_left,
                        top: rail_top,
                        right: rail_left + fill_w,
                        bottom: rail_bottom,
                    },
                    radiusX: 1.25,
                    radiusY: 1.25,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&rail_fg, &self.accent_brush);
            }

            self.d2d_ctx.EndDraw(None, None)?;
            self.swap_chain
                .Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0))
                .ok()?;
        }

        Ok(())
    }
}

fn format_mm_ss(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u32;
    format!("{}:{:02}", total / 60, total % 60)
}

unsafe fn measure_wrapped_height(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    text: &str,
    max_width: f32,
) -> f32 {
    unsafe {
        if text.trim().is_empty() {
            return 0.0;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let Ok(layout) = dwrite.CreateTextLayout(&wide, fmt, max_width.max(120.0), 400.0) else {
            return 28.0;
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if layout.GetMetrics(&mut metrics).is_ok() {
            metrics.height.ceil()
        } else {
            28.0
        }
    }
}

unsafe fn draw_text_line(
    ctx: &ID2D1DeviceContext,
    text: &str,
    format: &IDWriteTextFormat,
    rect: &D2D_RECT_F,
    brush: &ID2D1SolidColorBrush,
) {
    unsafe {
        let wide: Vec<u16> = text.encode_utf16().collect();
        ctx.DrawText(
            &wide,
            format,
            rect,
            brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

unsafe fn fill_lyrics_triangle(
    factory: &ID2D1Factory1,
    ctx: &ID2D1DeviceContext,
    p1: D2D_POINT_2F,
    p2: D2D_POINT_2F,
    p3: D2D_POINT_2F,
    brush: &ID2D1SolidColorBrush,
) {
    unsafe {
        if let Ok(geom) = factory.CreatePathGeometry() {
            let geom: ID2D1PathGeometry = geom.into();
            if let Ok(sink) = geom.Open() {
                sink.BeginFigure(p1, D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&[p2, p3]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    ctx.FillGeometry(&geom, brush, None);
                }
            }
        }
    }
}

unsafe fn draw_lyrics_pin_icon(
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    pinned: bool,
    brush: &ID2D1SolidColorBrush,
) {
    unsafe {
        let angle = if pinned { 0.0f32 } else { 0.72f32 };
        let (sin_a, cos_a) = angle.sin_cos();
        let p = |dx: f32, dy: f32| D2D_POINT_2F {
            X: cx + dx * cos_a - dy * sin_a,
            Y: cy + dx * sin_a + dy * cos_a,
        };
        ctx.DrawLine(p(-3.0, -4.4), p(3.0, -4.4), brush, 1.5, None);
        ctx.DrawLine(p(-1.4, -4.2), p(-1.4, 0.2), brush, 1.3, None);
        ctx.DrawLine(p(1.4, -4.2), p(1.4, 0.2), brush, 1.3, None);
        if pinned {
            ctx.DrawLine(p(0.0, -4.2), p(0.0, 0.2), brush, 1.7, None);
        }
        ctx.DrawLine(p(-3.8, 0.5), p(3.8, 0.5), brush, 1.5, None);
        ctx.DrawLine(p(0.0, 0.7), p(0.0, 5.0), brush, 1.3, None);
    }
}

fn create_lyrics_hwnd(
    width_px: i32,
    height_px: i32,
    always_on_top: bool,
    click_through_locked: bool,
    saved_pos: [i32; 2],
) -> windows::core::Result<HWND> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let class_name = w!("VeloNotchLyricsOverlayClass");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(lyrics_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
        let screen_h = GetSystemMetrics(SM_CYSCREEN).max(600);
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(screen_w);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(screen_h);

        let default_x = (screen_w - width_px) / 2;
        let default_y = (screen_h - height_px - 108).max(48);
        let is_unset = saved_pos[0] == 0 && saved_pos[1] == 0;
        let raw_x = if is_unset { default_x } else { saved_pos[0] };
        let raw_y = if is_unset { default_y } else { saved_pos[1] };

        let max_x = (vx + vw - width_px).max(vx);
        let min_y = vy + 40;
        let max_y = (vy + vh - height_px - 8).max(min_y);
        let x = raw_x.clamp(vx, max_x);
        let y = raw_y.clamp(min_y, max_y);

        let initial_ct = always_on_top || click_through_locked;
        let ex_style = match (always_on_top, initial_ct) {
            (true, true) => {
                WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
            }
            (true, false) => WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
            (false, true) => {
                WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT
            }
            (false, false) => WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        };

        CreateWindowExW(
            ex_style,
            class_name,
            w!("VeloNotch Synced Lyrics"),
            WS_POPUP,
            x,
            y,
            width_px,
            height_px,
            Some(HWND::default()),
            Some(HMENU::default()),
            Some(hinstance.into()),
            None,
        )
    }
}

unsafe fn persist_lyrics_position(hwnd: HWND) {
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_ok() {
            crate::config::VeloConfig::save_widget_position("lyrics", rect.left, rect.top);
        }
    }
}

fn slider_pct_from_x(local_x: i32, win_w: i32) -> i32 {
    let track_left = (win_w as f32) - 186.0;
    let frac = ((local_x as f32 - track_left) / 52.0).clamp(0.0, 1.0);
    (5.0 + frac * 85.0).round() as i32
}

fn hit_lyrics_control(local_x: i32, local_y: i32, win_w: i32) -> Option<u8> {
    if !(8..=30).contains(&local_y) {
        return None;
    }
    if (28..=53).contains(&local_x) {
        return Some(10);
    }
    if (55..=83).contains(&local_x) {
        return Some(11);
    }
    if (85..=110).contains(&local_x) {
        return Some(12);
    }
    if local_x >= win_w - 194 && local_x <= win_w - 102 {
        return Some(0);
    }
    if local_x >= win_w - 98 && local_x <= win_w - 70 {
        return Some(1);
    }
    if local_x >= win_w - 68 && local_x <= win_w - 12 {
        return Some(2);
    }
    None
}

fn is_on_lyrics_right_edge(lx: i32, win_w: i32) -> bool {
    lx >= win_w - 12 && lx <= win_w
}

unsafe extern "system" fn lyrics_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_SETCURSOR => {
                if !LYRICS_WINDOW_LOCKED.load(Ordering::SeqCst)
                    && !LYRICS_ALWAYS_ON_TOP.load(Ordering::SeqCst)
                {
                    if LYRICS_RESIZING_W.load(Ordering::SeqCst) {
                        if let Ok(cur) = LoadCursorW(None, IDC_SIZEWE) {
                            SetCursor(Some(cur));
                            return LRESULT(1);
                        }
                    }
                    let mut pt = POINT::default();
                    let mut rect = RECT::default();
                    if GetCursorPos(&mut pt).is_ok() && GetWindowRect(hwnd, &mut rect).is_ok() {
                        let lx = pt.x - rect.left;
                        let w = LYRICS_WIN_WIDTH.load(Ordering::SeqCst);
                        if is_on_lyrics_right_edge(lx, w) {
                            if let Ok(cur) = LoadCursorW(None, IDC_SIZEWE) {
                                SetCursor(Some(cur));
                                return LRESULT(1);
                            }
                        }
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONDOWN => {
                let lx = (lparam.0 & 0xFFFF) as i16 as i32;
                let ly = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let w = LYRICS_WIN_WIDTH.load(Ordering::SeqCst);
                if let Some(btn) = hit_lyrics_control(lx, ly, w) {
                    match btn {
                        10 => LYRICS_MEDIA_CMD.store(1, Ordering::SeqCst),
                        11 => LYRICS_MEDIA_CMD.store(2, Ordering::SeqCst),
                        12 => LYRICS_MEDIA_CMD.store(3, Ordering::SeqCst),
                        0 => {
                            let _ = SetCapture(hwnd);
                            LYRICS_SLIDER_DRAGGING.store(true, Ordering::SeqCst);
                            LYRICS_SLIDER_OPACITY_PCT
                                .store(slider_pct_from_x(lx, w), Ordering::SeqCst);
                        }
                        1 => LYRICS_BTN_TOGGLE_TOP.store(true, Ordering::SeqCst),
                        _ => LYRICS_BTN_CYCLE_POS.store(true, Ordering::SeqCst),
                    }
                    return LRESULT(0);
                }
                if !LYRICS_WINDOW_LOCKED.load(Ordering::SeqCst)
                    && !LYRICS_ALWAYS_ON_TOP.load(Ordering::SeqCst)
                {
                    if is_on_lyrics_right_edge(lx, w) {
                        let _ = SetCapture(hwnd);
                        LYRICS_RESIZING_W.store(true, Ordering::SeqCst);
                        return LRESULT(0);
                    }
                    let _ = ReleaseCapture();
                    let _ = SendMessageW(
                        hwnd,
                        WM_NCLBUTTONDOWN,
                        Some(WPARAM(HTCAPTION as usize)),
                        Some(LPARAM(0)),
                    );
                    persist_lyrics_position(hwnd);
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if LYRICS_SLIDER_DRAGGING.load(Ordering::SeqCst) {
                    let lx = (lparam.0 & 0xFFFF) as i16 as i32;
                    let w = LYRICS_WIN_WIDTH.load(Ordering::SeqCst);
                    LYRICS_SLIDER_OPACITY_PCT.store(slider_pct_from_x(lx, w), Ordering::SeqCst);
                    return LRESULT(0);
                }
                if LYRICS_RESIZING_W.load(Ordering::SeqCst) {
                    let lx = (lparam.0 & 0xFFFF) as i16 as i32;
                    let new_w = lx.clamp(LYRICS_MIN_WIDTH_PX, LYRICS_MAX_WIDTH_PX);
                    LYRICS_RESIZE_TARGET_W.store(new_w, Ordering::SeqCst);
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONUP => {
                if LYRICS_SLIDER_DRAGGING.swap(false, Ordering::SeqCst) {
                    let _ = ReleaseCapture();
                    LYRICS_SLIDER_COMMIT.store(true, Ordering::SeqCst);
                    return LRESULT(0);
                }
                if LYRICS_RESIZING_W.swap(false, Ordering::SeqCst) {
                    let _ = ReleaseCapture();
                    LYRICS_RESIZE_COMMIT.store(true, Ordering::SeqCst);
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CAPTURECHANGED => {
                if LYRICS_SLIDER_DRAGGING.swap(false, Ordering::SeqCst) {
                    LYRICS_SLIDER_COMMIT.store(true, Ordering::SeqCst);
                }
                if LYRICS_RESIZING_W.swap(false, Ordering::SeqCst) {
                    LYRICS_RESIZE_COMMIT.store(true, Ordering::SeqCst);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_EXITSIZEMOVE => {
                persist_lyrics_position(hwnd);
                LRESULT(0)
            }
            WM_NCHITTEST => {
                if !LYRICS_WINDOW_LOCKED.load(Ordering::SeqCst) {
                    let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                    let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    let mut rect = RECT::default();
                    if GetWindowRect(hwnd, &mut rect).is_ok() {
                        let lx = sx - rect.left;
                        let ly = sy - rect.top;
                        let w = LYRICS_WIN_WIDTH.load(Ordering::SeqCst);
                        if hit_lyrics_control(lx, ly, w).is_some()
                            || (!LYRICS_ALWAYS_ON_TOP.load(Ordering::SeqCst)
                                && is_on_lyrics_right_edge(lx, w))
                        {
                            return LRESULT(HTCLIENT as isize);
                        }
                    }
                    if !LYRICS_ALWAYS_ON_TOP.load(Ordering::SeqCst) {
                        return LRESULT(HTCAPTION as isize);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
