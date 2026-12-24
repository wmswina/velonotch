use crate::gpu::GpuContext;
use crate::taskbar::TaskbarMode;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1DeviceContext,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_WORD_WRAPPING_NO_WRAP,
    IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::{DXGI_PRESENT, IDXGISwapChain1};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetSystemMetrics, HMENU, RegisterClassExW, SM_CXSCREEN,
    SM_CYSCREEN, SW_HIDE, SW_SHOW, SetForegroundWindow, ShowWindow, WM_ACTIVATE, WM_CAPTURECHANGED,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;
use windows_numerics::Vector2 as D2D_POINT_2F;

const SETTINGS_W: i32 = 560;
const SETTINGS_H: i32 = 666;
const SLIDER_LEFT: f32 = 268.0;
const SLIDER_RIGHT: f32 = 486.0;
const SLIDER_TOP: f32 = 368.0;
const SLIDER_BOTTOM: f32 = 392.0;

static SETTINGS_DEACTIVATED: AtomicBool = AtomicBool::new(false);
static SETTINGS_CLOSE_REQ: AtomicBool = AtomicBool::new(false);
static SETTINGS_SLIDER_DRAGGING: AtomicBool = AtomicBool::new(false);
static SETTINGS_SLIDER_PCT: AtomicI32 = AtomicI32::new(-1);
static SETTINGS_SLIDER_COMMIT: AtomicBool = AtomicBool::new(false);
static SETTINGS_CLICKS: OnceLock<Mutex<Vec<(f32, f32)>>> = OnceLock::new();

fn push_click(x: f32, y: f32) {
    let q = SETTINGS_CLICKS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut g) = q.lock() {
        g.push((x, y));
    }
}

