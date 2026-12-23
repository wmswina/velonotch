use crate::config::{DockConfig, PinnedAppEntry, VeloConfig};
use crate::gpu::GpuContext;
use crate::physics::dock_cosine_scale;
use crate::telemetry::HardwareVitals;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::ffi::c_void;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT, ID2D1Bitmap1,
    ID2D1DeviceContext, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGISwapChain1;
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, HBITMAP, HBRUSH, HDC, HGDIOBJ, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_RESIZETOFIT,
    ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, BringWindowToTop, CreatePopupMenu, CreateWindowExW, DI_NORMAL, DefWindowProcW,
    DestroyMenu, DrawIconEx, EnumChildWindows, EnumWindows, GCLP_HICON, GCLP_HICONSM, GW_OWNER,
    GWL_EXSTYLE, GetClassLongPtrW, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetSystemMetrics, GetWindow, GetWindowLongW, GetWindowPlacement, GetWindowTextW,
    GetWindowThreadProcessId, HICON, HMENU, ICON_BIG, ICON_SMALL2, IDI_APPLICATION, IsIconic,
    IsWindow, IsWindowVisible, LoadIconW, MF_STRING, PostMessageW, RegisterClassExW, SM_CXSCREEN,
    SM_CYSCREEN, SMTO_ABORTIFHUNG, SW_MINIMIZE, SW_RESTORE, SW_SHOWMAXIMIZED, SW_SHOWNORMAL,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageTimeoutW,
    SetForegroundWindow, SetWindowLongW, SetWindowPos, ShowWindow, ShowWindowAsync,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenu, WINDOWPLACEMENT,
    WM_CAPTURECHANGED, WM_CLOSE, WM_GETICON, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_RBUTTONUP, WNDCLASSEXW, WPF_RESTORETOMAXIMIZED, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    WS_VISIBLE,
};
use windows::core::BOOL;
use windows::core::{HSTRING, PCWSTR, w};
use windows_numerics::Vector2 as D2D_POINT_2F;

const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

#[repr(C)]
#[derive(Default)]
struct GdiBitmapHeader {
    bm_type: i32,
    bm_width: i32,
    bm_height: i32,
    bm_width_bytes: i32,
    bm_planes: u16,
    bm_bits_pixel: u16,
    bm_bits: *mut c_void,
}

#[repr(C)]
#[derive(Default)]
struct WinIconInfo {
    f_icon: i32,
    x_hotspot: u32,
    y_hotspot: u32,
    hbm_mask: *mut c_void,
    hbm_color: *mut c_void,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn PrivateExtractIconsW(
        sz_file_name: *const u16,
        n_icon_index: i32,
        cx_icon: i32,
        cy_icon: i32,
        phicon: *mut *mut c_void,
        piconid: *mut u32,
        n_icons: u32,
        flags: u32,
    ) -> u32;
    fn GetIconInfo(hicon: *mut c_void, piconinfo: *mut WinIconInfo) -> i32;
    fn DestroyIcon(hicon: *mut c_void) -> i32;
    fn SwitchToThisWindow(hwnd: *mut c_void, alt_tab: i32);
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(h: *mut c_void, c: i32, pv: *mut c_void) -> i32;
    fn GetDIBits(
        hdc: *mut c_void,
        hbm: *mut c_void,
        start: u32,
        c_lines: u32,
        lpv_bits: *mut c_void,
        lpbmi: *mut BITMAPINFO,
        usage: u32,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(
        dw_desired_access: u32,
        b_inherit_handle: i32,
        dw_process_id: u32,
    ) -> *mut c_void;
    fn QueryFullProcessImageNameW(
        h_process: *mut c_void,
        dw_flags: u32,
        lp_exe_name: *mut u16,
        lpdw_size: *mut u32,
    ) -> i32;
    fn GetApplicationUserModelId(
        h_process: *mut c_void,
        application_user_model_id_length: *mut u32,
        application_user_model_id: *mut u16,
    ) -> i32;
    fn CloseHandle(h_object: *mut c_void) -> i32;
}

const DOCK_VITALS_W: f32 = 256.0;
const DOCK_VITALS_GAP: f32 = 22.0;

static DOCK_CLICK_PENDING: AtomicBool = AtomicBool::new(false);
static DOCK_CLICK_X: AtomicI32 = AtomicI32::new(0);
static DOCK_RCLICK_PENDING: AtomicBool = AtomicBool::new(false);
static DOCK_RCLICK_X: AtomicI32 = AtomicI32::new(0);
static DOCK_LBUTTON_DOWN: AtomicBool = AtomicBool::new(false);
static DOCK_DOWN_X: AtomicI32 = AtomicI32::new(0);
static DOCK_CUR_X: AtomicI32 = AtomicI32::new(0);
static DOCK_DRAGGING: AtomicBool = AtomicBool::new(false);
static DOCK_DRAG_ENDED: AtomicBool = AtomicBool::new(false);
static DOCK_RELOAD_PINNED: AtomicBool = AtomicBool::new(false);

pub fn request_reload_pinned() {
    DOCK_RELOAD_PINNED.store(true, Ordering::SeqCst);
}

#[derive(Clone)]
struct OpenApp {
    id: String,
    hwnd: Option<HWND>,
    target: String,
    title: String,
    is_pinned: bool,
    is_foreground: bool,
    current_scale: f32,
    slot_left: f32,
    slot_right: f32,
}

struct CachedIcon {
    bmp: ID2D1Bitmap1,
    is_fallback: bool,
    retries: u8,
}

/// Native GPU-accelerated Bottom Smart Dock window.
/// Shares the single process-wide GpuContext, extracts crisp 128x128 icons into cached
/// Direct2D GPU bitmaps with bicubic filtering, supports Pin/Unpin, and clicks to launch,
/// focus, restore, or minimize apps.
pub struct DockWindow {
    hwnd: HWND,
    screen_w: i32,
    screen_h: i32,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    base_icon: f32,
    max_scale: f32,
    auto_hide: bool,
    dock_revealed: bool,
    reveal_progress: f32,
    hide_deadline: Option<Instant>,
    last_presented_hidden: bool,
    click_through: bool,
    hovered_idx: Option<usize>,
    drag_pinned_idx: Option<usize>,
    scales_moving: bool,
    last_render_hash: u64,
    show_vitals: bool,
    vitals_rect: Option<D2D_RECT_F>,
    vitals_hovered: bool,
    last_vitals: HardwareVitals,
    pinned: Vec<PinnedAppEntry>,
    apps: Vec<OpenApp>,
    icon_cache: HashMap<String, CachedIcon>,
    last_refresh: Instant,
    d2d_ctx: ID2D1DeviceContext,
    swap_chain: IDXGISwapChain1,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    glass_brush: ID2D1SolidColorBrush,
    rim_brush: ID2D1SolidColorBrush,
    hover_tile_brush: ID2D1SolidColorBrush,
    accent_brush: ID2D1SolidColorBrush,
    inactive_dot_brush: ID2D1SolidColorBrush,
    tooltip_bg_brush: ID2D1SolidColorBrush,
    text_brush: ID2D1SolidColorBrush,
    muted_brush: ID2D1SolidColorBrush,
    green_brush: ID2D1SolidColorBrush,
    amber_brush: ID2D1SolidColorBrush,
    danger_brush: ID2D1SolidColorBrush,
    vitals_card_brush: ID2D1SolidColorBrush,
    vitals_card_hover_brush: ID2D1SolidColorBrush,
    vitals_track_brush: ID2D1SolidColorBrush,
    tooltip_fmt: IDWriteTextFormat,
    vitals_label_fmt: IDWriteTextFormat,
    vitals_label_center_fmt: IDWriteTextFormat,
    vitals_val_right_fmt: IDWriteTextFormat,
    vitals_val_center_fmt: IDWriteTextFormat,
}

impl DockWindow {
    pub fn new(gpu: &GpuContext, cfg: &DockConfig) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("VeloDockHostClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(dock_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            let win_w = (screen_w - 40).clamp(640, 1480);
            let win_h = 128;
            let win_x = (screen_w - win_w) / 2;
            let win_y = screen_h - win_h;

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT,
                class_name,
                w!("VeloNotch Smart Dock"),
                WS_POPUP | WS_VISIBLE,
                win_x,
                win_y,
                win_w,
                win_h,
                Some(HWND::default()),
                Some(HMENU::default()),
                Some(hinstance.into()),
                None,
            )?;

            let (swap_chain, d2d_ctx, dcomp_target, dcomp_visual) =
                gpu.create_composition_surface(hwnd, win_w as u32, win_h as u32)?;

