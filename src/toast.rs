use crate::gpu::GpuContext;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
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
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetSystemMetrics, HMENU, RegisterClassExW, SM_CXSCREEN,
    SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow, WM_LBUTTONDOWN, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBeep(u_type: u32) -> i32;
}

const TOAST_W: i32 = 372;
const TOAST_H: i32 = 72;

static TOAST_DISMISSED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    PrayerSoon,
    PrayerNow,
    TimerDone,
}

/// Floating DirectComposition notification toast shown just below the Top Notch.
/// Stays hidden (`SW_HIDE`) with 0% idle cost until triggered.
pub struct ToastWindow {
    hwnd: HWND,
    visible: bool,
    expires_at: Option<Instant>,
    d2d_ctx: ID2D1DeviceContext,
    swap_chain: IDXGISwapChain1,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    fill_brush: ID2D1SolidColorBrush,
    rim_brush: ID2D1SolidColorBrush,
    amber_brush: ID2D1SolidColorBrush,
    emerald_brush: ID2D1SolidColorBrush,
    text_primary: ID2D1SolidColorBrush,
    text_muted: ID2D1SolidColorBrush,
    fmt_title: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_hint: IDWriteTextFormat,
}

impl ToastWindow {
    pub fn new(gpu: &GpuContext) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("VeloNotchToastClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(toast_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
            let win_x = (screen_w - TOAST_W) / 2;
            let win_y = 50;

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
                class_name,
                w!("VeloNotch Alert"),
                WS_POPUP,
                win_x,
                win_y,
                TOAST_W,
                TOAST_H,
                Some(HWND::default()),
                Some(HMENU::default()),
                Some(hinstance.into()),
                None,
            )?;

            let (swap_chain, d2d_ctx, dcomp_target, dcomp_visual) =
                gpu.create_composition_surface(hwnd, TOAST_W as u32, TOAST_H as u32)?;

            let fill_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.055,
                    g: 0.067,
                    b: 0.098,
                    a: 0.94,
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
            let amber_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.75,
                    b: 0.14,
                    a: 1.0,
                },
                None,
            )?;
            let emerald_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.20,
                    g: 0.83,
                    b: 0.60,
                    a: 1.0,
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
                    r: 0.66,
                    g: 0.72,
                    b: 0.80,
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

            let fmt_title = make_fmt(DWRITE_FONT_WEIGHT_BOLD, 13.0, DWRITE_TEXT_ALIGNMENT_LEADING)?;
            let fmt_body = make_fmt(
                DWRITE_FONT_WEIGHT_NORMAL,
                11.5,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_hint = make_fmt(
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                10.0,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            )?;

            Ok(Self {
                hwnd,
                visible: false,
                expires_at: None,
                d2d_ctx,
                swap_chain,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                fill_brush,
                rim_brush,
                amber_brush,
                emerald_brush,
                text_primary,
                text_muted,
                fmt_title,
                fmt_body,
                fmt_hint,
            })
        }
    }

    pub fn show(&mut self, title: &str, body: &str, kind: ToastKind) {
        TOAST_DISMISSED.store(false, Ordering::SeqCst);
        self.expires_at = Some(Instant::now() + Duration::from_secs(12));
        if !self.visible {
            self.visible = true;
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        unsafe {
            let _ = MessageBeep(0x40);
        }
        let _ = self.render(title, body, kind);
    }

    pub fn tick_and_render(&mut self) -> windows::core::Result<()> {
        if !self.visible {
            return Ok(());
        }
        let clicked = TOAST_DISMISSED.swap(false, Ordering::SeqCst);
        let expired = self
            .expires_at
            .map(|t| Instant::now() >= t)
            .unwrap_or(false);
        if clicked || expired {
            self.visible = false;
            self.expires_at = None;
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        Ok(())
    }

    fn render(&self, title: &str, body: &str, kind: ToastKind) -> windows::core::Result<()> {
        let accent = match kind {
            ToastKind::PrayerSoon => &self.amber_brush,
            ToastKind::PrayerNow | ToastKind::TimerDone => &self.emerald_brush,
        };

        unsafe {
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            let card = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 2.0,
                    top: 2.0,
                    right: TOAST_W as f32 - 2.0,
                    bottom: TOAST_H as f32 - 2.0,
                },
                radiusX: 16.0,
                radiusY: 16.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&card, &self.fill_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&card, &self.rim_brush, 1.0, None);

            // Colored left accent bar
            let bar = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 12.0,
                    top: 14.0,
                    right: 16.0,
                    bottom: TOAST_H as f32 - 14.0,
                },
                radiusX: 2.0,
                radiusY: 2.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&bar, accent);

            let title_rect = D2D_RECT_F {
                left: 26.0,
                top: 10.0,
                right: TOAST_W as f32 - 78.0,
                bottom: 34.0,
            };
            let title_w: Vec<u16> = title.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &title_w,
                &self.fmt_title,
                &title_rect,
                &self.text_primary,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            let hint_rect = D2D_RECT_F {
                left: TOAST_W as f32 - 76.0,
                top: 10.0,
                right: TOAST_W as f32 - 16.0,
                bottom: 34.0,
            };
            let hint_w: Vec<u16> = "Dismiss".encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &hint_w,
                &self.fmt_hint,
                &hint_rect,
                &self.text_muted,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            let body_rect = D2D_RECT_F {
                left: 26.0,
                top: 34.0,
                right: TOAST_W as f32 - 16.0,
                bottom: TOAST_H as f32 - 10.0,
            };
            let body_w: Vec<u16> = body.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &body_w,
                &self.fmt_body,
                &body_rect,
                accent,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            self.d2d_ctx.EndDraw(None, None)?;
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()?;
        }

        Ok(())
    }
}

unsafe extern "system" fn toast_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if msg == WM_LBUTTONDOWN {
            TOAST_DISMISSED.store(true, Ordering::SeqCst);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}
