use crate::gpu::GpuContext;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1DeviceContext,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::{DXGI_PRESENT, IDXGISwapChain1};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetSystemMetrics, HMENU, HWND_BOTTOM, RegisterClassExW,
    SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WM_LBUTTONDOWN,
    WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows::core::w;
use windows_numerics::Vector2 as D2D_POINT_2F;

const BAR_W: i32 = 196;
const BAR_H: i32 = 34;
const SETTINGS_RIGHT: f32 = 107.0;
const EXIT_LEFT: f32 = 114.0;

static SETTINGS_CLICKED: AtomicBool = AtomicBool::new(false);
static EXIT_CLICKED: AtomicBool = AtomicBool::new(false);

/// Floating bottom-right Settings + Exit pill bar for quick one-click access.
/// Re-renders only on startup and hover transitions (0% idle CPU/GPU).
pub struct ExitButtonWindow {
    _hwnd: HWND,
    win_x: i32,
    win_y: i32,
    hovered_btn: u8,
    needs_render: bool,
    d2d_ctx: ID2D1DeviceContext,
    swap_chain: IDXGISwapChain1,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    fill_idle: ID2D1SolidColorBrush,
    rim_idle: ID2D1SolidColorBrush,
    fill_accent_hover: ID2D1SolidColorBrush,
    rim_accent_hover: ID2D1SolidColorBrush,
    fill_exit_hover: ID2D1SolidColorBrush,
    rim_exit_hover: ID2D1SolidColorBrush,
    text_idle: ID2D1SolidColorBrush,
    text_accent_hover: ID2D1SolidColorBrush,
    text_exit_hover: ID2D1SolidColorBrush,
    icon_exit_hover: ID2D1SolidColorBrush,
    fmt_label: IDWriteTextFormat,
}