            let glass_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.055,
                    g: 0.067,
                    b: 0.094,
                    a: 0.90,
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
            let hover_tile_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.10,
                },
                None,
            )?;
            let accent_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.376,
                    g: 0.804,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;
            let inactive_dot_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.80,
                    g: 0.84,
                    b: 0.90,
                    a: 0.55,
                },
                None,
            )?;
            let tooltip_bg_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.07,
                    g: 0.09,
                    b: 0.13,
                    a: 0.95,
                },
                None,
            )?;
            let text_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.95,
                    g: 0.97,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;
            let muted_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.64,
                    g: 0.70,
                    b: 0.80,
                    a: 0.92,
                },
                None,
            )?;
            let green_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.25,
                    g: 0.85,
                    b: 0.56,
                    a: 1.0,
                },
                None,
            )?;
            let amber_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.72,
                    b: 0.24,
                    a: 1.0,
                },
                None,
            )?;
            let danger_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.36,
                    b: 0.42,
                    a: 1.0,
                },
                None,
            )?;
            let vitals_card_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.045,
                },
                None,
            )?;
            let vitals_card_hover_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.095,
                },
                None,
            )?;
            let vitals_track_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.11,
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

            let tooltip_fmt = make_fmt(
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                11.5,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let vitals_label_fmt = make_fmt(
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                9.0,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let vitals_label_center_fmt = make_fmt(
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                8.5,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let vitals_val_right_fmt = make_fmt(
                DWRITE_FONT_WEIGHT_BOLD,
                10.5,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            )?;
            let vitals_val_center_fmt =
                make_fmt(DWRITE_FONT_WEIGHT_BOLD, 11.5, DWRITE_TEXT_ALIGNMENT_CENTER)?;

            let mut dock = Self {
                hwnd,
                screen_w,
                screen_h,
                win_x,
                win_y,
                win_w,
                win_h,
                base_icon: (cfg.base_icon_size_px as f32).clamp(36.0, 56.0),
                max_scale: cfg.magnification_scale.clamp(1.1, 1.65),
                auto_hide: cfg.auto_hide,
                dock_revealed: !cfg.auto_hide,
                reveal_progress: if cfg.auto_hide { 0.0 } else { 1.0 },
                hide_deadline: None,
                last_presented_hidden: false,
                click_through: true,
                hovered_idx: None,
                drag_pinned_idx: None,
                scales_moving: false,
                last_render_hash: 0,
                show_vitals: cfg.show_vitals,
                vitals_rect: None,
                vitals_hovered: false,
                last_vitals: HardwareVitals::default(),
                pinned: VeloConfig::load_pinned_apps(),
                apps: Vec::new(),
                icon_cache: HashMap::new(),
                last_refresh: Instant::now() - Duration::from_secs(5),
                d2d_ctx,
                swap_chain,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                glass_brush,
                rim_brush,
                hover_tile_brush,
                accent_brush,
                inactive_dot_brush,
                tooltip_bg_brush,
                text_brush,
                muted_brush,
                green_brush,
                amber_brush,
                danger_brush,
                vitals_card_brush,
                vitals_card_hover_brush,
                vitals_track_brush,
                tooltip_fmt,
                vitals_label_fmt,
                vitals_label_center_fmt,
                vitals_val_right_fmt,
                vitals_val_center_fmt,
            };
            dock.refresh_open_apps();
            Ok(dock)
        }
    }

    pub fn is_auto_hide(&self) -> bool {
        self.auto_hide
    }

    pub fn is_show_vitals(&self) -> bool {
        self.show_vitals
    }

    pub fn set_show_vitals(&mut self, enabled: bool) {
        self.show_vitals = enabled;
        if !enabled {
            self.vitals_rect = None;
            self.vitals_hovered = false;
        }
    }

    pub fn set_auto_hide(&mut self, enabled: bool) {
        self.auto_hide = enabled;
        self.hide_deadline = None;
        if !enabled {
            self.dock_revealed = true;
            self.last_presented_hidden = false;
        } else {
            self.dock_revealed = false;
        }
    }

    pub fn is_animating(&self) -> bool {
        let target = if !self.auto_hide || self.dock_revealed {
            1.0
        } else {
            0.0
        };
        (self.reveal_progress - target).abs() > 0.005
            || self.scales_moving
            || self.drag_pinned_idx.is_some()
    }

    pub fn handle_pending_click(&mut self) {
        if self.reveal_progress < 0.5 {
            DOCK_CLICK_PENDING.store(false, Ordering::SeqCst);
            DOCK_RCLICK_PENDING.store(false, Ordering::SeqCst);
            DOCK_DRAGGING.store(false, Ordering::SeqCst);
            DOCK_DRAG_ENDED.store(false, Ordering::SeqCst);
            self.drag_pinned_idx = None;
            return;
        }

        // 0. Live drag-to-reorder for pinned apps
        if DOCK_DRAGGING.load(Ordering::SeqCst) {
            if self.drag_pinned_idx.is_none() {
                let down_x = DOCK_DOWN_X.load(Ordering::SeqCst) as f32;
                if let Some(app) = self
                    .apps
                    .iter()
                    .find(|app| down_x >= app.slot_left && down_x <= app.slot_right)
                {
                    if app.is_pinned {
                        self.drag_pinned_idx = self.pinned.iter().position(|p| p.id == app.id);
                    }
                }
            }
            if let Some(cur_pin_idx) = self.drag_pinned_idx {
                let cur_x = DOCK_CUR_X.load(Ordering::SeqCst) as f32;
                let mut swapped = false;
                if cur_pin_idx > 0 {
                    let prev_id = &self.pinned[cur_pin_idx - 1].id;
                    if let Some(prev_app) =
                        self.apps.iter().find(|a| a.is_pinned && &a.id == prev_id)
                    {
                        let prev_center = (prev_app.slot_left + prev_app.slot_right) * 0.5;
                        if cur_x < prev_center {
                            self.pinned.swap(cur_pin_idx, cur_pin_idx - 1);
                            self.drag_pinned_idx = Some(cur_pin_idx - 1);
                            swapped = true;
                        }
                    }
                }
                if !swapped && cur_pin_idx + 1 < self.pinned.len() {
                    let next_id = &self.pinned[cur_pin_idx + 1].id;
                    if let Some(next_app) =
                        self.apps.iter().find(|a| a.is_pinned && &a.id == next_id)
                    {
                        let next_center = (next_app.slot_left + next_app.slot_right) * 0.5;
                        if cur_x > next_center {
                            self.pinned.swap(cur_pin_idx, cur_pin_idx + 1);
                            self.drag_pinned_idx = Some(cur_pin_idx + 1);
                            swapped = true;
                        }
                    }
                }
                if swapped {
                    self.refresh_open_apps();
                }
            }
        } else if DOCK_DRAG_ENDED.swap(false, Ordering::SeqCst) {
            if self.drag_pinned_idx.take().is_some() {
                VeloConfig::save_pinned_apps(&self.pinned);
                self.last_refresh = Instant::now();
            }
        } else if !DOCK_LBUTTON_DOWN.load(Ordering::SeqCst) && self.drag_pinned_idx.is_some() {
            self.drag_pinned_idx = None;
            VeloConfig::save_pinned_apps(&self.pinned);
        }

        // 1. Left-click: Vitals strip opens Argus, otherwise Focus/Minimize/Launch app
        if DOCK_CLICK_PENDING.swap(false, Ordering::SeqCst) {
            let click_x = DOCK_CLICK_X.load(Ordering::SeqCst) as f32;
            if self.show_vitals {
                if let Some(vr) = self.vitals_rect {
                    if click_x >= vr.left - 4.0 && click_x <= vr.right + 4.0 {
                        crate::argus_window::ArgusWindow::request_toggle();
                        return;
                    }
                }
            }
            let clicked = self
                .apps
                .iter()
                .find(|app| click_x >= app.slot_left && click_x <= app.slot_right)
                .cloned();

            if let Some(app) = clicked {
                if let Some(target) = app.hwnd {
                    unsafe {
                        if IsWindow(Some(target)).as_bool() {
                            if GetForegroundWindow() == target && !IsIconic(target).as_bool() {
                                let _ = ShowWindowAsync(target, SW_MINIMIZE);
                            } else {
                                if IsIconic(target).as_bool() {
                                    let mut wp = WINDOWPLACEMENT {
                                        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                                        ..Default::default()
                                    };
                                    let restore_cmd = if GetWindowPlacement(target, &mut wp).is_ok()
                                        && (wp.flags.0 & WPF_RESTORETOMAXIMIZED.0) != 0
                                    {
                                        SW_SHOWMAXIMIZED
                                    } else {
                                        SW_RESTORE
                                    };
                                    let _ = ShowWindow(target, restore_cmd);
                                    let _ = ShowWindowAsync(target, restore_cmd);
                                }
                                let _ = BringWindowToTop(target);
                                let _ = SetForegroundWindow(target);
                                SwitchToThisWindow(target.0, 1);
                            }
                        }
                    }
                } else if !app.target.is_empty() {
                    if app.target == crate::rustyfiles::PIN_TARGET {
                        crate::rustyfiles::launch();
                    } else {
                        let target_w = HSTRING::from(&app.target);
                        unsafe {
                            ShellExecuteW(
                                Some(HWND::default()),
                                w!("open"),
                                PCWSTR(target_w.as_ptr()),
                                PCWSTR::null(),
                                PCWSTR::null(),
                                SW_SHOWNORMAL,
                            );
                        }
                    }
                }
                self.last_refresh = Instant::now() - Duration::from_secs(2);
            }
        }

        // 2. Right-click: Vitals menu OR Pin / Unpin / Move / Close Window
        if DOCK_RCLICK_PENDING.swap(false, Ordering::SeqCst) {
            let click_x = DOCK_RCLICK_X.load(Ordering::SeqCst) as f32;
            if self.show_vitals {
                if let Some(vr) = self.vitals_rect {
                    if click_x >= vr.left - 4.0 && click_x <= vr.right + 4.0 {
                        unsafe {
                            if let Ok(menu) = CreatePopupMenu() {
                                const CMD_OPEN_ARGUS: usize = 201;
                                const CMD_HIDE_VITALS: usize = 202;
                                let _ = AppendMenuW(
                                    menu,
                                    MF_STRING,
                                    CMD_OPEN_ARGUS,
                                    w!("Open Argus System Monitor"),
                                );
                                let _ = AppendMenuW(
                                    menu,
                                    MF_STRING,
                                    CMD_HIDE_VITALS,
                                    w!("Hide Dock Vitals"),
                                );
                                let mut pt = POINT::default();
                                let _ = GetCursorPos(&mut pt);
                                let _ = SetForegroundWindow(self.hwnd);
                                let cmd = TrackPopupMenu(
                                    menu,
                                    TPM_RETURNCMD | TPM_NONOTIFY | TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                                    pt.x,
                                    pt.y,
                                    Some(0),
                                    self.hwnd,
                                    None,
                                )
                                .0 as usize;
                                let _ = DestroyMenu(menu);
                                match cmd {
                                    CMD_OPEN_ARGUS => {
                                        crate::argus_window::ArgusWindow::request_toggle()
                                    }
                                    CMD_HIDE_VITALS => {
                                        self.set_show_vitals(false);
                                        VeloConfig::save_dock_show_vitals(false);
                                    }
                                    _ => {}
                                }
                            }
                        }
                        return;
                    }
                }
            }
            let clicked = self
                .apps
                .iter()
                .find(|app| click_x >= app.slot_left && click_x <= app.slot_right)
                .cloned();

            if let Some(app) = clicked {
                unsafe {
                    if let Ok(menu) = CreatePopupMenu() {
                        const CMD_TOGGLE_PIN: usize = 101;
                        const CMD_CLOSE: usize = 102;
                        const CMD_MOVE_LEFT: usize = 103;
                        const CMD_MOVE_RIGHT: usize = 104;

                        let pin_idx = if app.is_pinned {
                            self.pinned.iter().position(|p| p.id == app.id)
                        } else {
                            None
                        };

                        if let Some(pidx) = pin_idx {
                            if pidx > 0 {
                                let _ = AppendMenuW(
                                    menu,
                                    MF_STRING,
                                    CMD_MOVE_LEFT,
                                    w!("Move Left \u{2190}"),
                                );
                            }
                            if pidx + 1 < self.pinned.len() {
                                let _ = AppendMenuW(
                                    menu,
                                    MF_STRING,
                                    CMD_MOVE_RIGHT,
                                    w!("Move Right \u{2192}"),
                                );
                            }
                        }
                        if !app.target.is_empty() {
                            let pin_label = if app.is_pinned {
                                w!("Unpin from Dock")
                            } else {
                                w!("Pin to Dock")
                            };
                            let _ = AppendMenuW(menu, MF_STRING, CMD_TOGGLE_PIN, pin_label);
                        }
                        if app.hwnd.is_some() {
                            let _ = AppendMenuW(menu, MF_STRING, CMD_CLOSE, w!("Close Window"));
                        }

                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let _ = SetForegroundWindow(self.hwnd);
                        let cmd = TrackPopupMenu(
                            menu,
                            TPM_RETURNCMD | TPM_NONOTIFY | TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                            pt.x,
                            pt.y,
                            Some(0),
                            self.hwnd,
                            None,
                        )
                        .0 as usize;
                        let _ = DestroyMenu(menu);

                        match cmd {
                            CMD_MOVE_LEFT => {
                                if let Some(pidx) = pin_idx {
                                    if pidx > 0 {
                                        self.pinned.swap(pidx, pidx - 1);
                                        VeloConfig::save_pinned_apps(&self.pinned);
                                        self.refresh_open_apps();
                                    }
                                }
                            }
                            CMD_MOVE_RIGHT => {
                                if let Some(pidx) = pin_idx {
                                    if pidx + 1 < self.pinned.len() {
                                        self.pinned.swap(pidx, pidx + 1);
                                        VeloConfig::save_pinned_apps(&self.pinned);
                                        self.refresh_open_apps();
                                    }
                                }
                            }
                            CMD_TOGGLE_PIN => {
                                if app.is_pinned {
                                    self.pinned.retain(|p| p.id != app.id);
                                } else {
                                    self.pinned.push(PinnedAppEntry {
                                        id: app.id.clone(),
                                        name: app.title.clone(),
                                        target: app.target.clone(),
                                    });
                                }
                                VeloConfig::save_pinned_apps(&self.pinned);
                                self.refresh_open_apps();
                            }
                            CMD_CLOSE => {
                                if let Some(h) = app.hwnd {
                                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                                    self.last_refresh = Instant::now() - Duration::from_secs(2);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    pub fn tick_and_render(
        &mut self,
        cursor: POINT,
        dt: f32,
        vitals: HardwareVitals,
    ) -> windows::core::Result<()> {
        self.last_vitals = vitals;
        if DOCK_RELOAD_PINNED.swap(false, Ordering::SeqCst) && self.drag_pinned_idx.is_none() {
            self.pinned = VeloConfig::load_pinned_apps();
            self.refresh_open_apps();
            self.last_refresh = Instant::now();
        }
        // Refresh open Windows applications every 600ms (paused while dragging a pinned slot)
        if self.drag_pinned_idx.is_none()
            && self.last_refresh.elapsed() >= Duration::from_millis(600)
        {
            self.refresh_open_apps();
            self.last_refresh = Instant::now();
        }
        if self.drag_pinned_idx.is_some() {
            self.dock_revealed = true;
            self.hide_deadline = Some(Instant::now() + Duration::from_millis(450));
        }

        let local_x = (cursor.x - self.win_x) as f32;
        let local_y = (cursor.y - self.win_y) as f32;

        let count = self.apps.len();
        let gap = 10.0;
        let pad_x = 16.0;
        let vitals_extra = if self.show_vitals {
            DOCK_VITALS_W + if count > 0 { DOCK_VITALS_GAP } else { 0.0 }
        } else {
            0.0
        };
        let base_pill_w = if count == 0 {
            if self.show_vitals {
                DOCK_VITALS_W + pad_x * 2.0 + 8.0
            } else {
                240.0
            }
        } else {
            (count as f32 * self.base_icon
                + (count.saturating_sub(1)) as f32 * gap
                + pad_x * 2.0
                + vitals_extra)
                .min(self.win_w as f32 - 24.0)
        };
        let pill_h = self.base_icon + 20.0;
        let pill_top = self.win_h as f32 - pill_h - 10.0;
        let pill_left_base = (self.win_w as f32 - base_pill_w) * 0.5;

        let trigger_half_w = (base_pill_w * 0.5).clamp(130.0, 260.0);
        let in_bottom_center_trigger = (cursor.x - self.screen_w / 2).abs() as f32
            <= trigger_half_w
            && cursor.y >= self.screen_h - 12;
        let in_revealed_zone = local_x >= pill_left_base - 24.0
            && local_x <= pill_left_base + base_pill_w + 24.0
            && local_y >= pill_top - 38.0
            && cursor.y <= self.screen_h;

        if self.auto_hide {
            if !self.dock_revealed {
                if in_bottom_center_trigger {
                    self.dock_revealed = true;
                    self.hide_deadline = None;
                }
            } else if in_revealed_zone || in_bottom_center_trigger {
                self.hide_deadline = None;
            } else {
                let now = Instant::now();
                match self.hide_deadline {
                    None => {
                        self.hide_deadline = Some(now + Duration::from_millis(220));
                    }
                    Some(deadline) if now >= deadline => {
                        self.dock_revealed = false;
                        self.hide_deadline = None;
                    }
                    _ => {}
                }
            }
        } else {
            self.dock_revealed = true;
            self.hide_deadline = None;
        }

        let reveal_target = if !self.auto_hide || self.dock_revealed {
            1.0
        } else {
            0.0
        };
        let reveal_lerp = (dt * 16.0).clamp(0.08, 1.0);
        self.reveal_progress += (reveal_target - self.reveal_progress) * reveal_lerp;
        if (reveal_target - self.reveal_progress).abs() < 0.004 {
            self.reveal_progress = reveal_target;
        }

        if self.reveal_progress <= 0.004 {
            self.set_click_through(true);
            self.hovered_idx = None;
            self.scales_moving = false;
            self.last_render_hash = 0;
            for app in &mut self.apps {
                app.current_scale = 1.0;
            }
            if !self.last_presented_hidden {
                unsafe {
                    self.d2d_ctx.BeginDraw();
                    self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }));
                    self.d2d_ctx.EndDraw(None, None)?;
                    self.swap_chain
                        .Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0))
                        .ok()?;
                }
                self.last_presented_hidden = true;
            }
            return Ok(());
        }
        self.last_presented_hidden = false;

        let slide_y = (1.0 - self.reveal_progress) * (pill_h + 28.0);
        let cursor_in_dock = self.reveal_progress > 0.7
            && local_x >= pill_left_base - 36.0
            && local_x <= pill_left_base + base_pill_w + 36.0
            && local_y >= pill_top - 24.0
            && local_y <= self.win_h as f32;

        self.set_click_through(!cursor_in_dock);

        let base_vr_left = pill_left_base + base_pill_w - pad_x - DOCK_VITALS_W;
        let over_vitals = self.show_vitals && cursor_in_dock && local_x >= base_vr_left - 8.0;
        let icons_active = cursor_in_dock && !over_vitals;

        // Update smooth cosine magnification per icon slot
        let radius = self.base_icon * 2.4;
        let lerp_t = (dt * 18.0).clamp(0.08, 1.0);
        let mut new_hover: Option<usize> = None;

        // First compute total magnified width so the glass capsule breathes around hovered icons
        let mut total_icons_w = 0.0f32;
        let mut scales_moving = false;
        for (idx, app) in self.apps.iter_mut().enumerate() {
            let approx_center =
                pill_left_base + pad_x + idx as f32 * (self.base_icon + gap) + self.base_icon * 0.5;
            let target_scale = if icons_active {
                dock_cosine_scale((local_x - approx_center).abs(), radius, self.max_scale)
            } else {
                1.0
            };
            let diff = target_scale - app.current_scale;
            if diff.abs() > 0.004 {
                app.current_scale += diff * lerp_t;
                scales_moving = true;
            } else {
                app.current_scale = target_scale;
            }
            total_icons_w += self.base_icon * app.current_scale;
        }
        self.scales_moving = scales_moving;
        if count > 1 {
            total_icons_w += (count - 1) as f32 * gap;
        }

        let pill_w = if count == 0 {
            if self.show_vitals {
                DOCK_VITALS_W + pad_x * 2.0 + 8.0
            } else {
                240.0
            }
        } else {
            (total_icons_w + pad_x * 2.0 + vitals_extra).min(self.win_w as f32 - 12.0)
        };
        let pill_left = (self.win_w as f32 - pill_w) * 0.5;
        let pill_bottom = pill_top + pill_h;

        let mut x_cursor = pill_left + pad_x;
        for (idx, app) in self.apps.iter_mut().enumerate() {
            let icon_w = self.base_icon * app.current_scale;
            app.slot_left = x_cursor;
            app.slot_right = x_cursor + icon_w;
            if cursor_in_dock && local_x >= app.slot_left - 4.0 && local_x <= app.slot_right + 4.0 {
                new_hover = Some(idx);
            }
            x_cursor += icon_w + gap;
        }
        if self.show_vitals {
            let vr = D2D_RECT_F {
                left: pill_left + pill_w - pad_x - DOCK_VITALS_W,
                top: pill_top + slide_y + 7.0,
                right: pill_left + pill_w - pad_x,
                bottom: pill_bottom + slide_y - 7.0,
            };
            self.vitals_rect = Some(vr);
            self.vitals_hovered = cursor_in_dock
                && local_x >= vr.left - 4.0
                && local_x <= vr.right + 4.0
                && local_y >= vr.top - 4.0
                && local_y <= vr.bottom + 4.0;
            if self.vitals_hovered {
                new_hover = None;
            }
        } else {
            self.vitals_rect = None;
            self.vitals_hovered = false;
        }
        self.hovered_idx = new_hover;

        let vitals_card_hover = if self.vitals_hovered {
            self.vitals_rect.and_then(|vr| {
                let c0 = vr.left;
                let c1 = c0 + 66.0 + 5.0;
                let c2 = c1 + 56.0 + 5.0;
                let c3 = c2 + 58.0 + 5.0;
                if local_x < c1 - 2.5 {
                    Some(0u8)
                } else if local_x < c2 - 2.5 {
                    Some(1u8)
                } else if local_x < c3 - 2.5 {
                    Some(2u8)
                } else {
                    Some(3u8)
                }
            })
        } else {
            None
        };

        let mut hasher = DefaultHasher::new();
        (self.reveal_progress * 1000.0)
            .round()
            .to_bits()
            .hash(&mut hasher);
        self.hovered_idx.hash(&mut hasher);
        self.vitals_hovered.hash(&mut hasher);
        vitals_card_hover.hash(&mut hasher);
        self.drag_pinned_idx.hash(&mut hasher);
        self.show_vitals.hash(&mut hasher);
        self.apps.len().hash(&mut hasher);
        for app in &self.apps {
            app.id.hash(&mut hasher);
            app.title.hash(&mut hasher);
            app.hwnd.is_some().hash(&mut hasher);
            app.is_foreground.hash(&mut hasher);
            app.is_pinned.hash(&mut hasher);
            ((app.current_scale * 200.0).round() as i32).hash(&mut hasher);
            self.icon_cache.contains_key(&app.id).hash(&mut hasher);
        }
        if self.show_vitals {
            (self.last_vitals.cpu_temp_c.round() as i32).hash(&mut hasher);
            (self.last_vitals.gpu_temp_c.round() as i32).hash(&mut hasher);
            (self.last_vitals.cpu_load_percent.round() as i32).hash(&mut hasher);
            self.last_vitals.ram_load_percent.hash(&mut hasher);
            ((self.last_vitals.disk_read_mb_s * 10.0).round() as i32).hash(&mut hasher);
            ((self.last_vitals.disk_write_mb_s * 10.0).round() as i32).hash(&mut hasher);
            ((self.last_vitals.net_down_mbps * 10.0).round() as i32).hash(&mut hasher);
            ((self.last_vitals.net_up_mbps * 10.0).round() as i32).hash(&mut hasher);
        }
        let frame_hash = hasher.finish();
        if frame_hash == self.last_render_hash {
            return Ok(());
        }
        self.last_render_hash = frame_hash;

        unsafe {
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            // 1. Glass Dock Capsule
            let capsule = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: pill_left,
                    top: pill_top + slide_y,
                    right: pill_left + pill_w,
                    bottom: pill_bottom + slide_y,
                },
                radiusX: 20.0,
                radiusY: 20.0,
            };
            self.d2d_ctx
                .FillRoundedRectangle(&capsule, &self.glass_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&capsule, &self.rim_brush, 1.0, None);

            if self.apps.is_empty() && !self.show_vitals {
                let empty_msg: Vec<u16> = "VeloNotch Dock · Open any app".encode_utf16().collect();
                let rect = D2D_RECT_F {
                    left: pill_left,
                    top: pill_top + slide_y,
                    right: pill_left + pill_w,
                    bottom: pill_bottom + slide_y,
                };
                self.d2d_ctx.DrawText(
                    &empty_msg,
                    &self.tooltip_fmt,
                    &rect,
                    &self.text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            } else {
                // 2. Render each pinned or running app's real icon + running indicator dot
                for (idx, app) in self.apps.iter().enumerate() {
                    let size = app.slot_right - app.slot_left;
                    let lift = (app.current_scale - 1.0) * 18.0;
                    let icon_bottom = pill_bottom + slide_y - 12.0 - lift;
                    let icon_top = icon_bottom - size;
                    let dst = D2D_RECT_F {
                        left: app.slot_left,
                        top: icon_top,
                        right: app.slot_right,
                        bottom: icon_bottom,
                    };

                    let is_dragged = self
                        .drag_pinned_idx
                        .and_then(|pi| self.pinned.get(pi))
                        .map(|p| app.is_pinned && p.id == app.id)
                        .unwrap_or(false);

                    if self.hovered_idx == Some(idx) || app.is_foreground || is_dragged {
                        let tile = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: dst.left - 3.0,
                                top: dst.top - 3.0,
                                right: dst.right + 3.0,
                                bottom: dst.bottom + 3.0,
                            },
                            radiusX: 11.0,
                            radiusY: 11.0,
                        };
                        self.d2d_ctx
                            .FillRoundedRectangle(&tile, &self.hover_tile_brush);
                        if is_dragged {
                            self.d2d_ctx
                                .DrawRoundedRectangle(&tile, &self.accent_brush, 1.8, None);
                        }
                    }

                    if let Some(cached) = self.icon_cache.get(&app.id) {
                        self.d2d_ctx.DrawBitmap(
                            &cached.bmp,
                            Some(&dst),
                            1.0,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            None,
                            None,
                        );
                    } else {
                        let badge = D2D1_ROUNDED_RECT {
                            rect: dst,
                            radiusX: 10.0,
                            radiusY: 10.0,
                        };
                        self.d2d_ctx
                            .FillRoundedRectangle(&badge, &self.hover_tile_brush);
                        self.d2d_ctx
                            .DrawRoundedRectangle(&badge, &self.rim_brush, 1.0, None);
                        let ch = app
                            .title
                            .chars()
                            .find(|c| c.is_alphanumeric())
                            .unwrap_or('A')
                            .to_uppercase()
                            .to_string();
                        let ch_w: Vec<u16> = ch.encode_utf16().collect();
                        self.d2d_ctx.DrawText(
                            &ch_w,
                            &self.tooltip_fmt,
                            &dst,
                            &self.text_brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }

                    // Active app dot under icon (only shown when running)
                    if app.hwnd.is_some() {
                        let center_x = (app.slot_left + app.slot_right) * 0.5;
                        let dot_half_w = if app.is_foreground { 7.0 } else { 2.5 };
                        let dot = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: center_x - dot_half_w,
                                top: pill_bottom + slide_y - 7.0,
                                right: center_x + dot_half_w,
                                bottom: pill_bottom + slide_y - 3.5,
                            },
                            radiusX: 2.0,
                            radiusY: 2.0,
                        };
                        let dot_brush = if app.is_foreground {
                            &self.accent_brush
                        } else {
                            &self.inactive_dot_brush
                        };
                        self.d2d_ctx.FillRoundedRectangle(&dot, dot_brush);
                    }
                }

                // 3. Hover Tooltip Pill above the hovered app icon
                if self.drag_pinned_idx.is_none() {
                    if let Some(idx) = self.hovered_idx {
                        if let Some(app) = self.apps.get(idx) {
                            let label: String = app.title.chars().take(28).collect();
                            let center_x = (app.slot_left + app.slot_right) * 0.5;
                            let tip_w = (label.len() as f32 * 7.2 + 24.0).clamp(84.0, 230.0);
                            let tip_left = (center_x - tip_w * 0.5)
                                .clamp(8.0, self.win_w as f32 - tip_w - 8.0);
                            let tip_top = 4.0 + slide_y;
                            let tip_bottom = 28.0 + slide_y;
                            let tip_box = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: tip_left,
                                    top: tip_top,
                                    right: tip_left + tip_w,
                                    bottom: tip_bottom,
                                },
                                radiusX: 8.0,
                                radiusY: 8.0,
                            };
                            self.d2d_ctx
                                .FillRoundedRectangle(&tip_box, &self.tooltip_bg_brush);
                            self.d2d_ctx
                                .DrawRoundedRectangle(&tip_box, &self.rim_brush, 1.0, None);

                            let wide: Vec<u16> = label.encode_utf16().collect();
                            self.d2d_ctx.DrawText(
                                &wide,
                                &self.tooltip_fmt,
                                &tip_box.rect,
                                &self.text_brush,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }
                }
            }

            // 4. Simplified System Vitals 4-Card Micro Strip pinned to the right edge of the Dock
            if self.show_vitals {
                if let Some(vr) = self.vitals_rect {
                    if !self.apps.is_empty() {
                        let sep_x = vr.left - DOCK_VITALS_GAP * 0.5;
                        self.d2d_ctx.DrawLine(
                            D2D_POINT_2F {
                                X: sep_x,
                                Y: vr.top + 8.0,
                            },
                            D2D_POINT_2F {
                                X: sep_x,
                                Y: vr.bottom - 8.0,
                            },
                            &self.rim_brush,
                            1.0,
                            None,
                        );
                    }

                    let v = self.last_vitals;
                    let card_top = pill_bottom + slide_y - 12.0 - self.base_icon;
                    let card_bot = pill_bottom + slide_y - 12.0;
                    let card_gap = 5.0;

                    let cpu_brush = if v.cpu_temp_c >= 82.0 {
                        &self.danger_brush
                    } else if v.cpu_temp_c >= 70.0 {
                        &self.amber_brush
                    } else {
                        &self.accent_brush
                    };
                    let gpu_brush = if v.gpu_temp_c >= 82.0 {
                        &self.danger_brush
                    } else if v.gpu_temp_c >= 70.0 {
                        &self.amber_brush
                    } else {
                        &self.accent_brush
                    };
                    let ram_brush = if v.ram_load_percent >= 85 {
                        &self.danger_brush
                    } else if v.ram_load_percent >= 70 {
                        &self.amber_brush
                    } else {
                        &self.green_brush
                    };
                    let io_mbs = v.disk_read_mb_s + v.disk_write_mb_s;
                    let io_brush = if io_mbs >= 25.0 {
                        &self.amber_brush
                    } else if io_mbs >= 0.5 {
                        &self.text_brush
                    } else {
                        &self.muted_brush
                    };
                    let down_brush = if v.net_down_mbps >= 0.2 {
                        &self.green_brush
                    } else {
                        &self.muted_brush
                    };
                    let up_brush = if v.net_up_mbps >= 0.2 {
                        &self.accent_brush
                    } else {
                        &self.muted_brush
                    };

                    let draw_card_shell = |cr: D2D_RECT_F| {
                        let hov = self.vitals_hovered
                            && local_x >= cr.left
                            && local_x <= cr.right
                            && local_y >= cr.top
                            && local_y <= cr.bottom;
                        let rr = D2D1_ROUNDED_RECT {
                            rect: cr,
                            radiusX: 10.0,
                            radiusY: 10.0,
                        };
                        self.d2d_ctx.FillRoundedRectangle(
                            &rr,
                            if hov {
                                &self.vitals_card_hover_brush
                            } else {
                                &self.vitals_card_brush
                            },
                        );
                        self.d2d_ctx.DrawRoundedRectangle(
                            &rr,
                            if hov {
                                &self.accent_brush
                            } else {
                                &self.rim_brush
                            },
                            if hov { 1.0 } else { 0.8 },
                            None,
                        );
                    };

                    // Card 1: CPU / GPU Temps (66px)
                    let c1 = D2D_RECT_F {
                        left: vr.left,
                        top: card_top,
                        right: vr.left + 66.0,
                        bottom: card_bot,
                    };
                    draw_card_shell(c1);
                    let c1_mid = (card_top + card_bot) * 0.5;
                    let lbl_cpu: Vec<u16> = "CPU".encode_utf16().collect();
                    let val_cpu: Vec<u16> =
                        format!("{:.0}°", v.cpu_temp_c).encode_utf16().collect();
                    let lbl_gpu: Vec<u16> = "GPU".encode_utf16().collect();
                    let val_gpu: Vec<u16> =
                        format!("{:.0}°", v.gpu_temp_c).encode_utf16().collect();
                    self.d2d_ctx.DrawText(
                        &lbl_cpu,
                        &self.vitals_label_fmt,
                        &D2D_RECT_F {
                            left: c1.left + 7.0,
                            top: card_top + 4.0,
                            right: c1.left + 32.0,
                            bottom: c1_mid,
                        },
                        &self.muted_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    self.d2d_ctx.DrawText(
                        &val_cpu,
                        &self.vitals_val_right_fmt,
                        &D2D_RECT_F {
                            left: c1.left + 28.0,
                            top: card_top + 4.0,
                            right: c1.right - 7.0,
                            bottom: c1_mid,
                        },
                        cpu_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    self.d2d_ctx.DrawText(
                        &lbl_gpu,
                        &self.vitals_label_fmt,
                        &D2D_RECT_F {
                            left: c1.left + 7.0,
                            top: c1_mid,
                            right: c1.left + 32.0,
                            bottom: card_bot - 4.0,
                        },
                        &self.muted_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    self.d2d_ctx.DrawText(
                        &val_gpu,
                        &self.vitals_val_right_fmt,
                        &D2D_RECT_F {
                            left: c1.left + 28.0,
                            top: c1_mid,
                            right: c1.right - 7.0,
                            bottom: card_bot - 4.0,
                        },
                        gpu_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );

                    // Card 2: RAM % + Mini Progress Bar (56px)
                    let c2 = D2D_RECT_F {
                        left: c1.right + card_gap,
                        top: card_top,
                        right: c1.right + card_gap + 56.0,
                        bottom: card_bot,
                    };
                    draw_card_shell(c2);
                    let lbl_ram: Vec<u16> = "RAM".encode_utf16().collect();
                    let val_ram: Vec<u16> =
                        format!("{}%", v.ram_load_percent).encode_utf16().collect();
                    self.d2d_ctx.DrawText(
                        &lbl_ram,
                        &self.vitals_label_center_fmt,
                        &D2D_RECT_F {
                            left: c2.left,
                            top: card_top + 4.0,
                            right: c2.right,
                            bottom: card_top + 17.0,
                        },
                        &self.muted_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    self.d2d_ctx.DrawText(
                        &val_ram,
                        &self.vitals_val_center_fmt,
                        &D2D_RECT_F {
                            left: c2.left,
                            top: card_top + 15.0,
                            right: c2.right,
                            bottom: card_bot - 10.0,
                        },
                        ram_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    let track_r = D2D_RECT_F {
                        left: c2.left + 8.0,
                        top: card_bot - 8.5,
                        right: c2.right - 8.0,
                        bottom: card_bot - 4.5,
                    };
                    self.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: track_r,
                            radiusX: 2.0,
                            radiusY: 2.0,
                        },
                        &self.vitals_track_brush,
                    );
                    let ram_frac = (v.ram_load_percent as f32 / 100.0).clamp(0.05, 1.0);
                    let fill_r = D2D_RECT_F {
                        left: track_r.left,
                        top: track_r.top,
                        right: track_r.left + (track_r.right - track_r.left) * ram_frac,
                        bottom: track_r.bottom,
                    };
                    self.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: fill_r,
                            radiusX: 2.0,
                            radiusY: 2.0,
                        },
                        ram_brush,
                    );

                    // Card 3: Disk I/O MB/s (58px)
                    let c3 = D2D_RECT_F {
                        left: c2.right + card_gap,
                        top: card_top,
                        right: c2.right + card_gap + 58.0,
                        bottom: card_bot,
                    };
                    draw_card_shell(c3);
                    let lbl_disk: Vec<u16> = "DISK".encode_utf16().collect();
                    let val_disk: Vec<u16> = if io_mbs >= 100.0 {
                        format!("{:.0}", io_mbs)
                    } else {
                        format!("{:.1}", io_mbs)
                    }
                    .encode_utf16()
                    .collect();
                    let unit_disk: Vec<u16> = "MB/s".encode_utf16().collect();
                    self.d2d_ctx.DrawText(
                        &lbl_disk,
                        &self.vitals_label_center_fmt,
                        &D2D_RECT_F {
                            left: c3.left,
                            top: card_top + 4.0,
                            right: c3.right,
                            bottom: card_top + 17.0,
                        },
                        &self.muted_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    self.d2d_ctx.DrawText(
                        &val_disk,
                        &self.vitals_val_center_fmt,
                        &D2D_RECT_F {
                            left: c3.left,
                            top: card_top + 15.0,
                            right: c3.right,
                            bottom: card_bot - 12.0,
                        },
                        io_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    self.d2d_ctx.DrawText(
                        &unit_disk,
                        &self.vitals_label_center_fmt,
                        &D2D_RECT_F {
                            left: c3.left,
                            top: card_bot - 14.0,
                            right: c3.right,
                            bottom: card_bot - 3.0,
                        },
                        &self.muted_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );

                    // Card 4: Network ↓ / ↑ Mbps (61px)
                    let c4 = D2D_RECT_F {
                        left: c3.right + card_gap,
                        top: card_top,
                        right: vr.right,
                        bottom: card_bot,
                    };
                    draw_card_shell(c4);
                    let lbl_dn: Vec<u16> = "↓".encode_utf16().collect();
                    let val_dn: Vec<u16> =
                        format!("{:.1}M", v.net_down_mbps).encode_utf16().collect();
                    let lbl_up: Vec<u16> = "↑".encode_utf16().collect();
                    let val_up: Vec<u16> =
                        format!("{:.1}M", v.net_up_mbps).encode_utf16().collect();
                    self.d2d_ctx.DrawText(
                        &lbl_dn,
                        &self.vitals_label_fmt,
                        &D2D_RECT_F {
                            left: c4.left + 6.0,
                            top: card_top + 4.0,
                            right: c4.left + 18.0,
                            bottom: c1_mid,
                        },
                        &self.green_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    self.d2d_ctx.DrawText(
                        &val_dn,
                        &self.vitals_val_right_fmt,
                        &D2D_RECT_F {
                            left: c4.left + 16.0,
                            top: card_top + 4.0,
                            right: c4.right - 6.0,
                            bottom: c1_mid,
                        },
                        down_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    self.d2d_ctx.DrawText(
                        &lbl_up,
                        &self.vitals_label_fmt,
                        &D2D_RECT_F {
                            left: c4.left + 6.0,
                            top: c1_mid,
                            right: c4.left + 18.0,
                            bottom: card_bot - 4.0,
                        },
                        &self.accent_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    self.d2d_ctx.DrawText(
                        &val_up,
                        &self.vitals_val_right_fmt,
                        &D2D_RECT_F {
                            left: c4.left + 16.0,
                            top: c1_mid,
                            right: c4.right - 6.0,
                            bottom: card_bot - 4.0,
                        },
                        up_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );

                    if self.vitals_hovered && self.drag_pinned_idx.is_none() {
                        let tip_text = format!(
                            "CPU {:.0}°C ({:.0}%) · GPU {:.0}°C · RAM {:.1}/{:.0}G · R {:.1}/W {:.1} MB/s · ↓{:.1} ↑{:.1} Mbps · Click: Argus",
                            v.cpu_temp_c,
                            v.cpu_load_percent,
                            v.gpu_temp_c,
                            v.ram_used_gb,
                            v.ram_total_gb,
                            v.disk_read_mb_s,
                            v.disk_write_mb_s,
                            v.net_down_mbps,
                            v.net_up_mbps,
                        );
                        let cx = (vr.left + vr.right) * 0.5;
                        let tip_w = 500.0_f32.min(self.win_w as f32 - 16.0);
                        let tip_left =
                            (cx - tip_w * 0.5).clamp(8.0, self.win_w as f32 - tip_w - 8.0);
                        let tip_box = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: tip_left,
                                top: 4.0 + slide_y,
                                right: tip_left + tip_w,
                                bottom: 28.0 + slide_y,
                            },
                            radiusX: 8.0,
                            radiusY: 8.0,
                        };
                        self.d2d_ctx
                            .FillRoundedRectangle(&tip_box, &self.tooltip_bg_brush);
                        self.d2d_ctx
                            .DrawRoundedRectangle(&tip_box, &self.rim_brush, 1.0, None);
                        let wide: Vec<u16> = tip_text.encode_utf16().collect();
                        self.d2d_ctx.DrawText(
                            &wide,
                            &self.tooltip_fmt,
                            &tip_box.rect,
                            &self.text_brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
            }

            self.d2d_ctx.EndDraw(None, None)?;
            self.swap_chain
                .Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0))
                .ok()?;
        }

        Ok(())
    }

    fn set_click_through(&mut self, click_through: bool) {
        if self.click_through == click_through {
            return;
        }
        self.click_through = click_through;
        unsafe {
            let mask = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as i32;
            let cur = GetWindowLongW(self.hwnd, GWL_EXSTYLE);
            let next = if click_through {
                cur | mask
            } else {
                cur & !mask
            };
            let _ = SetWindowLongW(self.hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND::default()),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    fn refresh_open_apps(&mut self) {
        let fg = unsafe { GetForegroundWindow() };
        let mut discovered: Vec<(HWND, String)> = Vec::with_capacity(16);
        unsafe {
            let ptr = &mut discovered as *mut Vec<(HWND, String)> as isize;
            let _ = EnumWindows(Some(enum_open_windows_proc), LPARAM(ptr));
        }

        // Preserve smooth magnification scales separately by pinned ID and per-HWND
        // so multi-window apps (e.g. Edge) don't overwrite a hovered slot's scale on refresh.
        let prev_scales_by_hwnd: HashMap<isize, f32> = self
            .apps
            .iter()
            .filter_map(|a| a.hwnd.map(|h| (h.0 as isize, a.current_scale)))
            .collect();
        let prev_scales_by_pin_id: HashMap<String, f32> = self
            .apps
            .iter()
            .filter(|a| a.is_pinned)
            .map(|a| (a.id.clone(), a.current_scale))
            .collect();

        let mut next_apps: Vec<OpenApp> = Vec::with_capacity(self.pinned.len() + discovered.len());

        // 1. Seed with pinned apps first
        for pin in &self.pinned {
            next_apps.push(OpenApp {
                id: pin.id.clone(),
                hwnd: None,
                target: pin.target.clone(),
                title: pin.name.clone(),
                is_pinned: true,
                is_foreground: false,
                current_scale: prev_scales_by_pin_id.get(&pin.id).copied().unwrap_or(1.0),
                slot_left: 0.0,
                slot_right: 0.0,
            });
        }

        // 2. Merge open windows into pinned slots or append as unpinned running apps
        for (hwnd, title) in discovered.into_iter().take(16) {
            let (id, target) = unsafe { resolve_app_identity(hwnd) };
            let is_fg = hwnd == fg;
            let hwnd_scale = prev_scales_by_hwnd.get(&(hwnd.0 as isize)).copied();

            if let Some(slot) = next_apps
                .iter_mut()
                .find(|a| a.is_pinned && a.id == id && a.hwnd.is_none())
            {
                slot.hwnd = Some(hwnd);
                slot.is_foreground = is_fg;
                slot.title = title;
                if let Some(sc) = hwnd_scale {
                    slot.current_scale = sc;
                }
            } else {
                next_apps.push(OpenApp {
                    id: id.clone(),
                    hwnd: Some(hwnd),
                    target,
                    title,
                    is_pinned: false,
                    is_foreground: is_fg,
                    current_scale: hwnd_scale.unwrap_or(1.0),
                    slot_left: 0.0,
                    slot_right: 0.0,
                });
            }
        }

        // 3. Load/cache HD icons for both running and closed-pinned slots
        for app in &next_apps {
            let should_load = match self.icon_cache.get(&app.id) {
                None => true,
                Some(cached) => cached.is_fallback && cached.retries < 6,
            };
            if should_load {
                let prev_retries = self.icon_cache.get(&app.id).map(|c| c.retries).unwrap_or(0);
                let loaded = if let Some(hwnd) = app.hwnd {
                    unsafe { load_hd_window_bitmap(&self.d2d_ctx, hwnd, &app.title) }
                } else {
                    unsafe { load_pinned_target_bitmap(&self.d2d_ctx, &app.target) }
                };
                if let Some((bmp, is_fallback)) = loaded {
                    self.icon_cache.insert(
                        app.id.clone(),
                        CachedIcon {
                            bmp,
                            is_fallback,
                            retries: prev_retries.saturating_add(1),
                        },
                    );
                }
            }
        }

        // 4. Evict icons for closed unpinned windows so GPU VRAM stays tiny
        let active_keys: Vec<String> = next_apps.iter().map(|a| a.id.clone()).collect();
        self.icon_cache.retain(|k, _| active_keys.contains(k));
        self.apps = next_apps;
    }
}

unsafe extern "system" fn dock_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if msg == WM_LBUTTONDOWN {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            DOCK_DOWN_X.store(x, Ordering::SeqCst);
            DOCK_CUR_X.store(x, Ordering::SeqCst);
            DOCK_DRAGGING.store(false, Ordering::SeqCst);
            DOCK_LBUTTON_DOWN.store(true, Ordering::SeqCst);
            SetCapture(hwnd);
            return LRESULT(0);
        }
        if msg == WM_MOUSEMOVE {
            if DOCK_LBUTTON_DOWN.load(Ordering::SeqCst) {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                DOCK_CUR_X.store(x, Ordering::SeqCst);
                if (x - DOCK_DOWN_X.load(Ordering::SeqCst)).abs() >= 8 {
                    DOCK_DRAGGING.store(true, Ordering::SeqCst);
                }
                return LRESULT(0);
            }
        }
        if msg == WM_LBUTTONUP {
            if DOCK_LBUTTON_DOWN.swap(false, Ordering::SeqCst) {
                let _ = ReleaseCapture();
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                DOCK_CUR_X.store(x, Ordering::SeqCst);
                if DOCK_DRAGGING.swap(false, Ordering::SeqCst) {
                    DOCK_DRAG_ENDED.store(true, Ordering::SeqCst);
                } else {
                    DOCK_CLICK_X.store(x, Ordering::SeqCst);
                    DOCK_CLICK_PENDING.store(true, Ordering::SeqCst);
                }
                return LRESULT(0);
            }
        }
        if msg == WM_CAPTURECHANGED {
            if DOCK_LBUTTON_DOWN.swap(false, Ordering::SeqCst)
                && DOCK_DRAGGING.swap(false, Ordering::SeqCst)
            {
                DOCK_DRAG_ENDED.store(true, Ordering::SeqCst);
            }
            return LRESULT(0);
        }
        if msg == WM_RBUTTONUP {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            DOCK_RCLICK_X.store(x, Ordering::SeqCst);
            DOCK_RCLICK_PENDING.store(true, Ordering::SeqCst);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

unsafe extern "system" fn enum_open_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }

        // Skip owned dialogs & tool windows (unless explicitly flagged WS_EX_APPWINDOW)
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let is_tool = (ex_style & (WS_EX_TOOLWINDOW.0 as i32)) != 0;
        let is_app = (ex_style & (WS_EX_APPWINDOW.0 as i32)) != 0;
        if is_tool && !is_app {
            return BOOL(1);
        }
        let has_owner = GetWindow(hwnd, GW_OWNER)
            .map(|o| !o.0.is_null())
            .unwrap_or(false);
        if has_owner && !is_app {
            return BOOL(1);
        }

        // Skip cloaked Windows 11 UWP apps & windows on other Virtual Desktops
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return BOOL(1);
        }

        let mut title_buf = [0u16; 128];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        if title_len <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&title_buf[..title_len as usize]);

        let mut class_buf = [0u16; 96];
        let class_len = GetClassNameW(hwnd, &mut class_buf);
        if class_len > 0 {
            let cls = String::from_utf16_lossy(&class_buf[..class_len as usize]);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Windows.UI.Core.CoreWindow"
                    | "VeloNotchHostClass"
                    | "VeloDockHostClass"
                    | "VeloNotchLyricsOverlayClass"
                    | "VeloNotchWidgetCardClass"
                    | "VeloNotchWallpaperClass"
                    | "VeloNotchSpotlightClass"
                    | "VeloNotchExitButtonClass"
                    | "VeloNotchToastClass"
                    | "VeloNotchSettingsClass"
            ) {
                return BOOL(1);
            }
        }

        let list = &mut *(lparam.0 as *mut Vec<(HWND, String)>);
        list.push((hwnd, title));
        BOOL(1)
    }
}

unsafe fn resolve_app_identity(hwnd: HWND) -> (String, String) {
    unsafe {
        let (real_pid, _) = resolve_real_window_pid(hwnd);
        if let Some(aumid) = query_pid_aumid(real_pid) {
            if !aumid.to_ascii_lowercase().contains("applicationframehost") {
                return (
                    format!("aumid:{}", aumid.to_ascii_lowercase()),
                    format!("shell:AppsFolder\\{}", aumid),
                );
            }
        }
        if let Some(exe_w) = query_pid_exe_path(real_pid) {
            let exe = String::from_utf16_lossy(&exe_w[..exe_w.len().saturating_sub(1)]);
            if !exe
                .to_ascii_lowercase()
                .ends_with("applicationframehost.exe")
            {
                if std::path::Path::new(&exe)
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("RustyFiles.exe"))
                {
                    return (crate::rustyfiles::PIN_ID.to_string(), exe);
                }
                return (exe.to_ascii_lowercase(), exe);
            }
        }
        (format!("hwnd:{}", hwnd.0 as isize), String::new())
    }
}