fn drain_clicks() -> Vec<(f32, f32)> {
    let q = SETTINGS_CLICKS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut g) = q.lock() {
        std::mem::take(&mut *g)
    } else {
        Vec::new()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsSnapshot {
    pub taskbar_mode: TaskbarMode,
    pub dock_auto_hide: bool,
    pub dock_show_vitals: bool,
    pub notch_tabs_visible: [bool; 7],
    pub run_at_startup: bool,
    pub running_as_admin: bool,
    pub w_weather: bool,
    pub w_vitals: bool,
    pub w_calendar: bool,
    pub w_footprint: bool,
    pub w_notes: bool,
    pub widgets_on_top: bool,
    pub notes_on_top: bool,
    pub lyrics_enabled: bool,
    pub lyrics_on_top: bool,
    pub lyrics_locked: bool,
    pub lyrics_opacity: f32,
    pub wp_enabled: bool,
    pub wp_pause_fs: bool,
    pub wp_mode_id: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SettingsAction {
    SetTaskbarMode(TaskbarMode),
    ToggleDockAutoHide,
    ToggleDockVitals,
    ToggleNotchTab(usize),
    ToggleRunAtStartup,
    RunAsAdmin,
    ToggleWeather,
    ToggleVitals,
    ToggleCalendar,
    ToggleFootprint,
    ToggleNotes,
    ToggleWidgetsOnTop,
    ToggleNotesOnTop,
    ToggleLyrics,
    ToggleLyricsOnTop,
    ToggleLyricsLock,
    LyricsOffset(i32),
    PreviewLyricsOpacity(f32),
    SetLyricsOpacity(f32),
    ToggleWallpaper,
    ToggleWallpaperPauseFs,
    SetWallpaperMode(i32),
    PickWallpaperVideo,
    OpenWallpaperStudio,
    OpenConfigFile,
    OpenNotesFile,
    ExitApp,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PillTone {
    Normal,
    Active,
    Danger,
}

/// Native GPU Obsidian Mica settings popup covering Dock, Taskbar, Widgets, and Lyrics.
/// Hidden (`SW_HIDE`) when closed for 0% idle CPU/GPU overhead.
pub struct SettingsWindow {
    hwnd: HWND,
    win_x: i32,
    win_y: i32,
    visible: bool,
    dirty: bool,
    last_auto_hidden: Instant,
    last_hover_idx: Option<usize>,
    last_slider_hover: bool,
    slider_last_pct: i32,
    last_snap: Option<SettingsSnapshot>,
    hit_targets: Vec<(D2D_RECT_F, SettingsAction)>,
    d2d_ctx: ID2D1DeviceContext,
    swap_chain: IDXGISwapChain1,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    bg_brush: ID2D1SolidColorBrush,
    rim_brush: ID2D1SolidColorBrush,
    card_bg: ID2D1SolidColorBrush,
    pill_bg: ID2D1SolidColorBrush,
    pill_hover_bg: ID2D1SolidColorBrush,
    pill_active_bg: ID2D1SolidColorBrush,
    pill_active_rim: ID2D1SolidColorBrush,
    pill_danger_bg: ID2D1SolidColorBrush,
    pill_danger_rim: ID2D1SolidColorBrush,
    text_primary: ID2D1SolidColorBrush,
    text_muted: ID2D1SolidColorBrush,
    accent_brush: ID2D1SolidColorBrush,
    danger_text_brush: ID2D1SolidColorBrush,
    fmt_title: IDWriteTextFormat,
    fmt_section: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
}

impl SettingsWindow {
    pub fn new(gpu: &GpuContext) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("VeloNotchSettingsClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(settings_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
            let screen_h = GetSystemMetrics(SM_CYSCREEN).max(600);
            let win_x = (screen_w - SETTINGS_W) / 2;
            let win_y = ((screen_h - SETTINGS_H) / 2).clamp(48, screen_h - SETTINGS_H - 48);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
                class_name,
                w!("VeloNotch Settings"),
                WS_POPUP,
                win_x,
                win_y,
                SETTINGS_W,
                SETTINGS_H,
                Some(HWND::default()),
                Some(HMENU::default()),
                Some(hinstance.into()),
                None,
            )?;

            let (swap_chain, d2d_ctx, dcomp_target, dcomp_visual) =
                gpu.create_composition_surface(hwnd, SETTINGS_W as u32, SETTINGS_H as u32)?;

            let bg_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.051,
                    g: 0.063,
                    b: 0.094,
                    a: 0.96,
                },
                None,
            )?;
            let rim_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.15,
                },
                None,
            )?;
            let card_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.04,
                },
                None,
            )?;
            let pill_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.075,
                },
                None,
            )?;
            let pill_hover_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.15,
                },
                None,
            )?;
            let pill_active_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.376,
                    g: 0.804,
                    b: 1.0,
                    a: 0.22,
                },
                None,
            )?;
            let pill_active_rim = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.376,
                    g: 0.804,
                    b: 1.0,
                    a: 0.62,
                },
                None,
            )?;
            let pill_danger_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.90,
                    g: 0.22,
                    b: 0.30,
                    a: 0.22,
                },
                None,
            )?;
            let pill_danger_rim = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.44,
                    b: 0.50,
                    a: 0.65,
                },
                None,
            )?;
            let text_primary = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.96,
                    g: 0.98,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;
            let text_muted = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.62,
                    g: 0.68,
                    b: 0.77,
                    a: 1.0,
                },
                None,
            )?;
            let accent_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.42,
                    g: 0.84,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;
            let danger_text_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.99,
                    g: 0.68,
                    b: 0.72,
                    a: 1.0,
                },
                None,
            )?;

            let make_fmt = |weight, size: f32, align| -> windows::core::Result<IDWriteTextFormat> {
                let fmt = gpu.dwrite.CreateTextFormat(
                    w!("Segoe UI"),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-US"),
                )?;
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = fmt.SetTextAlignment(align);
                let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                Ok(fmt)
            };

            let fmt_title = make_fmt(DWRITE_FONT_WEIGHT_BOLD, 16.0, DWRITE_TEXT_ALIGNMENT_LEADING)?;
            let fmt_section =
                make_fmt(DWRITE_FONT_WEIGHT_BOLD, 11.0, DWRITE_TEXT_ALIGNMENT_LEADING)?;
            let fmt_btn = make_fmt(
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                11.0,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;

            Ok(Self {
                hwnd,
                win_x,
                win_y,
                visible: false,
                dirty: true,
                last_auto_hidden: Instant::now() - Duration::from_secs(5),
                last_hover_idx: None,
                last_slider_hover: false,
                slider_last_pct: 30,
                last_snap: None,
                hit_targets: Vec::with_capacity(40),
                d2d_ctx,
                swap_chain,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                bg_brush,
                rim_brush,
                card_bg,
                pill_bg,
                pill_hover_bg,
                pill_active_bg,
                pill_active_rim,
                pill_danger_bg,
                pill_danger_rim,
                text_primary,
                text_muted,
                accent_brush,
                danger_text_brush,
                fmt_title,
                fmt_section,
                fmt_btn,
            })
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn show(&mut self) {
        SETTINGS_DEACTIVATED.store(false, Ordering::SeqCst);
        SETTINGS_CLOSE_REQ.store(false, Ordering::SeqCst);
        let _ = drain_clicks();
        self.visible = true;
        self.dirty = true;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(Some(self.hwnd));
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn toggle(&mut self) {
        if self.visible {
            self.hide();
        } else if self.last_auto_hidden.elapsed() > Duration::from_millis(220) {
            self.show();
        }
    }

    pub fn sync_window_flags(&mut self) {
        if SETTINGS_DEACTIVATED.swap(false, Ordering::SeqCst) {
            self.visible = false;
            self.last_auto_hidden = Instant::now();
        }
        if SETTINGS_CLOSE_REQ.swap(false, Ordering::SeqCst) {
            self.hide();
        }
    }

    pub fn poll_actions(&mut self) -> Vec<SettingsAction> {
        self.sync_window_flags();
        let mut actions = Vec::new();
        let pct = SETTINGS_SLIDER_PCT.swap(-1, Ordering::SeqCst);
        if pct >= 5 {
            self.slider_last_pct = pct;
            self.dirty = true;
            actions.push(SettingsAction::PreviewLyricsOpacity(pct as f32 / 100.0));
        }
        if SETTINGS_SLIDER_COMMIT.swap(false, Ordering::SeqCst) {
            self.dirty = true;
            actions.push(SettingsAction::SetLyricsOpacity(
                (self.slider_last_pct as f32 / 100.0).clamp(0.05, 0.90),
            ));
        }
        let clicks = drain_clicks();
        for (x, y) in clicks {
            for (rect, action) in self.hit_targets.iter().rev() {
                if x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom {
                    if *action == SettingsAction::Close {
                        self.hide();
                    } else {
                        self.dirty = true;
                        actions.push(*action);
                    }
                    break;
                }
            }
        }
        actions
    }

    pub fn render_if_visible(
        &mut self,
        snap: &SettingsSnapshot,
        cursor: POINT,
    ) -> windows::core::Result<()> {
        if !self.visible {
            return Ok(());
        }

        let lx = (cursor.x - self.win_x) as f32;
        let ly = (cursor.y - self.win_y) as f32;
        let hover_idx = self
            .hit_targets
            .iter()
            .position(|(r, _)| lx >= r.left && lx <= r.right && ly >= r.top && ly <= r.bottom);
        let slider_hover = SETTINGS_SLIDER_DRAGGING.load(Ordering::SeqCst)
            || ((262.0..=492.0).contains(&lx)
                && (SLIDER_TOP - 4.0..=SLIDER_BOTTOM + 4.0).contains(&ly));

        let snap_changed = self.last_snap.as_ref() != Some(snap);
        if !self.dirty
            && !snap_changed
            && hover_idx == self.last_hover_idx
            && slider_hover == self.last_slider_hover
        {
            return Ok(());
        }
        self.dirty = false;
        self.last_hover_idx = hover_idx;
        self.last_slider_hover = slider_hover;
        self.last_snap = Some(snap.clone());

        self.render_frame(snap, lx, ly)
    }

    fn render_frame(
        &mut self,
        snap: &SettingsSnapshot,
        cursor_x: f32,
        cursor_y: f32,
    ) -> windows::core::Result<()> {
        self.hit_targets.clear();
        let w = SETTINGS_W as f32;
        let h = SETTINGS_H as f32;
        let pad = 18.0f32;
        let inner_l = pad;
        let inner_r = w - pad;
        let inner_w = inner_r - inner_l;

        unsafe {
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            let outer = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 2.0,
                    top: 2.0,
                    right: w - 2.0,
                    bottom: h - 2.0,
                },
                radiusX: 20.0,
                radiusY: 20.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&outer, &self.bg_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&outer, &self.rim_brush, 1.0, None);

            // Header
            self.draw_text(
                "VeloNotch Settings",
                &self.fmt_title,
                &self.text_primary,
                D2D_RECT_F {
                    left: inner_l,
                    top: 14.0,
                    right: inner_r - 134.0,
                    bottom: 42.0,
                },
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_r - 128.0,
                    top: 15.0,
                    right: inner_r - 36.0,
                    bottom: 41.0,
                },
                "Open .toml",
                PillTone::Normal,
                SettingsAction::OpenConfigFile,
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_r - 30.0,
                    top: 15.0,
                    right: inner_r,
                    bottom: 41.0,
                },
                "×",
                PillTone::Normal,
                SettingsAction::Close,
                cursor_x,
                cursor_y,
            );

            // Section 1: Dock & Windows Taskbar (y: 52..142)
            let s1_top = 52.0;
            self.draw_section_box(
                inner_l,
                s1_top,
                inner_r,
                s1_top + 88.0,
                "DOCK & WINDOWS TASKBAR",
            );
            let y1a = s1_top + 26.0;
            let w3 = (inner_w - 28.0) / 3.0;
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 10.0,
                    top: y1a,
                    right: inner_l + 10.0 + w3,
                    bottom: y1a + 24.0,
                },
                "Taskbar: Full Hide",
                if snap.taskbar_mode == TaskbarMode::FullHide {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::SetTaskbarMode(TaskbarMode::FullHide),
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 14.0 + w3,
                    top: y1a,
                    right: inner_l + 14.0 + 2.0 * w3,
                    bottom: y1a + 24.0,
                },
                "Taskbar: Auto-Hide",
                if snap.taskbar_mode == TaskbarMode::AutoHide {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::SetTaskbarMode(TaskbarMode::AutoHide),
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 18.0 + 2.0 * w3,
                    top: y1a,
                    right: inner_r - 10.0,
                    bottom: y1a + 24.0,
                },
                "Taskbar: Normal",
                if snap.taskbar_mode == TaskbarMode::Normal {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::SetTaskbarMode(TaskbarMode::Normal),
                cursor_x,
                cursor_y,
            );
            let y1b = y1a + 30.0;
            let w4_top = (inner_w - 32.0) / 4.0;
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 10.0,
                    top: y1b,
                    right: inner_l + 10.0 + w4_top,
                    bottom: y1b + 24.0,
                },
                if snap.dock_auto_hide {
                    "Auto-Hide: ON"
                } else {
                    "Auto-Hide: OFF"
                },
                if snap.dock_auto_hide {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::ToggleDockAutoHide,
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 14.0 + w4_top,
                    top: y1b,
                    right: inner_l + 14.0 + 2.0 * w4_top,
                    bottom: y1b + 24.0,
                },
                if snap.dock_show_vitals {
                    "Dock Vitals: ON"
                } else {
                    "Dock Vitals: OFF"
                },
                if snap.dock_show_vitals {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::ToggleDockVitals,
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 18.0 + 2.0 * w4_top,
                    top: y1b,
                    right: inner_l + 18.0 + 3.0 * w4_top,
                    bottom: y1b + 24.0,
                },
                if snap.run_at_startup {
                    "Startup: ON"
                } else {
                    "Startup: OFF"
                },
                if snap.run_at_startup {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::ToggleRunAtStartup,
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 22.0 + 3.0 * w4_top,
                    top: y1b,
                    right: inner_r - 10.0,
                    bottom: y1b + 24.0,
                },
                if snap.running_as_admin {
                    "Admin: Active"
                } else {
                    "Run as Admin"
                },
                if snap.running_as_admin {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::RunAsAdmin,
                cursor_x,
                cursor_y,
            );

            // Section 2: Notch Tabs Visibility (y: 148..208)
            let s_tabs_top = 148.0;
            self.draw_section_box(
                inner_l,
                s_tabs_top,
                inner_r,
                s_tabs_top + 60.0,
                "NOTCH TABS (SHOW / HIDE)",
            );
            let y_tabs = s_tabs_top + 26.0;
            let w6 = (inner_w - 40.0) / 7.0;
            let tab_labels = [
                "Media", "Focus", "Timer", "Shelf", "Control", "Daily", "Calendar",
            ];
            for (i, lbl) in tab_labels.into_iter().enumerate() {
                let x = inner_l + 10.0 + (i as f32) * (w6 + 4.0);
                self.draw_pill(
                    D2D_RECT_F {
                        left: x,
                        top: y_tabs,
                        right: x + w6,
                        bottom: y_tabs + 24.0,
                    },
                    lbl,
                    if snap.notch_tabs_visible[i] {
                        PillTone::Active
                    } else {
                        PillTone::Normal
                    },
                    SettingsAction::ToggleNotchTab(i),
                    cursor_x,
                    cursor_y,
                );
            }

            // Section 3: Desktop Widgets (y: 216..304)
            let s2_top = 216.0;
            self.draw_section_box(inner_l, s2_top, inner_r, s2_top + 88.0, "DESKTOP WIDGETS");
            let y2a = s2_top + 26.0;
            let w5 = (inner_w - 36.0) / 5.0;
            let w_items = [
                ("Weather", snap.w_weather, SettingsAction::ToggleWeather),
                ("Vitals", snap.w_vitals, SettingsAction::ToggleVitals),
                ("Calendar", snap.w_calendar, SettingsAction::ToggleCalendar),
                (
                    "Footprint",
                    snap.w_footprint,
                    SettingsAction::ToggleFootprint,
                ),
                ("Scratchpad", snap.w_notes, SettingsAction::ToggleNotes),
            ];
            for (i, (lbl, on, act)) in w_items.into_iter().enumerate() {
                let x = inner_l + 10.0 + (i as f32) * (w5 + 4.0);
                self.draw_pill(
                    D2D_RECT_F {
                        left: x,
                        top: y2a,
                        right: x + w5,
                        bottom: y2a + 24.0,
                    },
                    lbl,
                    if on {
                        PillTone::Active
                    } else {
                        PillTone::Normal
                    },
                    act,
                    cursor_x,
                    cursor_y,
                );
            }
            let y2b = y2a + 30.0;
            let w2 = (inner_w - 24.0) / 2.0;
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 10.0,
                    top: y2b,
                    right: inner_l + 10.0 + w2,
                    bottom: y2b + 24.0,
                },
                if snap.widgets_on_top {
                    "All Widgets Always on Top: ON"
                } else {
                    "All Widgets Always on Top: OFF"
                },
                if snap.widgets_on_top {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::ToggleWidgetsOnTop,
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 14.0 + w2,
                    top: y2b,
                    right: inner_r - 10.0,
                    bottom: y2b + 24.0,
                },
                if snap.notes_on_top {
                    "Scratchpad Always on Top: ON"
                } else {
                    "Scratchpad Always on Top: OFF"
                },
                if snap.notes_on_top {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::ToggleNotesOnTop,
                cursor_x,
                cursor_y,
            );

            // Section 4: Synced Lyrics (y: 312..400)
            let s3_top = 312.0;
            self.draw_section_box(
                inner_l,
                s3_top,
                inner_r,
                s3_top + 88.0,
                "SYNCED LYRICS OVERLAY",
            );
            let y3a = s3_top + 26.0;
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 10.0,
                    top: y3a,
                    right: inner_l + 10.0 + w3,
                    bottom: y3a + 24.0,
                },
                if snap.lyrics_enabled {
                    "Show Lyrics: ON"
                } else {
                    "Show Lyrics: OFF"
                },
                if snap.lyrics_enabled {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::ToggleLyrics,
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 14.0 + w3,
                    top: y3a,
                    right: inner_l + 14.0 + 2.0 * w3,
                    bottom: y3a + 24.0,
                },
                if snap.lyrics_on_top {
                    "Always on Top: ON"
                } else {
                    "Always on Top: OFF"
                },
                if snap.lyrics_on_top {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::ToggleLyricsOnTop,
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 18.0 + 2.0 * w3,
                    top: y3a,
                    right: inner_r - 10.0,
                    bottom: y3a + 24.0,
                },
                if snap.lyrics_locked {
                    "Lock Position: ON"
                } else {
                    "Lock Position: OFF"
                },
                if snap.lyrics_locked {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::ToggleLyricsLock,
                cursor_x,
                cursor_y,
            );
            let y3b = y3a + 30.0;
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 10.0,
                    top: y3b,
                    right: inner_l + 94.0,
                    bottom: y3b + 24.0,
                },
                "Sync -0.25s",
                PillTone::Normal,
                SettingsAction::LyricsOffset(-250),
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 100.0,
                    top: y3b,
                    right: inner_l + 184.0,
                    bottom: y3b + 24.0,
                },
                "Sync +0.25s",
                PillTone::Normal,
                SettingsAction::LyricsOffset(250),
                cursor_x,
                cursor_y,
            );
            self.draw_text(
                "Opacity",
                &self.fmt_btn,
                &self.text_muted,
                D2D_RECT_F {
                    left: inner_l + 194.0,
                    top: y3b,
                    right: SLIDER_LEFT - 4.0,
                    bottom: y3b + 24.0,
                },
            );

            // Continuous draggable Opacity Slider (SLIDER_LEFT..SLIDER_RIGHT)
            let sl_hovered = SETTINGS_SLIDER_DRAGGING.load(Ordering::SeqCst)
                || ((262.0..=492.0).contains(&cursor_x)
                    && (SLIDER_TOP - 4.0..=SLIDER_BOTTOM + 4.0).contains(&cursor_y));
            let op_frac = ((snap.lyrics_opacity - 0.05) / 0.85).clamp(0.0, 1.0);
            let sl_w = SLIDER_RIGHT - SLIDER_LEFT;
            let knob_x = SLIDER_LEFT + op_frac * sl_w;
            let sl_cy = (SLIDER_TOP + SLIDER_BOTTOM) * 0.5;

            let rail = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: SLIDER_LEFT,
                    top: sl_cy - 2.5,
                    right: SLIDER_RIGHT,
                    bottom: sl_cy + 2.5,
                },
                radiusX: 2.5,
                radiusY: 2.5,
            };
            self.d2d_ctx.FillRoundedRectangle(&rail, &self.pill_bg);
            self.d2d_ctx
                .DrawRoundedRectangle(&rail, &self.rim_brush, 0.8, None);
            if knob_x > SLIDER_LEFT + 2.0 {
                let fill = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: SLIDER_LEFT,
                        top: sl_cy - 2.5,
                        right: knob_x,
                        bottom: sl_cy + 2.5,
                    },
                    radiusX: 2.5,
                    radiusY: 2.5,
                };
                self.d2d_ctx.FillRoundedRectangle(&fill, &self.accent_brush);
            }
            let thumb_r = if sl_hovered { 7.5 } else { 6.5 };
            let thumb = D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    X: knob_x,
                    Y: sl_cy,
                },
                radiusX: thumb_r,
                radiusY: thumb_r,
            };
            self.d2d_ctx.FillEllipse(
                &thumb,
                if sl_hovered {
                    &self.text_primary
                } else {
                    &self.accent_brush
                },
            );
            self.d2d_ctx
                .DrawEllipse(&thumb, &self.pill_active_rim, 1.4, None);

            let pct_str = format!("{}%", (snap.lyrics_opacity * 100.0).round() as i32);
            self.draw_text(
                &pct_str,
                &self.fmt_btn,
                if sl_hovered {
                    &self.accent_brush
                } else {
                    &self.text_primary
                },
                D2D_RECT_F {
                    left: SLIDER_RIGHT + 6.0,
                    top: y3b,
                    right: inner_r - 10.0,
                    bottom: y3b + 24.0,
                },
            );

            // Section 4: Live Wallpaper (y: 416..596)
            let s4_top = 416.0;
            let w2_wp = (inner_w - 24.0) / 2.0;
            let w4_wp = (inner_w - 32.0) / 4.0;
            let w5_wp = (inner_w - 36.0) / 5.0;
            self.draw_section_box(inner_l, s4_top, inner_r, s4_top + 180.0, "LIVE WALLPAPER (RUST D3D11)");
            let y4a = s4_top + 26.0;
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 10.0,
                    top: y4a,
                    right: inner_l + 10.0 + w2_wp,
                    bottom: y4a + 24.0,
                },
                if snap.wp_enabled {
                    "Live Wallpaper: ON"
                } else {
                    "Live Wallpaper: OFF"
                },
                if snap.wp_enabled {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::ToggleWallpaper,
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 14.0 + w2_wp,
                    top: y4a,
                    right: inner_r - 10.0,
                    bottom: y4a + 24.0,
                },
                if snap.wp_pause_fs {
                    "Pause on Fullscreen: ON"
                } else {
                    "Pause on Fullscreen: OFF"
                },
                if snap.wp_pause_fs {
                    PillTone::Active
                } else {
                    PillTone::Normal
                },
                SettingsAction::ToggleWallpaperPauseFs,
                cursor_x,
                cursor_y,
            );
            let y4b = y4a + 30.0;
            let wp_row1 = [
                ("Weather Sync", 7),
                ("Aurora", 1),
                ("Obsidian", 2),
                ("Alpine", 3),
            ];
            for (i, (lbl, mode_id)) in wp_row1.into_iter().enumerate() {
                let x = inner_l + 10.0 + (i as f32) * (w4_wp + 4.0);
                self.draw_pill(
                    D2D_RECT_F {
                        left: x,
                        top: y4b,
                        right: x + w4_wp,
                        bottom: y4b + 24.0,
                    },
                    lbl,
                    if snap.wp_mode_id == mode_id {
                        PillTone::Active
                    } else {
                        PillTone::Normal
                    },
                    SettingsAction::SetWallpaperMode(mode_id),
                    cursor_x,
                    cursor_y,
                );
            }
            let y4c = y4b + 30.0;
            let wp_row2 = [
                ("Midnight Rain", 4, SettingsAction::SetWallpaperMode(4)),
                ("Liquid Silk", 5, SettingsAction::SetWallpaperMode(5)),
                ("Pick Video...", 6, SettingsAction::PickWallpaperVideo),
                ("3D Studio...", -1, SettingsAction::OpenWallpaperStudio),
            ];
            for (i, (lbl, mode_id, act)) in wp_row2.into_iter().enumerate() {
                let x = inner_l + 10.0 + (i as f32) * (w4_wp + 4.0);
                self.draw_pill(
                    D2D_RECT_F {
                        left: x,
                        top: y4c,
                        right: x + w4_wp,
                        bottom: y4c + 24.0,
                    },
                    lbl,
                    if mode_id > 0 && snap.wp_mode_id == mode_id {
                        PillTone::Active
                    } else {
                        PillTone::Normal
                    },
                    act,
                    cursor_x,
                    cursor_y,
                );
            }

            let y4d = y4c + 30.0;
            let wp_3d_row1 = [
                ("Cyberpunk", 10),
                ("Island", 11),
                ("Chrome", 12),
                ("Space", 13),
                ("Japan", 14),
            ];
            for (i, (lbl, mode_id)) in wp_3d_row1.into_iter().enumerate() {
                let x = inner_l + 10.0 + (i as f32) * (w5_wp + 4.0);
                self.draw_pill(
                    D2D_RECT_F {
                        left: x,
                        top: y4d,
                        right: x + w5_wp,
                        bottom: y4d + 24.0,
                    },
                    lbl,
                    if snap.wp_mode_id == mode_id {
                        PillTone::Active
                    } else {
                        PillTone::Normal
                    },
                    SettingsAction::SetWallpaperMode(mode_id),
                    cursor_x,
                    cursor_y,
                );
            }
            let y4e = y4d + 30.0;
            let wp_3d_row2 = [
                ("Digital", 15),
                ("Ocean", 16),
                ("Mountains", 17),
                ("Orbital", 18),
                ("Cosmic", 19),
            ];
            for (i, (lbl, mode_id)) in wp_3d_row2.into_iter().enumerate() {
                let x = inner_l + 10.0 + (i as f32) * (w5_wp + 4.0);
                self.draw_pill(
                    D2D_RECT_F {
                        left: x,
                        top: y4e,
                        right: x + w5_wp,
                        bottom: y4e + 24.0,
                    },
                    lbl,
                    if snap.wp_mode_id == mode_id {
                        PillTone::Active
                    } else {
                        PillTone::Normal
                    },
                    SettingsAction::SetWallpaperMode(mode_id),
                    cursor_x,
                    cursor_y,
                );
            }

            // Footer row (y: 610..640)
            let fy = 610.0;
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l,
                    top: fy,
                    right: inner_l + w3,
                    bottom: fy + 30.0,
                },
                "Edit Notes File",
                PillTone::Normal,
                SettingsAction::OpenNotesFile,
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + w3 + 8.0,
                    top: fy,
                    right: inner_l + 2.0 * w3 + 8.0,
                    bottom: fy + 30.0,
                },
                "Close (Esc)",
                PillTone::Normal,
                SettingsAction::Close,
                cursor_x,
                cursor_y,
            );
            self.draw_pill(
                D2D_RECT_F {
                    left: inner_l + 2.0 * w3 + 16.0,
                    top: fy,
                    right: inner_r,
                    bottom: fy + 30.0,
                },
                "Exit VeloNotch",
                PillTone::Danger,
                SettingsAction::ExitApp,
                cursor_x,
                cursor_y,
            );

            self.d2d_ctx.EndDraw(None, None)?;
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        Ok(())
    }

    unsafe fn draw_section_box(&self, left: f32, top: f32, right: f32, bottom: f32, title: &str) {
        unsafe {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left,
                    top,
                    right,
                    bottom,
                },
                radiusX: 12.0,
                radiusY: 12.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&rr, &self.card_bg);
            self.d2d_ctx
                .DrawRoundedRectangle(&rr, &self.rim_brush, 1.0, None);
            self.draw_text(
                title,
                &self.fmt_section,
                &self.accent_brush,
                D2D_RECT_F {
                    left: left + 12.0,
                    top: top + 4.0,
                    right: right - 12.0,
                    bottom: top + 22.0,
                },
            );
        }
    }

    unsafe fn draw_pill(
        &mut self,
        rect: D2D_RECT_F,
        label: &str,
        tone: PillTone,
        action: SettingsAction,
        cursor_x: f32,
        cursor_y: f32,
    ) {
        unsafe {
            let hovered = cursor_x >= rect.left
                && cursor_x <= rect.right
                && cursor_y >= rect.top
                && cursor_y <= rect.bottom;
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 8.0,
                radiusY: 8.0,
            };
            let (fill, rim, text_brush) = match tone {
                PillTone::Active => (
                    &self.pill_active_bg,
                    &self.pill_active_rim,
                    &self.accent_brush,
                ),
                PillTone::Danger => (
                    &self.pill_danger_bg,
                    &self.pill_danger_rim,
                    &self.danger_text_brush,
                ),
                PillTone::Normal => (
                    if hovered {
                        &self.pill_hover_bg
                    } else {
                        &self.pill_bg
                    },
                    if hovered {
                        &self.pill_active_rim
                    } else {
                        &self.rim_brush
                    },
                    if hovered {
                        &self.text_primary
                    } else {
                        &self.text_muted
                    },
                ),
            };
            self.d2d_ctx.FillRoundedRectangle(&rr, fill);
            self.d2d_ctx.DrawRoundedRectangle(&rr, rim, 1.0, None);
            self.draw_text(label, &self.fmt_btn, text_brush, rect);
            self.hit_targets.push((rect, action));
        }
    }

    unsafe fn draw_text(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        brush: &ID2D1SolidColorBrush,
        rect: D2D_RECT_F,
    ) {
        unsafe {
            let wide: Vec<u16> = text.encode_utf16().collect();
            if wide.is_empty() {
                return;
            }
            self.d2d_ctx.DrawText(
                &wide,
                format,
                &rect,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

fn settings_slider_pct(x: f32) -> i32 {
    let frac = ((x - SLIDER_LEFT) / (SLIDER_RIGHT - SLIDER_LEFT)).clamp(0.0, 1.0);
    (5.0 + frac * 85.0).round() as i32
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                if (SLIDER_TOP - 4.0..=SLIDER_BOTTOM + 4.0).contains(&y)
                    && (SLIDER_LEFT - 6.0..=SLIDER_RIGHT + 6.0).contains(&x)
                {
                    let _ = SetCapture(hwnd);
                    SETTINGS_SLIDER_DRAGGING.store(true, Ordering::SeqCst);
                    SETTINGS_SLIDER_PCT.store(settings_slider_pct(x), Ordering::SeqCst);
                    return LRESULT(0);
                }
                push_click(x, y);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if SETTINGS_SLIDER_DRAGGING.load(Ordering::SeqCst) {
                    let x = (lparam.0 & 0xFFFF) as i16 as f32;
                    SETTINGS_SLIDER_PCT.store(settings_slider_pct(x), Ordering::SeqCst);
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONUP => {
                if SETTINGS_SLIDER_DRAGGING.swap(false, Ordering::SeqCst) {
                    let _ = ReleaseCapture();
                    SETTINGS_SLIDER_COMMIT.store(true, Ordering::SeqCst);
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CAPTURECHANGED => {
                if SETTINGS_SLIDER_DRAGGING.swap(false, Ordering::SeqCst) {
                    SETTINGS_SLIDER_COMMIT.store(true, Ordering::SeqCst);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_KEYDOWN => {
                if wparam.0 as u16 == VK_ESCAPE.0 {
                    SETTINGS_CLOSE_REQ.store(true, Ordering::SeqCst);
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) == 0 {
                    SETTINGS_DEACTIVATED.store(true, Ordering::SeqCst);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