impl ExitButtonWindow {
    pub fn new(gpu: &GpuContext) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("VeloNotchExitButtonClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(exit_btn_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
            let screen_h = GetSystemMetrics(SM_CYSCREEN).max(600);
            let win_x = screen_w - BAR_W - 14;
            let win_y = screen_h - BAR_H - 14;

            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
                class_name,
                w!("VeloNotch Controls"),
                WS_POPUP | WS_VISIBLE,
                win_x,
                win_y,
                BAR_W,
                BAR_H,
                Some(HWND::default()),
                Some(HMENU::default()),
                Some(hinstance.into()),
                None,
            )?;
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );

            let (swap_chain, d2d_ctx, dcomp_target, dcomp_visual) =
                gpu.create_composition_surface(hwnd, BAR_W as u32, BAR_H as u32)?;

            let fill_idle = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.055,
                    g: 0.067,
                    b: 0.094,
                    a: 0.72,
                },
                None,
            )?;
            let rim_idle = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.14,
                },
                None,
            )?;
            let fill_accent_hover = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.376,
                    g: 0.804,
                    b: 1.0,
                    a: 0.24,
                },
                None,
            )?;
            let rim_accent_hover = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.376,
                    g: 0.804,
                    b: 1.0,
                    a: 0.72,
                },
                None,
            )?;
            let fill_exit_hover = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.90,
                    g: 0.22,
                    b: 0.30,
                    a: 0.32,
                },
                None,
            )?;
            let rim_exit_hover = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.44,
                    b: 0.50,
                    a: 0.75,
                },
                None,
            )?;
            let text_idle = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.76,
                    g: 0.81,
                    b: 0.89,
                    a: 0.92,
                },
                None,
            )?;
            let text_accent_hover = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.52,
                    g: 0.88,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;
            let text_exit_hover = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.99,
                    g: 0.92,
                    b: 0.94,
                    a: 1.0,
                },
                None,
            )?;
            let icon_exit_hover = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.48,
                    b: 0.54,
                    a: 1.0,
                },
                None,
            )?;

            let fmt_label = gpu.dwrite.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                11.5,
                w!("en-US"),
            )?;
            let _ = fmt_label.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = fmt_label.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = fmt_label.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

            Ok(Self {
                _hwnd: hwnd,
                win_x,
                win_y,
                hovered_btn: 0,
                needs_render: true,
                d2d_ctx,
                swap_chain,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                fill_idle,
                rim_idle,
                fill_accent_hover,
                rim_accent_hover,
                fill_exit_hover,
                rim_exit_hover,
                text_idle,
                text_accent_hover,
                text_exit_hover,
                icon_exit_hover,
                fmt_label,
            })
        }
    }

    pub fn take_settings_clicked() -> bool {
        SETTINGS_CLICKED.swap(false, Ordering::SeqCst)
    }

    pub fn take_exit_clicked() -> bool {
        EXIT_CLICKED.swap(false, Ordering::SeqCst)
    }

    pub fn tick_and_render(&mut self, cursor: POINT) -> windows::core::Result<()> {
        let local_x = (cursor.x - self.win_x) as f32;
        let local_y = (cursor.y - self.win_y) as f32;
        let next_hover = if local_y >= 0.0 && local_y <= BAR_H as f32 {
            if local_x >= 0.0 && local_x <= SETTINGS_RIGHT {
                1
            } else if local_x >= EXIT_LEFT && local_x <= BAR_W as f32 {
                2
            } else {
                0
            }
        } else {
            0
        };

        if next_hover != self.hovered_btn {
            self.hovered_btn = next_hover;
            self.needs_render = true;
        }
        if !self.needs_render {
            return Ok(());
        }
        self.needs_render = false;

        unsafe {
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            // 1. Settings Pill (left: 1..107)
            let settings_hovered = self.hovered_btn == 1;
            let settings_pill = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 1.0,
                    top: 1.0,
                    right: SETTINGS_RIGHT,
                    bottom: BAR_H as f32 - 1.0,
                },
                radiusX: 16.0,
                radiusY: 16.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &settings_pill,
                if settings_hovered {
                    &self.fill_accent_hover
                } else {
                    &self.fill_idle
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &settings_pill,
                if settings_hovered {
                    &self.rim_accent_hover
                } else {
                    &self.rim_idle
                },
                1.0,
                None,
            );

            // Crisp vector gear icon (8 radial teeth + inner hub)
            let s_brush = if settings_hovered {
                &self.text_accent_hover
            } else {
                &self.text_idle
            };
            let gcx = 21.0f32;
            let gcy = BAR_H as f32 * 0.5;
            for i in 0..8 {
                let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sin_a, cos_a) = angle.sin_cos();
                self.d2d_ctx.DrawLine(
                    D2D_POINT_2F {
                        X: gcx + cos_a * 4.2,
                        Y: gcy + sin_a * 4.2,
                    },
                    D2D_POINT_2F {
                        X: gcx + cos_a * 6.5,
                        Y: gcy + sin_a * 6.5,
                    },
                    s_brush,
                    1.6,
                    None,
                );
            }
            let gear_outer = D2D1_ELLIPSE {
                point: D2D_POINT_2F { X: gcx, Y: gcy },
                radiusX: 4.2,
                radiusY: 4.2,
            };
            let gear_inner = D2D1_ELLIPSE {
                point: D2D_POINT_2F { X: gcx, Y: gcy },
                radiusX: 1.7,
                radiusY: 1.7,
            };
            self.d2d_ctx.DrawEllipse(&gear_outer, s_brush, 1.4, None);
            self.d2d_ctx.DrawEllipse(&gear_inner, s_brush, 1.2, None);

            let settings_rect = D2D_RECT_F {
                left: 31.0,
                top: 0.0,
                right: SETTINGS_RIGHT - 6.0,
                bottom: BAR_H as f32,
            };
            let settings_w: Vec<u16> = "Settings".encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &settings_w,
                &self.fmt_label,
                &settings_rect,
                s_brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            // 2. Exit Pill (right: 114..195)
            let exit_hovered = self.hovered_btn == 2;
            let exit_pill = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: EXIT_LEFT,
                    top: 1.0,
                    right: BAR_W as f32 - 1.0,
                    bottom: BAR_H as f32 - 1.0,
                },
                radiusX: 16.0,
                radiusY: 16.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &exit_pill,
                if exit_hovered {
                    &self.fill_exit_hover
                } else {
                    &self.fill_idle
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &exit_pill,
                if exit_hovered {
                    &self.rim_exit_hover
                } else {
                    &self.rim_idle
                },
                1.0,
                None,
            );

            // Crisp vector power-off glyph
            let e_text = if exit_hovered {
                &self.text_exit_hover
            } else {
                &self.text_idle
            };
            let e_icon = if exit_hovered {
                &self.icon_exit_hover
            } else {
                &self.text_idle
            };
            let ecx = EXIT_LEFT + 19.0;
            let ecy = BAR_H as f32 * 0.5 + 0.5;
            let ring = D2D1_ELLIPSE {
                point: D2D_POINT_2F { X: ecx, Y: ecy },
                radiusX: 5.5,
                radiusY: 5.5,
            };
            self.d2d_ctx.DrawEllipse(&ring, e_icon, 1.5, None);
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F {
                    X: ecx,
                    Y: ecy - 7.5,
                },
                D2D_POINT_2F {
                    X: ecx,
                    Y: ecy - 1.0,
                },
                e_icon,
                1.7,
                None,
            );

            let exit_rect = D2D_RECT_F {
                left: EXIT_LEFT + 26.0,
                top: 0.0,
                right: BAR_W as f32 - 6.0,
                bottom: BAR_H as f32,
            };
            let exit_w: Vec<u16> = "Exit".encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &exit_w,
                &self.fmt_label,
                &exit_rect,
                e_text,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            self.d2d_ctx.EndDraw(None, None)?;
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()?;
        }

        Ok(())
    }
}

unsafe extern "system" fn exit_btn_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if msg == WM_LBUTTONDOWN {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            if x <= SETTINGS_RIGHT as i32 + 1 {
                SETTINGS_CLICKED.store(true, Ordering::SeqCst);
            } else if x >= EXIT_LEFT as i32 - 1 {
                EXIT_CLICKED.store(true, Ordering::SeqCst);
            }
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}