unsafe fn load_pinned_target_bitmap(
    d2d_ctx: &ID2D1DeviceContext,
    target: &str,
) -> Option<(ID2D1Bitmap1, bool)> {
    unsafe {
        let resolved_target = if target == crate::rustyfiles::PIN_TARGET {
            if let Some(shortcut) = crate::rustyfiles::start_menu_shortcut() {
                let shortcut_path = shortcut.to_string_lossy();
                if let Some(bitmap) = load_shell_item_bitmap(d2d_ctx, &shortcut_path) {
                    return Some((bitmap, false));
                }
                shortcut_path.into_owned()
            } else {
                String::new()
            }
        } else {
            target.to_string()
        };
        if let Some(aumid) = resolved_target.strip_prefix("shell:AppsFolder\\") {
            if let Some(bmp) = load_uwp_aumid_bitmap(d2d_ctx, aumid) {
                return Some((bmp, false));
            }
        } else if !resolved_target.is_empty() {
            let wide: Vec<u16> = resolved_target
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut raw_hicon: *mut c_void = std::ptr::null_mut();
            let mut icon_id: u32 = 0;
            let extracted = PrivateExtractIconsW(
                wide.as_ptr(),
                0,
                128,
                128,
                &mut raw_hicon,
                &mut icon_id,
                1,
                0,
            );
            if extracted > 0 && !raw_hicon.is_null() {
                let bmp = hicon_to_d2d_bitmap(d2d_ctx, HICON(raw_hicon));
                DestroyIcon(raw_hicon);
                if let Some(b) = bmp {
                    return Some((b, false));
                }
            }
        }
        let default_icon =
            LoadIconW(Some(HINSTANCE::default()), IDI_APPLICATION).unwrap_or_default();
        hicon_to_d2d_bitmap(d2d_ctx, default_icon).map(|b| (b, true))
    }
}

