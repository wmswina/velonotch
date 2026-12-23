use crate::gpu::GpuContext;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::{DXGI_PRESENT, IDXGISwapChain1};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT, RegisterHotKey, SetFocus, VK_BACK, VK_DOWN,
    VK_ESCAPE, VK_RETURN, VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetSystemMetrics, HMENU, HWND_TOPMOST, RegisterClassExW,
    SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOW, SW_SHOWNORMAL, SWP_NOSIZE, SetForegroundWindow,
    SetWindowPos, ShowWindow, WM_ACTIVATE, WM_CHAR, WM_KEYDOWN, WM_LBUTTONDOWN, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

pub const HOTKEY_SPOTLIGHT_ID: i32 = 0x564E;
pub const HOTKEY_SCRATCHPAD_ID: i32 = 0x564F;

const LAUNCHER_W: i32 = 620;
const LAUNCHER_H: i32 = 412;
const MAX_VISIBLE_RESULTS: usize = 7;

#[derive(Debug, Clone)]
pub struct InstalledApp {
    pub name: String,
    pub shortcut_path: PathBuf,
}

#[derive(Debug, Clone)]
enum LauncherEvent {
    Toggle,
    Char(char),
    Backspace,
    MoveUp,
    MoveDown,
    LaunchSelected,
    Hide,
    Click(f32, f32),
}

static LAUNCHER_EVENTS: OnceLock<Mutex<Vec<LauncherEvent>>> = OnceLock::new();

fn push_event(ev: LauncherEvent) {
    let q = LAUNCHER_EVENTS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = q.lock() {
        guard.push(ev);
    }
}

pub fn request_toggle() {
    push_event(LauncherEvent::Toggle);
}

/// Registers Alt+Space as a global hotkey without installing a low-level keyboard hook,
/// so the native Windows key and all Win+* shortcuts always work untouched.
pub unsafe fn register_launcher_hotkeys(hwnd: HWND) {
    unsafe {
        let _ = RegisterHotKey(
            Some(hwnd),
            HOTKEY_SPOTLIGHT_ID,
            HOT_KEY_MODIFIERS(MOD_ALT.0),
            VK_SPACE.0 as u32,
        );
        let _ = RegisterHotKey(
            Some(hwnd),
            HOTKEY_SCRATCHPAD_ID,
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0),
            b'1' as u32,
        );
    }
}

/// Indexes installed Windows 11 Start Menu shortcuts (.lnk) once on startup (~150 KB RAM).
pub fn index_start_menu_apps() -> Vec<InstalledApp> {
    let mut apps = Vec::with_capacity(128);
    let mut roots = vec![PathBuf::from(
        r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs",
    )];
    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push(Path::new(&appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }

    for root in roots {
        collect_lnk_recursive(&root, &mut apps);
    }
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    apps
}

fn collect_lnk_recursive(dir: &Path, out: &mut Vec<InstalledApp>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lnk_recursive(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            == Some(true)
        {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if !stem.to_lowercase().contains("uninstall") {
                    out.push(InstalledApp {
                        name: stem.to_string(),
                        shortcut_path: path,
                    });
                }
            }
        }
    }
}

pub fn search_apps<'a>(apps: &'a [InstalledApp], query: &str) -> Vec<&'a InstalledApp> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return apps.iter().take(MAX_VISIBLE_RESULTS).collect();
    }
    let mut prefix: Vec<&InstalledApp> = Vec::new();
    let mut contains: Vec<&InstalledApp> = Vec::new();
    for app in apps {
        let lower = app.name.to_lowercase();
        if lower.starts_with(&q) {
            prefix.push(app);
        } else if lower.contains(&q) {
            contains.push(app);
        }
    }
    prefix.extend(contains);
    prefix.truncate(MAX_VISIBLE_RESULTS);
    prefix
}