unsafe fn query_pid_exe_path(pid: u32) -> Option<Vec<u16>> {
    unsafe {
        if pid == 0 {
            return None;
        }
        let hproc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if hproc.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(hproc, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(hproc);
        if ok == 0 || len == 0 {
            return None;
        }
        buf.truncate(len as usize);
        buf.push(0);
        Some(buf)
    }
}

unsafe fn query_pid_aumid(pid: u32) -> Option<String> {
    unsafe {
        if pid == 0 {
            return None;
        }
        let hproc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if hproc.is_null() {
            return None;
        }
        let mut len: u32 = 260;
        let mut buf = vec![0u16; len as usize];
        let rc = GetApplicationUserModelId(hproc, &mut len, buf.as_mut_ptr());
        CloseHandle(hproc);
        if rc != 0 || len <= 1 {
            return None;
        }
        let actual = (len as usize).saturating_sub(1).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..actual]);
        if s.is_empty() { None } else { Some(s) }
    }
}

unsafe extern "system" fn find_hosted_pid_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    unsafe {
        let state = &mut *(lparam.0 as *mut (u32, u32));
        let (host_pid, found_pid) = *state;
        let mut child_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut child_pid));
        if child_pid != 0 && child_pid != host_pid && found_pid == 0 {
            state.1 = child_pid;
            return BOOL(0);
        }
        BOOL(1)
    }
}

unsafe fn resolve_real_window_pid(hwnd: HWND) -> (u32, bool) {
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if let Some(path) = query_pid_exe_path(pid) {
            let lower =
                String::from_utf16_lossy(&path[..path.len().saturating_sub(1)]).to_lowercase();
            if lower.ends_with("applicationframehost.exe") {
                let mut state = (pid, 0u32);
                let _ = EnumChildWindows(
                    Some(hwnd),
                    Some(find_hosted_pid_proc),
                    LPARAM(&mut state as *mut (u32, u32) as isize),
                );
                if state.1 != 0 {
                    return (state.1, true);
                }
                return (pid, true);
            }
        }
        (pid, false)
    }
}

unsafe fn load_uwp_aumid_bitmap(d2d_ctx: &ID2D1DeviceContext, aumid: &str) -> Option<ID2D1Bitmap1> {
    unsafe { load_shell_item_bitmap(d2d_ctx, &format!("shell:AppsFolder\\{}", aumid)) }
}

unsafe fn load_shell_item_bitmap(
    d2d_ctx: &ID2D1DeviceContext,
    parsing_name: &str,
) -> Option<ID2D1Bitmap1> {
    unsafe {
        let parsing = HSTRING::from(parsing_name);
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(parsing.as_ptr()), None).ok()?;
        let size = SIZE { cx: 128, cy: 128 };
        let hbm = factory
            .GetImage(size, SIIGBF_BIGGERSIZEOK)
            .or_else(|_| factory.GetImage(size, SIIGBF_RESIZETOFIT))
            .ok()?;
        let bmp = hbitmap_to_d2d_bitmap(d2d_ctx, hbm);
        let _ = DeleteObject(HGDIOBJ(hbm.0));
        bmp
    }
}