/// Launches the chosen .lnk shortcut or executable via native ShellExecuteW.
pub fn launch_app(app: &InstalledApp) {
    let target = HSTRING::from(app.shortcut_path.as_os_str());
    unsafe {
        let _ = ShellExecuteW(
            Some(HWND::default()),
            w!("open"),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Native GPU Spotlight Launcher popup toggled via Alt+Space or the Expanded Notch Search button.
pub struct LauncherWindow {
    hwnd: HWND,
    apps: Vec<InstalledApp>,
    query: String,
    selected_idx: usize,
    visible: bool,
    dirty: bool,
    row_rects: Vec<(D2D_RECT_F, usize)>,
    d2d_ctx: ID2D1DeviceContext,
    bg_brush: ID2D1SolidColorBrush,
    rim_brush: ID2D1SolidColorBrush,
    input_bg: ID2D1SolidColorBrush,
    row_active_bg: ID2D1SolidColorBrush,
    row_active_rim: ID2D1SolidColorBrush,
    text_primary: ID2D1SolidColorBrush,
    text_muted: ID2D1SolidColorBrush,
    accent_brush: ID2D1SolidColorBrush,
    fmt_query: IDWriteTextFormat,
    fmt_row: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_badge: IDWriteTextFormat,
    swap_chain: IDXGISwapChain1,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
}

impl LauncherWindow {
    pub fn new(gpu: &GpuContext, apps: Vec<InstalledApp>) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("VeloNotchSpotlightClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(launcher_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
            let screen_h = GetSystemMetrics(SM_CYSCREEN).max(600);
            let x = (screen_w - LAUNCHER_W) / 2;
            let y = (screen_h / 5).clamp(72, 180);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
                class_name,
                w!("VeloSearch Spotlight"),
                WS_POPUP,
                x,
                y,
                LAUNCHER_W,
                LAUNCHER_H,
                Some(HWND::default()),
                Some(HMENU::default()),
                Some(hinstance.into()),
                None,
            )?;

            let (swap_chain, d2d_ctx, dcomp_target, dcomp_visual) =
                gpu.create_composition_surface(hwnd, LAUNCHER_W as u32, LAUNCHER_H as u32)?;

            let bg_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.055,
                    g: 0.067,
                    b: 0.098,
                    a: 0.96,
                },
                None,
            )?;
            let rim_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.16,
                },
                None,
            )?;
            let input_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.06,
                },
                None,
            )?;
            let row_active_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.376,
                    g: 0.804,
                    b: 1.0,
                    a: 0.20,
                },
                None,
            )?;
            let row_active_rim = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.376,
                    g: 0.804,
                    b: 1.0,
                    a: 0.48,
                },
                None,
            )?;
            let text_primary = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.97,
                    g: 0.98,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;
            let text_muted = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.58,
                    g: 0.65,
                    b: 0.74,
                    a: 1.0,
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

            let fmt_query = make_fmt(
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                18.0,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_row = make_fmt(
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                13.5,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_sub = make_fmt(
                DWRITE_FONT_WEIGHT_NORMAL,
                11.0,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_badge = make_fmt(
                DWRITE_FONT_WEIGHT_BOLD,
                11.0,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            )?;

            Ok(Self {
                hwnd,
                apps,
                query: String::new(),
                selected_idx: 0,
                visible: false,
                dirty: false,
                row_rects: Vec::with_capacity(MAX_VISIBLE_RESULTS),
                d2d_ctx,
                bg_brush,
                rim_brush,
                input_bg,
                row_active_bg,
                row_active_rim,
                text_primary,
                text_muted,
                accent_brush,
                fmt_query,
                fmt_row,
                fmt_sub,
                fmt_badge,
                swap_chain,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
            })
        }
    }

    pub fn toggle(&mut self) {
        if self.visible {
            self.hide();
        } else {
            self.show();
        }
    }

    pub fn show(&mut self) {
        self.visible = true;
        self.query.clear();
        self.selected_idx = 0;
        self.dirty = true;
        unsafe {
            let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
            let screen_h = GetSystemMetrics(SM_CYSCREEN).max(600);
            let x = (screen_w - LAUNCHER_W) / 2;
            let y = (screen_h / 5).clamp(72, 180);
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE);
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

    pub fn poll_and_render(&mut self) -> windows::core::Result<()> {
        let pending: Vec<LauncherEvent> = LAUNCHER_EVENTS
            .get()
            .and_then(|q| q.lock().ok())
            .map(|mut g| g.drain(..).collect())
            .unwrap_or_default();

        for ev in pending {
            match ev {
                LauncherEvent::Toggle => self.toggle(),
                LauncherEvent::Hide => self.hide(),
                LauncherEvent::Char(c) if self.visible => {
                    if self.query.chars().count() < 48 {
                        self.query.push(c);
                        self.selected_idx = 0;
                        self.dirty = true;
                    }
                }
                LauncherEvent::Backspace if self.visible => {
                    if self.query.pop().is_some() {
                        self.selected_idx = 0;
                        self.dirty = true;
                    }
                }
                LauncherEvent::MoveUp if self.visible => {
                    if self.selected_idx > 0 {
                        self.selected_idx -= 1;
                        self.dirty = true;
                    }
                }
                LauncherEvent::MoveDown if self.visible => {
                    let count = search_apps(&self.apps, &self.query).len();
                    if count > 0 && self.selected_idx + 1 < count {
                        self.selected_idx += 1;
                        self.dirty = true;
                    }
                }
                LauncherEvent::LaunchSelected if self.visible => {
                    let chosen = search_apps(&self.apps, &self.query)
                        .get(self.selected_idx)
                        .map(|a| (*a).clone());
                    if let Some(app) = chosen {
                        self.hide();
                        launch_app(&app);
                    }
                }
                LauncherEvent::Click(x, y) if self.visible => {
                    let clicked = self
                        .row_rects
                        .iter()
                        .find(|(r, _)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)
                        .map(|(_, idx)| *idx);
                    if let Some(idx) = clicked {
                        let chosen = search_apps(&self.apps, &self.query)
                            .get(idx)
                            .map(|a| (*a).clone());
                        if let Some(app) = chosen {
                            self.hide();
                            launch_app(&app);
                        }
                    }
                }
                _ => {}
            }
        }

        if self.visible && self.dirty {
            self.dirty = false;
            self.render()?;
        }
        Ok(())
    }

    fn render(&mut self) -> windows::core::Result<()> {
        let matches: Vec<InstalledApp> = search_apps(&self.apps, &self.query)
            .into_iter()
            .cloned()
            .collect();
        if self.selected_idx >= matches.len() {
            self.selected_idx = 0;
        }
        self.row_rects.clear();

        let w = LAUNCHER_W as f32;
        let h = LAUNCHER_H as f32;

        unsafe {
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            // Main Spotlight shell
            let shell = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 2.0,
                    top: 2.0,
                    right: w - 2.0,
                    bottom: h - 2.0,
                },
                radiusX: 20.0,
                radiusY: 20.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&shell, &self.bg_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&shell, &self.rim_brush, 1.0, None);

            // Search input box
            let input_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 16.0,
                    top: 16.0,
                    right: w - 16.0,
                    bottom: 64.0,
                },
                radiusX: 14.0,
                radiusY: 14.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&input_rr, &self.input_bg);
            self.d2d_ctx
                .DrawRoundedRectangle(&input_rr, &self.rim_brush, 1.0, None);

            let query_display = if self.query.is_empty() {
                "Search Windows apps & shortcuts...".to_string()
            } else {
                format!("{}|", self.query)
            };
            draw_launcher_text(
                &self.d2d_ctx,
                &query_display,
                &self.fmt_query,
                if self.query.is_empty() {
                    &self.text_muted
                } else {
                    &self.text_primary
                },
                D2D_RECT_F {
                    left: 32.0,
                    top: 16.0,
                    right: w - 110.0,
                    bottom: 64.0,
                },
            );
            draw_launcher_text(
                &self.d2d_ctx,
                "ALT+SPACE",
                &self.fmt_badge,
                &self.accent_brush,
                D2D_RECT_F {
                    left: w - 112.0,
                    top: 16.0,
                    right: w - 28.0,
                    bottom: 64.0,
                },
            );

            // Results list
            let list_top = 76.0;
            let row_h = 41.0;
            if matches.is_empty() {
                draw_launcher_text(
                    &self.d2d_ctx,
                    "No matching Start Menu apps found",
                    &self.fmt_row,
                    &self.text_muted,
                    D2D_RECT_F {
                        left: 28.0,
                        top: list_top + 14.0,
                        right: w - 28.0,
                        bottom: list_top + 48.0,
                    },
                );
            } else {
                for (i, app) in matches.iter().enumerate() {
                    let y = list_top + (i as f32) * (row_h + 3.0);
                    let rect = D2D_RECT_F {
                        left: 16.0,
                        top: y,
                        right: w - 16.0,
                        bottom: y + row_h,
                    };
                    let selected = i == self.selected_idx;
                    if selected {
                        let rr = D2D1_ROUNDED_RECT {
                            rect,
                            radiusX: 11.0,
                            radiusY: 11.0,
                        };
                        self.d2d_ctx.FillRoundedRectangle(&rr, &self.row_active_bg);
                        self.d2d_ctx
                            .DrawRoundedRectangle(&rr, &self.row_active_rim, 1.0, None);
                    }
                    draw_launcher_text(
                        &self.d2d_ctx,
                        &app.name,
                        &self.fmt_row,
                        if selected {
                            &self.text_primary
                        } else {
                            &self.text_primary
                        },
                        D2D_RECT_F {
                            left: 30.0,
                            top: y + 2.0,
                            right: w - 110.0,
                            bottom: y + 24.0,
                        },
                    );
                    let folder_hint = app
                        .shortcut_path
                        .parent()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        .unwrap_or("Application");
                    draw_launcher_text(
                        &self.d2d_ctx,
                        folder_hint,
                        &self.fmt_sub,
                        &self.text_muted,
                        D2D_RECT_F {
                            left: 30.0,
                            top: y + 22.0,
                            right: w - 110.0,
                            bottom: y + 39.0,
                        },
                    );
                    if selected {
                        draw_launcher_text(
                            &self.d2d_ctx,
                            "Enter to Open",
                            &self.fmt_badge,
                            &self.accent_brush,
                            D2D_RECT_F {
                                left: w - 130.0,
                                top: y,
                                right: w - 28.0,
                                bottom: y + row_h,
                            },
                        );
                    }
                    self.row_rects.push((rect, i));
                }
            }

            // Footer hint
            let footer = format!(
                "Up/Down Navigate   ·   Enter Open   ·   Esc Close   ·   {} apps indexed",
                self.apps.len()
            );
            draw_launcher_text(
                &self.d2d_ctx,
                &footer,
                &self.fmt_sub,
                &self.text_muted,
                D2D_RECT_F {
                    left: 24.0,
                    top: h - 30.0,
                    right: w - 24.0,
                    bottom: h - 10.0,
                },
            );

            self.d2d_ctx.EndDraw(None, None)?;
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        Ok(())
    }
}