unsafe fn hbitmap_to_d2d_bitmap(
    d2d_ctx: &ID2D1DeviceContext,
    hbm: HBITMAP,
) -> Option<ID2D1Bitmap1> {
    unsafe {
        if hbm.0.is_null() {
            return None;
        }
        let mut bm = GdiBitmapHeader::default();
        if GetObjectW(
            hbm.0,
            std::mem::size_of::<GdiBitmapHeader>() as i32,
            &mut bm as *mut _ as *mut c_void,
        ) <= 0
        {
            return None;
        }
        let w = bm.bm_width.abs();
        let h = bm.bm_height.abs();
        if !(16..=512).contains(&w) || !(16..=512).contains(&h) {
            return None;
        }
        let mem_dc = CreateCompatibleDC(Some(HDC::default()));
        if mem_dc.0.is_null() {
            return None;
        }
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let lines = GetDIBits(
            mem_dc.0,
            hbm.0,
            0,
            h as u32,
            pixels.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS.0,
        );
        let _ = DeleteDC(mem_dc);
        if lines <= 0 {
            return None;
        }

        let has_alpha = pixels.chunks_exact(4).any(|p| p[3] > 8);
        let has_color = pixels
            .chunks_exact(4)
            .any(|p| p[0] != 0 || p[1] != 0 || p[2] != 0);
        if !has_alpha && !has_color {
            return None;
        }
        if !has_alpha {
            for px in pixels.chunks_exact_mut(4) {
                px[3] = 255;
            }
        } else {
            let needs_premul = pixels
                .chunks_exact(4)
                .any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3]);
            if needs_premul {
                for px in pixels.chunks_exact_mut(4) {
                    let a = px[3] as u16;
                    px[0] = ((px[0] as u16 * a + 127) / 255) as u8;
                    px[1] = ((px[1] as u16 * a + 127) / 255) as u8;
                    px[2] = ((px[2] as u16 * a + 127) / 255) as u8;
                }
            } else {
                for px in pixels.chunks_exact_mut(4) {
                    if px[3] == 0 {
                        px[0] = 0;
                        px[1] = 0;
                        px[2] = 0;
                    }
                }
            }
        }

        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        d2d_ctx
            .CreateBitmap(
                D2D_SIZE_U {
                    width: w as u32,
                    height: h as u32,
                },
                Some(pixels.as_ptr() as *const c_void),
                (w * 4) as u32,
                &props,
            )
            .ok()
    }
}

/// Extracts a genuine 128x128 HD icon from UWP/MSIX AppsFolder (fixing Windows Settings & Store apps)
/// or from the running app's .exe resource table, falling back gracefully to WM_GETICON.
unsafe fn load_hd_window_bitmap(
    d2d_ctx: &ID2D1DeviceContext,
    hwnd: HWND,
    title: &str,
) -> Option<(ID2D1Bitmap1, bool)> {
    unsafe {
        let (real_pid, is_uwp_host) = resolve_real_window_pid(hwnd);

        if let Some(aumid) = query_pid_aumid(real_pid) {
            if !aumid.to_ascii_lowercase().contains("applicationframehost") {
                if let Some(bmp) = load_uwp_aumid_bitmap(d2d_ctx, &aumid) {
                    return Some((bmp, false));
                }
            }
        }

        if is_uwp_host && title.eq_ignore_ascii_case("Settings") {
            if let Some(bmp) = load_uwp_aumid_bitmap(
                d2d_ctx,
                "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
            ) {
                return Some((bmp, false));
            }
        }

        if let Some(exe_path) = query_pid_exe_path(real_pid) {
            let exe_lower = String::from_utf16_lossy(&exe_path[..exe_path.len().saturating_sub(1)])
                .to_lowercase();
            if !exe_lower.ends_with("applicationframehost.exe") {
                let mut raw_hicon: *mut c_void = std::ptr::null_mut();
                let mut icon_id: u32 = 0;
                let extracted = PrivateExtractIconsW(
                    exe_path.as_ptr(),
                    0,
                    128,
                    128,
                    &mut raw_hicon,
                    &mut icon_id,
                    1,
                    0,
                );
                if extracted > 0 && !raw_hicon.is_null() {
                    let bmp = hicon_to_d2d_bitmap(d2d_ctx, HICON(raw_hicon));
                    DestroyIcon(raw_hicon);
                    if let Some(b) = bmp {
                        return Some((b, false));
                    }
                }
            }
        }

        if let Some(hicon) = extract_window_icon_real(hwnd) {
            if let Some(bmp) = hicon_to_d2d_bitmap(d2d_ctx, hicon) {
                return Some((bmp, false));
            }
        }

        let default_icon =
            LoadIconW(Some(HINSTANCE::default()), IDI_APPLICATION).unwrap_or_default();
        hicon_to_d2d_bitmap(d2d_ctx, default_icon).map(|b| (b, true))
    }
}