unsafe fn draw_launcher_text(
    ctx: &ID2D1DeviceContext,
    text: &str,
    fmt: &IDWriteTextFormat,
    brush: &ID2D1SolidColorBrush,
    rect: D2D_RECT_F,
) {
    unsafe {
        let wide: Vec<u16> = text.encode_utf16().collect();
        if wide.is_empty() {
            return;
        }
        ctx.DrawText(
            &wide,
            fmt,
            &rect,
            brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

unsafe extern "system" fn launcher_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_CHAR => {
                let code = wparam.0 as u32;
                if code >= 0x20 && code != 0x7F {
                    if let Some(c) = char::from_u32(code) {
                        push_event(LauncherEvent::Char(c));
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                if vk == VK_BACK.0 {
                    push_event(LauncherEvent::Backspace);
                } else if vk == VK_UP.0 {
                    push_event(LauncherEvent::MoveUp);
                } else if vk == VK_DOWN.0 {
                    push_event(LauncherEvent::MoveDown);
                } else if vk == VK_RETURN.0 {
                    push_event(LauncherEvent::LaunchSelected);
                } else if vk == VK_ESCAPE.0 {
                    push_event(LauncherEvent::Hide);
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                push_event(LauncherEvent::Click(x, y));
                LRESULT(0)
            }
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) == 0 {
                    push_event(LauncherEvent::Hide);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