unsafe fn extract_window_icon_real(hwnd: HWND) -> Option<HICON> {
    unsafe {
        let mut res: usize = 0;
        let _ = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            WPARAM(ICON_BIG as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            35,
            Some(&mut res),
        );
        if res != 0 {
            return Some(HICON(res as *mut c_void));
        }

        let cls_big = GetClassLongPtrW(hwnd, GCLP_HICON);
        if cls_big != 0 {
            return Some(HICON(cls_big as *mut c_void));
        }

        let _ = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            WPARAM(ICON_SMALL2 as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            35,
            Some(&mut res),
        );
        if res != 0 {
            return Some(HICON(res as *mut c_void));
        }

        let cls_sm = GetClassLongPtrW(hwnd, GCLP_HICONSM);
        if cls_sm != 0 {
            return Some(HICON(cls_sm as *mut c_void));
        }

        None
    }
}

/// Converts a Win32 HICON into a razor-sharp premultiplied BGRA Direct2D GPU bitmap at its exact
/// native pixel resolution (reading 32-bit ARGB directly via GetDIBits to avoid GDI nearest-neighbor
/// stretching and alpha double-premultiplication).
unsafe fn hicon_to_d2d_bitmap(d2d_ctx: &ID2D1DeviceContext, hicon: HICON) -> Option<ID2D1Bitmap1> {
    unsafe {
        if hicon.0.is_null() {
            return None;
        }

        let mem_dc = CreateCompatibleDC(Some(HDC::default()));
        if mem_dc.0.is_null() {
            return None;
        }

        // 1. Inspect the HICON's true native bitmap size and read raw 32-bit ARGB pixels directly
        let mut info = WinIconInfo::default();
        let mut native_size = 48i32;
        let mut direct_pixels: Option<Vec<u8>> = None;

        if GetIconInfo(hicon.0, &mut info) != 0 {
            if !info.hbm_color.is_null() {
                let mut bm = GdiBitmapHeader::default();
                if GetObjectW(
                    info.hbm_color,
                    std::mem::size_of::<GdiBitmapHeader>() as i32,
                    &mut bm as *mut _ as *mut c_void,
                ) > 0
                {
                    let w = bm.bm_width.abs();
                    let h = bm.bm_height.abs();
                    if w >= 16 && h >= 16 {
                        native_size = w.max(h).clamp(16, 256);
                    }
                    if bm.bm_bits_pixel == 32 && w == h && (16..=256).contains(&w) {
                        let mut bmi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: w,
                                biHeight: -h, // Top-down BGRA
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: 0,
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        let mut buf = vec![0u8; (w * h * 4) as usize];
                        let lines = GetDIBits(
                            mem_dc.0,
                            info.hbm_color,
                            0,
                            h as u32,
                            buf.as_mut_ptr() as *mut c_void,
                            &mut bmi,
                            DIB_RGB_COLORS.0,
                        );
                        if lines > 0 && buf.chunks_exact(4).any(|p| p[3] != 0) {
                            for px in buf.chunks_exact_mut(4) {
                                let a = px[3] as u16;
                                px[0] = ((px[0] as u16 * a + 127) / 255) as u8;
                                px[1] = ((px[1] as u16 * a + 127) / 255) as u8;
                                px[2] = ((px[2] as u16 * a + 127) / 255) as u8;
                            }
                            direct_pixels = Some(buf);
                        }
                    }
                }
            }
            if !info.hbm_color.is_null() {
                let _ = DeleteObject(HGDIOBJ(info.hbm_color));
            }
            if !info.hbm_mask.is_null() {
                let _ = DeleteObject(HGDIOBJ(info.hbm_mask));
            }
        }

        // 2. Fallback for legacy 24-bit masked icons: render at 1:1 native_size via DrawIconEx
        let pixels = match direct_pixels {
            Some(buf) => buf,
            None => {
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: native_size,
                        biHeight: -native_size,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: 0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits_ptr: *mut c_void = std::ptr::null_mut();
                let Ok(hbm) = CreateDIBSection(
                    Some(mem_dc),
                    &bmi,
                    DIB_RGB_COLORS,
                    &mut bits_ptr,
                    Some(HANDLE::default()),
                    0,
                ) else {
                    let _ = DeleteDC(mem_dc);
                    return None;
                };
                if bits_ptr.is_null() {
                    let _ = DeleteObject(HGDIOBJ(hbm.0));
                    let _ = DeleteDC(mem_dc);
                    return None;
                }
                let byte_len = (native_size * native_size * 4) as usize;
                std::ptr::write_bytes(bits_ptr as *mut u8, 0, byte_len);

                let prev = SelectObject(mem_dc, HGDIOBJ(hbm.0));
                let _ = DrawIconEx(
                    mem_dc,
                    0,
                    0,
                    hicon,
                    native_size,
                    native_size,
                    0,
                    Some(HBRUSH::default()),
                    DI_NORMAL,
                );
                let _ = SelectObject(mem_dc, prev);

                let raw = std::slice::from_raw_parts(bits_ptr as *const u8, byte_len);
                let mut buf = raw.to_vec();
                let has_alpha = buf.chunks_exact(4).any(|p| p[3] != 0);
                if !has_alpha {
                    for px in buf.chunks_exact_mut(4) {
                        if px[0] != 0 || px[1] != 0 || px[2] != 0 {
                            px[3] = 255;
                        }
                    }
                }
                let _ = DeleteObject(HGDIOBJ(hbm.0));
                buf
            }
        };

        let _ = DeleteDC(mem_dc);

        if !pixels.chunks_exact(4).any(|p| p[3] > 8) {
            return None;
        }

        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };

        d2d_ctx
            .CreateBitmap(
                D2D_SIZE_U {
                    width: native_size as u32,
                    height: native_size as u32,
                },
                Some(pixels.as_ptr() as *const c_void),
                (native_size * 4) as u32,
                &props,
            )
            .ok()
    }
}
