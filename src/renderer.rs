use crate::gpu::GpuContext;
use crate::holiday::{Holiday, days_in_month, parse_date};
use crate::media::MediaSnapshot;
use crate::shelf::ShelfAndClipboard;
use crate::systray_host::TrayAppItem;
use crate::taskbar::TaskbarMode;
use crate::widgets::{CountdownTimer, DailyScheduler, current_clock_hhmmss};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::ffi::c_void;
use std::hash::{Hash, Hasher};
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_ROUNDED_RECT, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Factory1, ID2D1PathGeometry,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP,
    IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGISwapChain1;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::w;
use windows_numerics::Vector2 as D2D_POINT_2F;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotchTab {
    Media,
    Focus,
    Timer,
    Shelf,
    Control,
    Daily,
    Calendar,
}

impl NotchTab {
    pub const ALL: [NotchTab; 7] = [
        NotchTab::Media,
        NotchTab::Focus,
        NotchTab::Timer,
        NotchTab::Shelf,
        NotchTab::Control,
        NotchTab::Daily,
        NotchTab::Calendar,
    ];

    pub fn label(self) -> &'static str {
        match self {
            NotchTab::Media => "Media",
            NotchTab::Focus => "Focus",
            NotchTab::Timer => "Timer",
            NotchTab::Shelf => "Shelf",
            NotchTab::Control => "Control",
            NotchTab::Daily => "Daily",
            NotchTab::Calendar => "Calendar",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            NotchTab::Media => "media",
            NotchTab::Focus => "focus",
            NotchTab::Timer => "timer",
            NotchTab::Shelf => "shelf",
            NotchTab::Control => "control",
            NotchTab::Daily => "daily",
            NotchTab::Calendar => "calendar",
        }
    }

    pub fn from_key(raw: &str) -> Option<NotchTab> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "media" => Some(NotchTab::Media),
            "focus" => Some(NotchTab::Focus),
            "timer" => Some(NotchTab::Timer),
            "shelf" => Some(NotchTab::Shelf),
            "control" => Some(NotchTab::Control),
            "daily" => Some(NotchTab::Daily),
            "calendar" => Some(NotchTab::Calendar),
            _ => None,
        }
    }
}

fn day_of_week(mut year: i32, month: i32, day: i32) -> i32 {
    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    if month < 3 {
        year -= 1;
    }
    (year + year / 4 - year / 100 + year / 400 + OFFSETS[(month - 1) as usize] + day).rem_euclid(7)
}

pub fn calendar_month_week_rows(year: i32, month: u32) -> usize {
    let first_weekday = day_of_week(year, month as i32, 1) as u32;
    let days = days_in_month(year, month);
    (((first_weekday + days) + 6) / 7).clamp(4, 6) as usize
}

fn hovered_calendar_date(
    cursor: Option<(f32, f32)>,
    grid_left: f32,
    grid_top: f32,
    today: (i32, u32, u32),
) -> Option<(i32, u32, u32)> {
    let (x, y) = cursor?;
    let col_width = 390.0 / 7.0;
    let row_height = 29.0;
    let col = ((x - grid_left) / col_width).floor() as i32;
    let row = ((y - grid_top) / row_height).floor() as i32;
    if x < grid_left
        || x >= grid_left + 390.0
        || y < grid_top
        || y >= grid_top + row_height * 6.0
        || !(0..7).contains(&col)
        || !(0..6).contains(&row)
    {
        return None;
    }
    let date = row * 7 + col - day_of_week(today.0, today.1 as i32, 1) + 1;
    (date > 0 && date <= days_in_month(today.0, today.1) as i32).then_some((
        today.0,
        today.1,
        date as u32,
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotchAction {
    SelectTab(NotchTab),
    MediaPrev,
    MediaTogglePlay,
    MediaNext,
    FocusToggle,
    FocusReset,
    FocusMode(u8),
    TimerPreset(u64),
    TimerAdjust(i64),
    TimerToggle,
    TimerReset,
    ShelfOpenFile(usize),
    ShelfCopyClip(usize),
    ShelfClear,
    VolumeMute,
    ToggleLyrics,
    ToggleTaskbar,
    OpenLauncher,
    OpenArgus,
    OpenSettings,
    OpenWifi,
    OpenBluetooth,
    ToggleTrayPanel,
    TrayRefresh,
    TrayItem(usize),
    TogglePowerMenu,
    PowerSleep,
    PowerHibernate,
    PowerSwitchUser,
    PowerRestart,
    PowerShutdown,
    ExitApp,
    DailyToggleSearch,
    DailySubmitSearch,
    DailyRefresh,
    DailyToggleAlerts,
    OpenYearCalendar,
}

pub struct NotchRenderState<'a> {
    pub active_tab: NotchTab,
    pub hidden_tabs: [bool; 7],
    pub holidays: &'a [Holiday],
    pub holiday_data_available: bool,
    pub today: (i32, u32, u32),
    pub media: &'a MediaSnapshot,
    pub scheduler: &'a DailyScheduler,
    pub timer: &'a CountdownTimer,
    pub shelf: &'a ShelfAndClipboard,
    pub volume_pct: u32,
    pub muted: bool,
    pub volume_dragging: bool,
    pub power_menu_open: bool,
    pub shutdown_confirm: bool,
    pub restart_confirm: bool,
    pub tray_panel_open: bool,
    pub tray_items: &'a [TrayAppItem],
    pub tray_scroll_row: usize,
    pub lyrics_enabled: bool,
    pub taskbar_mode: TaskbarMode,
    pub daily_search_open: bool,
    pub daily_search_query: &'a str,
    pub daily_caret_on: bool,
    pub cursor_local: Option<(f32, f32)>,
}

/// Hardware-accelerated Direct2D + DirectWrite + DirectComposition Top Notch renderer.
/// Shares the single process-wide GpuContext for minimal RAM usage.
pub struct DCompRenderer {
    d2d_factory: ID2D1Factory1,
    dwrite: IDWriteFactory,
    d2d_ctx: ID2D1DeviceContext,
    fill_brush: ID2D1SolidColorBrush,
    rim_brush: ID2D1SolidColorBrush,
    card_bg: ID2D1SolidColorBrush,
    pill_bg: ID2D1SolidColorBrush,
    pill_hover_bg: ID2D1SolidColorBrush,
    pill_active_bg: ID2D1SolidColorBrush,
    pill_active_rim: ID2D1SolidColorBrush,
    track_bg: ID2D1SolidColorBrush,
    text_primary: ID2D1SolidColorBrush,
    text_muted: ID2D1SolidColorBrush,
    accent_brush: ID2D1SolidColorBrush,
    accent_hover_brush: ID2D1SolidColorBrush,
    dark_icon_brush: ID2D1SolidColorBrush,
    live_dot_brush: ID2D1SolidColorBrush,
    amber_brush: ID2D1SolidColorBrush,
    amber_bg: ID2D1SolidColorBrush,
    amber_rim: ID2D1SolidColorBrush,
    rose_brush: ID2D1SolidColorBrush,
    rose_bg: ID2D1SolidColorBrush,
    rose_rim: ID2D1SolidColorBrush,
    cover_gen: u64,
    cover_bitmap: Option<ID2D1Bitmap1>,
    tray_icon_cache: HashMap<(isize, u32), (u64, ID2D1Bitmap1)>,
    volume_slider_rect: Option<D2D_RECT_F>,
    fmt_title: IDWriteTextFormat,
    fmt_hero: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_small_center: IDWriteTextFormat,
    fmt_center: IDWriteTextFormat,
    fmt_center_bold: IDWriteTextFormat,
    fmt_right: IDWriteTextFormat,
    swap_chain: IDXGISwapChain1,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    surface_width: f32,
    hit_targets: Vec<(D2D_RECT_F, NotchAction)>,
    cursor_local: Option<(f32, f32)>,
    marquee_text: String,
    marquee_offset_px: f32,
    marquee_pause_secs: f32,
    marquee_last_tick: Instant,
    marquee_overflowing: bool,
    last_frame_hash: u64,
}

impl DCompRenderer {
    pub fn new(
        gpu: &GpuContext,
        hwnd: HWND,
        width: i32,
        height: i32,
    ) -> windows::core::Result<Self> {
        unsafe {
            let (swap_chain, d2d_ctx, dcomp_target, dcomp_visual) =
                gpu.create_composition_surface(hwnd, (width + 32) as u32, (height + 32) as u32)?;

            let fill_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.051,
                    g: 0.063,
                    b: 0.090,
                    a: 0.94,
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
            let card_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.05,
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
            let pill_hover_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.16,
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
                    a: 0.55,
                },
                None,
            )?;
            let track_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.12,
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
                    r: 0.60,
                    g: 0.66,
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
            let accent_hover_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.50,
                    g: 0.86,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;
            let dark_icon_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.051,
                    g: 0.063,
                    b: 0.090,
                    a: 1.0,
                },
                None,
            )?;
            let live_dot_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.20,
                    g: 0.83,
                    b: 0.60,
                    a: 1.0,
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
            let amber_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.75,
                    b: 0.14,
                    a: 0.16,
                },
                None,
            )?;
            let amber_rim = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.75,
                    b: 0.14,
                    a: 0.55,
                },
                None,
            )?;
            let rose_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.984,
                    g: 0.443,
                    b: 0.522,
                    a: 1.0,
                },
                None,
            )?;
            let rose_bg = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.984,
                    g: 0.443,
                    b: 0.522,
                    a: 0.18,
                },
                None,
            )?;
            let rose_rim = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.984,
                    g: 0.443,
                    b: 0.522,
                    a: 0.62,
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

            let fmt_title = make_fmt(DWRITE_FONT_WEIGHT_BOLD, 15.0, DWRITE_TEXT_ALIGNMENT_LEADING)?;
            let fmt_hero = make_fmt(DWRITE_FONT_WEIGHT_BOLD, 34.0, DWRITE_TEXT_ALIGNMENT_LEADING)?;
            let fmt_body = make_fmt(
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                12.0,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_small = make_fmt(
                DWRITE_FONT_WEIGHT_NORMAL,
                11.0,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_small_center = make_fmt(
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                10.5,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let fmt_center = make_fmt(
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                11.5,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let fmt_center_bold =
                make_fmt(DWRITE_FONT_WEIGHT_BOLD, 12.5, DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let fmt_right = make_fmt(
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                11.5,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            )?;

            Ok(Self {
                d2d_factory: gpu.d2d_factory.clone(),
                dwrite: gpu.dwrite.clone(),
                d2d_ctx,
                fill_brush,
                rim_brush,
                card_bg,
                pill_bg,
                pill_hover_bg,
                pill_active_bg,
                pill_active_rim,
                track_bg,
                text_primary,
                text_muted,
                accent_brush,
                accent_hover_brush,
                dark_icon_brush,
                live_dot_brush,
                amber_brush,
                amber_bg,
                amber_rim,
                rose_brush,
                rose_bg,
                rose_rim,
                cover_gen: 0,
                cover_bitmap: None,
                tray_icon_cache: HashMap::new(),
                volume_slider_rect: None,
                fmt_title,
                fmt_hero,
                fmt_body,
                fmt_small,
                fmt_small_center,
                fmt_center,
                fmt_center_bold,
                fmt_right,
                swap_chain,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                surface_width: (width + 32) as f32,
                hit_targets: Vec::with_capacity(32),
                cursor_local: None,
                marquee_text: String::new(),
                marquee_offset_px: 0.0,
                marquee_pause_secs: 0.45,
                marquee_last_tick: Instant::now(),
                marquee_overflowing: false,
                last_frame_hash: 0,
            })
        }
    }

    pub fn is_marquee_active(&self) -> bool {
        self.marquee_overflowing
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<NotchAction> {
        for (rect, action) in self.hit_targets.iter().rev() {
            if x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom {
                return Some(*action);
            }
        }
        None
    }

    pub fn volume_slider_rect(&self) -> Option<D2D_RECT_F> {
        self.volume_slider_rect
    }

    unsafe fn sync_cover_bitmap(&mut self, media: &MediaSnapshot) {
        unsafe {
            if self.cover_gen == media.thumbnail_gen {
                return;
            }
            self.cover_gen = media.thumbnail_gen;
            self.cover_bitmap = None;
            if let Some(bytes) = media.thumbnail_bytes.as_ref() {
                if !bytes.is_empty() {
                    self.cover_bitmap =
                        decode_rounded_cover_bitmap(&self.d2d_ctx, bytes, 128, 20.0);
                }
            }
        }
    }

    unsafe fn get_or_upload_tray_icon(&mut self, item: &TrayAppItem) -> Option<&ID2D1Bitmap1> {
        unsafe {
            let needs_upload = match self.tray_icon_cache.get(&item.key) {
                Some((generation, _)) => *generation != item.icon_gen,
                None => true,
            };
            if needs_upload {
                if let Some(pixels) = item.icon_pixels.as_ref() {
                    if pixels.len() == 32 * 32 * 4 {
                        let props = D2D1_BITMAP_PROPERTIES1 {
                            pixelFormat: D2D1_PIXEL_FORMAT {
                                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                            },
                            dpiX: 96.0,
                            dpiY: 96.0,
                            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                            ..Default::default()
                        };
                        if let Ok(bmp) = self.d2d_ctx.CreateBitmap(
                            D2D_SIZE_U {
                                width: 32,
                                height: 32,
                            },
                            Some(pixels.as_ptr() as *const c_void),
                            32 * 4,
                            &props,
                        ) {
                            self.tray_icon_cache.insert(item.key, (item.icon_gen, bmp));
                        }
                    }
                }
            }
            self.tray_icon_cache.get(&item.key).map(|(_, bmp)| bmp)
        }
    }

    pub fn render_notch_frame(
        &mut self,
        notch_w: f32,
        notch_h: f32,
        expanded: bool,
        state: &NotchRenderState<'_>,
    ) -> windows::core::Result<()> {
        let live_clock = current_clock_hhmmss();
        let hover_idx = state.cursor_local.and_then(|(cx, cy)| {
            self.hit_targets
                .iter()
                .rposition(|(r, _)| cx >= r.left && cx <= r.right && cy >= r.top && cy <= r.bottom)
        });
        let calendar_hover = if state.active_tab == NotchTab::Calendar {
            let notch_left = (self.surface_width - notch_w) * 0.5;
            hovered_calendar_date(state.cursor_local, notch_left + 24.0, 102.0, state.today)
        } else {
            None
        };

        let mut hasher = DefaultHasher::new();
        (notch_w * 4.0).round().to_bits().hash(&mut hasher);
        (notch_h * 4.0).round().to_bits().hash(&mut hasher);
        expanded.hash(&mut hasher);
        state.active_tab.key().hash(&mut hasher);
        state.hidden_tabs.hash(&mut hasher);
        state.today.hash(&mut hasher);
        state.holiday_data_available.hash(&mut hasher);
        for holiday in state.holidays {
            holiday.name.hash(&mut hasher);
            holiday.date.hash(&mut hasher);
            holiday.state_codes.hash(&mut hasher);
        }
        calendar_hover.hash(&mut hasher);
        state.power_menu_open.hash(&mut hasher);
        state.shutdown_confirm.hash(&mut hasher);
        state.restart_confirm.hash(&mut hasher);
        state.tray_panel_open.hash(&mut hasher);
        state.tray_scroll_row.hash(&mut hasher);
        state.tray_items.len().hash(&mut hasher);
        for ti in state.tray_items {
            ti.key.hash(&mut hasher);
            ti.icon_gen.hash(&mut hasher);
        }
        state.volume_pct.hash(&mut hasher);
        state.muted.hash(&mut hasher);
        state.volume_dragging.hash(&mut hasher);
        state.lyrics_enabled.hash(&mut hasher);
        state.taskbar_mode.as_str().hash(&mut hasher);
        state.daily_search_open.hash(&mut hasher);
        state.daily_search_query.hash(&mut hasher);
        state.daily_caret_on.hash(&mut hasher);
        state.media.playing.hash(&mut hasher);
        state.media.title.hash(&mut hasher);
        state.media.artist.hash(&mut hasher);
        state.media.active_lyric.hash(&mut hasher);
        (state.media.position_secs.max(0.0) as u64).hash(&mut hasher);
        (state.media.duration_secs.max(0.0) as u64).hash(&mut hasher);
        state.media.thumbnail_gen.hash(&mut hasher);
        live_clock.hash(&mut hasher);
        state.timer.is_running().hash(&mut hasher);
        state.timer.label().hash(&mut hasher);
        state.scheduler.is_running().hash(&mut hasher);
        state.scheduler.mode_label().hash(&mut hasher);
        state.scheduler.pomodoro_label().hash(&mut hasher);
        state
            .scheduler
            .upcoming_prayer_alert()
            .is_some()
            .hash(&mut hasher);
        state.shelf.file_count().hash(&mut hasher);
        state.shelf.clips().len().hash(&mut hasher);
        state.shelf.clips().first().hash(&mut hasher);
        hover_idx.hash(&mut hasher);
        let frame_hash = hasher.finish();

        let resting = !expanded || notch_h < 130.0;
        let marquee_running = resting
            && state.media.playing
            && !state.media.title.is_empty()
            && self.marquee_overflowing;
        if frame_hash == self.last_frame_hash && !marquee_running && !state.volume_dragging {
            return Ok(());
        }
        self.last_frame_hash = frame_hash;
        self.marquee_overflowing = false;

        self.hit_targets.clear();
        self.volume_slider_rect = None;
        self.cursor_local = state.cursor_local;

        unsafe {
            self.sync_cover_bitmap(state.media);
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            let left = (self.surface_width - notch_w) * 0.5;
            let top = 6.0;
            let right = left + notch_w;
            let bottom = top + notch_h;
            let radius = if notch_h < 60.0 { notch_h * 0.5 } else { 22.0 };

            let rounded = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left,
                    top,
                    right,
                    bottom,
                },
                radiusX: radius,
                radiusY: radius,
            };

            // Obsidian Mica body (#0D1017 @ 94% opacity) + crisp 1px specular border
            self.d2d_ctx
                .FillRoundedRectangle(&rounded, &self.fill_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&rounded, &self.rim_brush, 1.0, None);

            if !expanded || notch_h < 130.0 {
                let has_media = state.media.playing && !state.media.title.is_empty();
                let prayer_soon = state.scheduler.upcoming_prayer_alert();
                let show_mini_cover = has_media && self.cover_bitmap.is_some();

                if show_mini_cover {
                    if let Some(bmp) = &self.cover_bitmap {
                        let cover_y = top + (notch_h - 22.0) * 0.5;
                        let dst = D2D_RECT_F {
                            left: left + 10.0,
                            top: cover_y,
                            right: left + 32.0,
                            bottom: cover_y + 22.0,
                        };
                        self.d2d_ctx.DrawBitmap(
                            bmp,
                            Some(&dst),
                            1.0,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            None,
                            None,
                        );
                        let cover_rr = D2D1_ROUNDED_RECT {
                            rect: dst,
                            radiusX: 5.0,
                            radiusY: 5.0,
                        };
                        self.d2d_ctx
                            .DrawRoundedRectangle(&cover_rr, &self.rim_brush, 1.0, None);
                    }
                } else {
                    let dot_y = top + (notch_h - 6.0) * 0.5;
                    let dot_rect = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: left + 14.0,
                            top: dot_y,
                            right: left + 20.0,
                            bottom: dot_y + 6.0,
                        },
                        radiusX: 3.0,
                        radiusY: 3.0,
                    };
                    let dot_brush =
                        if has_media || state.scheduler.is_running() || state.timer.is_running() {
                            &self.live_dot_brush
                        } else if prayer_soon.is_some() {
                            &self.amber_brush
                        } else {
                            &self.accent_brush
                        };
                    self.d2d_ctx.FillRoundedRectangle(&dot_rect, dot_brush);
                }

                let live_clock = current_clock_hhmmss();
                let right_readout = if state.timer.is_running() {
                    state.timer.label()
                } else if state.scheduler.is_running() {
                    state.scheduler.pomodoro_label()
                } else {
                    live_clock.as_str()
                };

                if has_media {
                    let clip_rect = D2D_RECT_F {
                        left: if show_mini_cover {
                            left + 38.0
                        } else {
                            left + 26.0
                        },
                        top,
                        right: right - 82.0,
                        bottom,
                    };
                    self.draw_marquee_text(&state.media.title, clip_rect);
                    self.draw_text(
                        right_readout,
                        &self.fmt_right,
                        if state.timer.is_running() || state.scheduler.is_running() {
                            &self.live_dot_brush
                        } else {
                            &self.text_muted
                        },
                        D2D_RECT_F {
                            left: right - 80.0,
                            top,
                            right: right - 14.0,
                            bottom,
                        },
                    );
                } else if state.scheduler.is_running() || state.timer.is_running() {
                    let mode_txt = if state.scheduler.is_running() {
                        state.scheduler.mode_label()
                    } else {
                        "Timer"
                    };
                    self.draw_text(
                        mode_txt,
                        &self.fmt_body,
                        &self.text_primary,
                        D2D_RECT_F {
                            left: left + 28.0,
                            top,
                            right: right - 82.0,
                            bottom,
                        },
                    );
                    self.draw_text(
                        right_readout,
                        &self.fmt_right,
                        &self.live_dot_brush,
                        D2D_RECT_F {
                            left: right - 80.0,
                            top,
                            right: right - 14.0,
                            bottom,
                        },
                    );
                } else if let Some((prayer_name, mins)) = prayer_soon {
                    let label = if mins == 0 {
                        format!("{} Now", prayer_name)
                    } else {
                        format!("{} in {}m", prayer_name, mins)
                    };
                    self.draw_text(
                        &label,
                        &self.fmt_body,
                        &self.amber_brush,
                        D2D_RECT_F {
                            left: left + 28.0,
                            top,
                            right: right - 82.0,
                            bottom,
                        },
                    );
                    self.draw_text(
                        &live_clock,
                        &self.fmt_right,
                        &self.text_muted,
                        D2D_RECT_F {
                            left: right - 80.0,
                            top,
                            right: right - 14.0,
                            bottom,
                        },
                    );
                } else {
                    // Clean minimal clock pill when idle (no "VeloNotch" branding text)
                    self.draw_text(
                        &live_clock,
                        &self.fmt_center_bold,
                        &self.text_primary,
                        D2D_RECT_F {
                            left: left + 22.0,
                            top,
                            right: right - 14.0,
                            bottom,
                        },
                    );
                }
            } else {
                // ── Top Clickable Navigation Bar (Visible Tabs + Search + Tray + Settings + Power) ──
                let visible_count = NotchTab::ALL
                    .iter()
                    .enumerate()
                    .filter(|(idx, _)| !state.hidden_tabs[*idx])
                    .count();
                let tab_y = top + 14.0;
                let tab_h = 26.0;
                let mut cur_x = left + 16.0;
                let tab_w = if visible_count <= 4 {
                    58.0
                } else if visible_count == 5 {
                    54.0
                } else {
                    52.0
                };
                for (idx, tab) in NotchTab::ALL.into_iter().enumerate() {
                    if state.hidden_tabs[idx] {
                        continue;
                    }
                    let rect = D2D_RECT_F {
                        left: cur_x,
                        top: tab_y,
                        right: cur_x + tab_w,
                        bottom: tab_y + tab_h,
                    };
                    let active =
                        !state.power_menu_open && !state.tray_panel_open && state.active_tab == tab;
                    self.draw_button(
                        rect,
                        tab.label(),
                        active,
                        false,
                        NotchAction::SelectTab(tab),
                    );
                    cur_x += tab_w + 4.0;
                }

                // Right-aligned Quick Buttons: (optional Wi-Fi | BT) | Argus | Search | Tray (^) | Settings Gear | Power Menu
                let argus_rect = D2D_RECT_F {
                    left: right - 246.0,
                    top: tab_y,
                    right: right - 192.0,
                    bottom: tab_y + tab_h,
                };
                if cur_x + 68.0 <= argus_rect.left {
                    let wifi_rect = D2D_RECT_F {
                        left: right - 314.0,
                        top: tab_y,
                        right: right - 286.0,
                        bottom: tab_y + tab_h,
                    };
                    self.draw_wifi_icon_button(wifi_rect);

                    let bt_rect = D2D_RECT_F {
                        left: right - 280.0,
                        top: tab_y,
                        right: right - 252.0,
                        bottom: tab_y + tab_h,
                    };
                    self.draw_bluetooth_icon_button(bt_rect);
                }
                self.draw_button(argus_rect, "Argus", false, false, NotchAction::OpenArgus);

                let search_rect = D2D_RECT_F {
                    left: right - 186.0,
                    top: tab_y,
                    right: right - 128.0,
                    bottom: tab_y + tab_h,
                };
                self.draw_button(
                    search_rect,
                    "Search",
                    false,
                    false,
                    NotchAction::OpenLauncher,
                );

                let tray_rect = D2D_RECT_F {
                    left: right - 122.0,
                    top: tab_y,
                    right: right - 88.0,
                    bottom: tab_y + tab_h,
                };
                self.draw_tray_icon_button(
                    tray_rect,
                    state.tray_panel_open,
                    state.tray_items.len(),
                );

                let settings_rect = D2D_RECT_F {
                    left: right - 82.0,
                    top: tab_y,
                    right: right - 52.0,
                    bottom: tab_y + tab_h,
                };
                self.draw_settings_icon_button(settings_rect);

                let power_rect = D2D_RECT_F {
                    left: right - 46.0,
                    top: tab_y,
                    right: right - 16.0,
                    bottom: tab_y + tab_h,
                };
                self.draw_power_icon_button(power_rect, state.power_menu_open);

                // Subtle divider
                let div_rect = D2D_RECT_F {
                    left: left + 16.0,
                    top: top + 48.0,
                    right: right - 16.0,
                    bottom: top + 49.0,
                };
                self.d2d_ctx.FillRectangle(&div_rect, &self.rim_brush);

                let content_top = top + 58.0;
                let content_left = left + 18.0;
                let content_right = right - 18.0;
                let content_bottom = bottom - 16.0;

                if state.power_menu_open {
                    self.render_power_menu(
                        content_left,
                        content_top,
                        content_right,
                        content_bottom,
                        state.shutdown_confirm,
                        state.restart_confirm,
                    );
                } else if state.tray_panel_open {
                    self.render_tray_panel(
                        content_left,
                        content_top,
                        content_right,
                        content_bottom,
                        state.tray_items,
                        state.tray_scroll_row,
                    );
                } else {
                    match state.active_tab {
                        NotchTab::Media => {
                            self.render_media_tab(
                                content_left,
                                content_top,
                                content_right,
                                content_bottom,
                                state.media,
                            );
                        }
                        NotchTab::Focus => {
                            self.render_focus_tab(
                                content_left,
                                content_top,
                                content_right,
                                content_bottom,
                                state.scheduler,
                            );
                        }
                        NotchTab::Timer => {
                            self.render_timer_tab(
                                content_left,
                                content_top,
                                content_right,
                                content_bottom,
                                state.timer,
                            );
                        }
                        NotchTab::Shelf => {
                            self.render_shelf_tab(
                                content_left,
                                content_top,
                                content_right,
                                content_bottom,
                                state.shelf,
                            );
                        }
                        NotchTab::Control => {
                            self.render_control_tab(
                                content_left,
                                content_top,
                                content_right,
                                content_bottom,
                                state,
                            );
                        }
                        NotchTab::Daily => {
                            self.render_daily_tab(
                                content_left,
                                content_top,
                                content_right,
                                content_bottom,
                                state,
                            );
                        }
                        NotchTab::Calendar => {
                            self.render_calendar_tab(
                                content_left,
                                content_top,
                                content_right,
                                content_bottom,
                                state,
                            );
                        }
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

    unsafe fn render_media_tab(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        media: &MediaSnapshot,
    ) {
        unsafe {
            // 68x68 Rounded Album Art Card
            let cover_rect = D2D_RECT_F {
                left,
                top,
                right: left + 68.0,
                bottom: top + 68.0,
            };
            let cover_rr = D2D1_ROUNDED_RECT {
                rect: cover_rect,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            if let Some(bmp) = &self.cover_bitmap {
                self.d2d_ctx.DrawBitmap(
                    bmp,
                    Some(&cover_rect),
                    1.0,
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    None,
                    None,
                );
                self.d2d_ctx
                    .DrawRoundedRectangle(&cover_rr, &self.rim_brush, 1.0, None);
            } else {
                self.d2d_ctx.FillRoundedRectangle(&cover_rr, &self.card_bg);
                self.d2d_ctx
                    .DrawRoundedRectangle(&cover_rr, &self.rim_brush, 1.0, None);
                let note_rect = D2D_RECT_F {
                    left: cover_rect.left + 2.0,
                    top: cover_rect.top,
                    right: cover_rect.right - 2.0,
                    bottom: cover_rect.bottom,
                };
                self.draw_text("♪", &self.fmt_center_bold, &self.accent_brush, note_rect);
            }

            let meta_left = left + 80.0;
            let status = if media.playing {
                format!("{}  ·  Playing", media.source_app)
            } else {
                format!("{}  ·  Paused", media.source_app)
            };
            self.draw_text(
                &status,
                &self.fmt_small,
                if media.playing {
                    &self.live_dot_brush
                } else {
                    &self.accent_brush
                },
                D2D_RECT_F {
                    left: meta_left,
                    top,
                    right: right - 96.0,
                    bottom: top + 18.0,
                },
            );

            let time_str = format!(
                "{} / {}",
                format_mm_ss(media.position_secs),
                format_mm_ss(media.duration_secs)
            );
            self.draw_text(
                &time_str,
                &self.fmt_right,
                &self.text_muted,
                D2D_RECT_F {
                    left: right - 96.0,
                    top,
                    right,
                    bottom: top + 18.0,
                },
            );

            // Title & artist
            self.draw_text(
                &media.title,
                &self.fmt_title,
                &self.text_primary,
                D2D_RECT_F {
                    left: meta_left,
                    top: top + 21.0,
                    right,
                    bottom: top + 45.0,
                },
            );
            let sub = if media.album.is_empty() {
                media.artist.clone()
            } else {
                format!("{} — {}", media.artist, media.album)
            };
            self.draw_text(
                &sub,
                &self.fmt_small,
                &self.text_muted,
                D2D_RECT_F {
                    left: meta_left,
                    top: top + 45.0,
                    right,
                    bottom: top + 65.0,
                },
            );

            // Progress rail
            let progress = if media.duration_secs > 0.5 {
                (media.position_secs / media.duration_secs).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            self.draw_progress_bar(
                left,
                top + 76.0,
                right - left,
                5.0,
                progress,
                &self.accent_brush,
            );

            // Synced lyric pill
            let lyric_box = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left,
                    top: top + 88.0,
                    right,
                    bottom: top + 120.0,
                },
                radiusX: 10.0,
                radiusY: 10.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&lyric_box, &self.card_bg);
            let lyric_txt = if !media.active_lyric.is_empty() {
                format!("♪  {}", media.active_lyric)
            } else if media.playing {
                "♪  Listening for synced lyrics via LRCLIB...".to_string()
            } else {
                "Play Spotify, Edge, or any media app for live SMTC control".to_string()
            };
            self.draw_text(
                &lyric_txt,
                &self.fmt_body,
                if !media.active_lyric.is_empty() {
                    &self.accent_brush
                } else {
                    &self.text_muted
                },
                D2D_RECT_F {
                    left: left + 12.0,
                    top: top + 88.0,
                    right: right - 12.0,
                    bottom: top + 120.0,
                },
            );

            // Clickable SMTC vector transport buttons (Prev | Play/Pause | Next)
            let btn_y = (bottom - 42.0).max(top + 128.0);
            let btn_h = 40.0;
            let side_h = 38.0;
            let side_y = btn_y + 1.0;
            let center_x = (left + right) * 0.5;
            let play_w = 64.0;
            let side_w = 46.0;
            let gap = 14.0;

            let prev_rect = D2D_RECT_F {
                left: center_x - play_w * 0.5 - gap - side_w,
                top: side_y,
                right: center_x - play_w * 0.5 - gap,
                bottom: side_y + side_h,
            };
            let play_rect = D2D_RECT_F {
                left: center_x - play_w * 0.5,
                top: btn_y,
                right: center_x + play_w * 0.5,
                bottom: btn_y + btn_h,
            };
            let next_rect = D2D_RECT_F {
                left: center_x + play_w * 0.5 + gap,
                top: side_y,
                right: center_x + play_w * 0.5 + gap + side_w,
                bottom: side_y + side_h,
            };

            self.draw_prev_button(prev_rect);
            self.draw_play_pause_button(play_rect, media.playing);
            self.draw_next_button(next_rect);
        }
    }

    unsafe fn render_timer_tab(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        timer: &CountdownTimer,
    ) {
        unsafe {
            let presets: [(&str, u64); 5] = [
                ("1m", 60),
                ("5m", 300),
                ("10m", 600),
                ("15m", 900),
                ("30m", 1800),
            ];
            let pill_w = ((right - left) - 32.0) / 5.0;
            for (i, (label, secs)) in presets.iter().enumerate() {
                let x = left + (i as f32) * (pill_w + 8.0);
                let rect = D2D_RECT_F {
                    left: x,
                    top: top + 2.0,
                    right: x + pill_w,
                    bottom: top + 28.0,
                };
                self.draw_button(
                    rect,
                    label,
                    timer.configured_secs() == *secs,
                    false,
                    NotchAction::TimerPreset(*secs),
                );
            }

            // Countdown readout
            self.draw_text(
                timer.label(),
                &self.fmt_hero,
                if timer.is_finished() {
                    &self.amber_brush
                } else {
                    &self.text_primary
                },
                D2D_RECT_F {
                    left,
                    top: top + 38.0,
                    right: left + 180.0,
                    bottom: top + 88.0,
                },
            );

            let status_txt = if timer.is_finished() {
                "Time's Up!"
            } else if timer.is_running() {
                "Countdown · Running"
            } else {
                "Countdown · Ready"
            };
            self.draw_text(
                status_txt,
                &self.fmt_body,
                if timer.is_finished() {
                    &self.amber_brush
                } else if timer.is_running() {
                    &self.live_dot_brush
                } else {
                    &self.text_muted
                },
                D2D_RECT_F {
                    left: left + 186.0,
                    top: top + 38.0,
                    right,
                    bottom: top + 58.0,
                },
            );

            // Quick +/- adjustment pills
            let adjusts: [(&str, i64); 4] =
                [("-1m", -60), ("+1m", 60), ("-10s", -10), ("+10s", 10)];
            let adj_left = left + 186.0;
            let adj_w = ((right - adj_left) - 18.0) / 4.0;
            for (i, (label, delta)) in adjusts.iter().enumerate() {
                let x = adj_left + (i as f32) * (adj_w + 6.0);
                let rect = D2D_RECT_F {
                    left: x,
                    top: top + 62.0,
                    right: x + adj_w,
                    bottom: top + 86.0,
                };
                self.draw_button(rect, label, false, false, NotchAction::TimerAdjust(*delta));
            }

            self.draw_progress_bar(
                left,
                top + 100.0,
                right - left,
                6.0,
                timer.progress_fraction(),
                if timer.is_finished() {
                    &self.amber_brush
                } else if timer.is_running() {
                    &self.live_dot_brush
                } else {
                    &self.accent_brush
                },
            );

            // Start/Pause & Reset buttons
            let btn_y = (bottom - 40.0).max(top + 124.0);
            let btn_h = 36.0;
            let half_w = (right - left - 12.0) * 0.5;
            let toggle_rect = D2D_RECT_F {
                left,
                top: btn_y,
                right: left + half_w,
                bottom: btn_y + btn_h,
            };
            let reset_rect = D2D_RECT_F {
                left: left + half_w + 12.0,
                top: btn_y,
                right,
                bottom: btn_y + btn_h,
            };
            self.draw_button(
                toggle_rect,
                if timer.is_running() {
                    "Pause Timer"
                } else {
                    "Start Timer"
                },
                true,
                true,
                NotchAction::TimerToggle,
            );
            self.draw_button(reset_rect, "Reset", false, false, NotchAction::TimerReset);
        }
    }

    unsafe fn render_focus_tab(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        scheduler: &DailyScheduler,
    ) {
        unsafe {
            let mode_id = scheduler.mode_id();
            let modes: [(&str, u8); 3] = [("Focus", 0), ("Short Break", 1), ("Long Break", 2)];
            let pill_w = ((right - left) - 16.0) / 3.0;
            for (i, (label, id)) in modes.iter().enumerate() {
                let x = left + (i as f32) * (pill_w + 8.0);
                let rect = D2D_RECT_F {
                    left: x,
                    top: top + 2.0,
                    right: x + pill_w,
                    bottom: top + 28.0,
                };
                self.draw_button(
                    rect,
                    label,
                    mode_id == *id,
                    false,
                    NotchAction::FocusMode(*id),
                );
            }

            // Countdown readout & status
            self.draw_text(
                scheduler.pomodoro_label(),
                &self.fmt_hero,
                &self.text_primary,
                D2D_RECT_F {
                    left,
                    top: top + 40.0,
                    right: left + 160.0,
                    bottom: top + 90.0,
                },
            );
            let status_txt = if scheduler.is_running() {
                format!("{}  ·  Running", scheduler.mode_label())
            } else {
                format!("{}  ·  Ready", scheduler.mode_label())
            };
            self.draw_text(
                &status_txt,
                &self.fmt_body,
                if scheduler.is_running() {
                    &self.live_dot_brush
                } else {
                    &self.text_muted
                },
                D2D_RECT_F {
                    left: left + 162.0,
                    top: top + 52.0,
                    right,
                    bottom: top + 78.0,
                },
            );

            self.draw_progress_bar(
                left,
                top + 100.0,
                right - left,
                6.0,
                scheduler.progress_fraction(),
                if scheduler.is_running() {
                    &self.live_dot_brush
                } else {
                    &self.accent_brush
                },
            );

            // Start/Pause & Reset buttons
            let btn_y = (bottom - 40.0).max(top + 124.0);
            let btn_h = 36.0;
            let half_w = (right - left - 12.0) * 0.5;
            let toggle_rect = D2D_RECT_F {
                left,
                top: btn_y,
                right: left + half_w,
                bottom: btn_y + btn_h,
            };
            let reset_rect = D2D_RECT_F {
                left: left + half_w + 12.0,
                top: btn_y,
                right,
                bottom: btn_y + btn_h,
            };
            self.draw_button(
                toggle_rect,
                if scheduler.is_running() {
                    "Pause Timer"
                } else {
                    "Start Focus"
                },
                true,
                true,
                NotchAction::FocusToggle,
            );
            self.draw_button(reset_rect, "Reset", false, false, NotchAction::FocusReset);
        }
    }

    unsafe fn render_shelf_tab(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        shelf: &ShelfAndClipboard,
    ) {
        unsafe {
            let mid = left + (right - left) * 0.5;
            let files = shelf.files();
            let clips = shelf.clips();

            // Column headers + Clear button
            self.draw_text(
                &format!("STAGED FILES ({})", files.len()),
                &self.fmt_small,
                &self.accent_brush,
                D2D_RECT_F {
                    left,
                    top,
                    right: mid - 8.0,
                    bottom: top + 20.0,
                },
            );
            self.draw_text(
                &format!("CLIPBOARD ({})", clips.len()),
                &self.fmt_small,
                &self.live_dot_brush,
                D2D_RECT_F {
                    left: mid + 8.0,
                    top,
                    right: right - 68.0,
                    bottom: top + 20.0,
                },
            );
            self.draw_button(
                D2D_RECT_F {
                    left: right - 60.0,
                    top: top - 2.0,
                    right,
                    bottom: top + 20.0,
                },
                "Clear",
                false,
                false,
                NotchAction::ShelfClear,
            );

            let list_top = top + 26.0;
            let row_h = 30.0;
            let max_rows = (((bottom - list_top) / (row_h + 6.0)).floor() as usize).clamp(1, 4);

            // Left column: dropped files (click to open)
            if files.is_empty() {
                let empty_box = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left,
                        top: list_top,
                        right: mid - 6.0,
                        bottom: bottom - 4.0,
                    },
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                self.d2d_ctx.FillRoundedRectangle(&empty_box, &self.card_bg);
                self.draw_text(
                    "Drag & drop files onto Notch",
                    &self.fmt_center,
                    &self.text_muted,
                    D2D_RECT_F {
                        left: left + 6.0,
                        top: list_top,
                        right: mid - 12.0,
                        bottom: bottom - 4.0,
                    },
                );
            } else {
                for (i, path) in files.iter().take(max_rows).enumerate() {
                    let y = list_top + (i as f32) * (row_h + 6.0);
                    let rect = D2D_RECT_F {
                        left,
                        top: y,
                        right: mid - 6.0,
                        bottom: y + row_h,
                    };
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("File");
                    self.draw_list_row(rect, name, NotchAction::ShelfOpenFile(i));
                }
            }

            // Right column: clipboard history (click to re-copy)
            if clips.is_empty() {
                let empty_box = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: mid + 6.0,
                        top: list_top,
                        right,
                        bottom: bottom - 4.0,
                    },
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                self.d2d_ctx.FillRoundedRectangle(&empty_box, &self.card_bg);
                self.draw_text(
                    "Copy text to capture history",
                    &self.fmt_center,
                    &self.text_muted,
                    D2D_RECT_F {
                        left: mid + 12.0,
                        top: list_top,
                        right: right - 6.0,
                        bottom: bottom - 4.0,
                    },
                );
            } else {
                for (i, clip) in clips.iter().take(max_rows).enumerate() {
                    let y = list_top + (i as f32) * (row_h + 6.0);
                    let rect = D2D_RECT_F {
                        left: mid + 6.0,
                        top: y,
                        right,
                        bottom: y + row_h,
                    };
                    self.draw_list_row(rect, clip, NotchAction::ShelfCopyClip(i));
                }
            }
        }
    }

    unsafe fn render_control_tab(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        state: &NotchRenderState<'_>,
    ) {
        unsafe {
            // Master Audio header + right-aligned percentage
            self.draw_text(
                "Master Volume",
                &self.fmt_body,
                &self.text_primary,
                D2D_RECT_F {
                    left,
                    top,
                    right: right - 120.0,
                    bottom: top + 22.0,
                },
            );
            let vol_readout = if state.muted {
                format!("MUTED ({}%)", state.volume_pct)
            } else {
                format!("{}%", state.volume_pct)
            };
            self.draw_text(
                &vol_readout,
                &self.fmt_right,
                if state.muted {
                    &self.amber_brush
                } else {
                    &self.accent_brush
                },
                D2D_RECT_F {
                    left: right - 120.0,
                    top,
                    right,
                    bottom: top + 22.0,
                },
            );

            // Compact Mute button + wide interactive draggable Volume slider
            self.draw_button(
                D2D_RECT_F {
                    left,
                    top: top + 26.0,
                    right: left + 82.0,
                    bottom: top + 56.0,
                },
                if state.muted { "Unmute" } else { "Mute" },
                state.muted,
                false,
                NotchAction::VolumeMute,
            );

            let slider_left = left + 96.0;
            let slider_right = right - 8.0;
            let slider_w = (slider_right - slider_left).max(60.0);
            let slider_cy = top + 41.0;
            let hit_rect = D2D_RECT_F {
                left: slider_left,
                top: top + 22.0,
                right: slider_right,
                bottom: top + 60.0,
            };
            self.volume_slider_rect = Some(hit_rect);

            let vol_frac = if state.muted {
                0.0
            } else {
                (state.volume_pct as f32 / 100.0).clamp(0.0, 1.0)
            };
            let fill_brush = if state.muted {
                &self.amber_brush
            } else {
                &self.accent_brush
            };
            self.draw_progress_bar(
                slider_left,
                slider_cy - 4.0,
                slider_w,
                8.0,
                vol_frac,
                fill_brush,
            );

            let slider_hovered = state.volume_dragging
                || self.is_hovered(D2D_RECT_F {
                    left: hit_rect.left - 10.0,
                    top: hit_rect.top,
                    right: hit_rect.right + 10.0,
                    bottom: hit_rect.bottom,
                });
            let knob_x = slider_left + slider_w * vol_frac;
            let knob_r = if slider_hovered { 9.5 } else { 8.0 };
            let knob = D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    X: knob_x,
                    Y: slider_cy,
                },
                radiusX: knob_r,
                radiusY: knob_r,
            };
            self.d2d_ctx.FillEllipse(&knob, &self.text_primary);
            self.d2d_ctx.DrawEllipse(&knob, fill_brush, 2.0, None);

            // Connectivity Quick Row: Wi-Fi Selector | Bluetooth Devices
            let conn_y = top + 74.0;
            let conn_h = 48.0;
            let conn_w = ((right - left) - 10.0) * 0.5;
            self.draw_connectivity_card(
                D2D_RECT_F {
                    left,
                    top: conn_y,
                    right: left + conn_w,
                    bottom: conn_y + conn_h,
                },
                "Wi-Fi",
                "Select wireless network",
                true,
                NotchAction::OpenWifi,
            );
            self.draw_connectivity_card(
                D2D_RECT_F {
                    left: left + conn_w + 10.0,
                    top: conn_y,
                    right,
                    bottom: conn_y + conn_h,
                },
                "Bluetooth",
                "Connect & manage devices",
                false,
                NotchAction::OpenBluetooth,
            );

            // Quick Toggles row (Lyrics | Taskbar | Settings | Search)
            let toggle_y = (bottom - 40.0).max(top + 132.0);
            let toggle_h = 40.0;
            let w4 = ((right - left) - 24.0) / 4.0;
            self.draw_button(
                D2D_RECT_F {
                    left,
                    top: toggle_y,
                    right: left + w4,
                    bottom: toggle_y + toggle_h,
                },
                if state.lyrics_enabled {
                    "Lyrics: ON"
                } else {
                    "Lyrics: OFF"
                },
                state.lyrics_enabled,
                false,
                NotchAction::ToggleLyrics,
            );
            self.draw_button(
                D2D_RECT_F {
                    left: left + w4 + 8.0,
                    top: toggle_y,
                    right: left + 2.0 * w4 + 8.0,
                    bottom: toggle_y + toggle_h,
                },
                state.taskbar_mode.button_label(),
                state.taskbar_mode != TaskbarMode::Normal,
                false,
                NotchAction::ToggleTaskbar,
            );
            self.draw_button(
                D2D_RECT_F {
                    left: left + 2.0 * w4 + 16.0,
                    top: toggle_y,
                    right: left + 3.0 * w4 + 16.0,
                    bottom: toggle_y + toggle_h,
                },
                "Settings",
                false,
                false,
                NotchAction::OpenSettings,
            );
            self.draw_button(
                D2D_RECT_F {
                    left: left + 3.0 * w4 + 24.0,
                    top: toggle_y,
                    right,
                    bottom: toggle_y + toggle_h,
                },
                "Search",
                false,
                false,
                NotchAction::OpenLauncher,
            );
        }
    }

    unsafe fn render_daily_tab(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        state: &NotchRenderState<'_>,
    ) {
        unsafe {
            let scheduler = state.scheduler;
            let city = scheduler.city_label();
            let hint = scheduler.status_hint();
            let header_txt = if hint.is_empty() {
                format!("PRAYER TIMES  ·  {}", city)
            } else {
                format!("PRAYER TIMES  ·  {}  ({})", city, hint)
            };
            self.draw_text(
                &header_txt,
                &self.fmt_small,
                &self.accent_brush,
                D2D_RECT_F {
                    left,
                    top,
                    right: right - 144.0,
                    bottom: top + 20.0,
                },
            );

            // Top-right: Alerts toggle pill, Location search icon button, Refresh button
            let alerts_rect = D2D_RECT_F {
                left: right - 138.0,
                top: top - 1.0,
                right: right - 64.0,
                bottom: top + 21.0,
            };
            let alerts_on = scheduler.adhan_alerts_enabled();
            self.draw_button(
                alerts_rect,
                if alerts_on { "Alerts ON" } else { "Alerts OFF" },
                alerts_on,
                false,
                NotchAction::DailyToggleAlerts,
            );

            let search_rect = D2D_RECT_F {
                left: right - 58.0,
                top: top - 1.0,
                right: right - 32.0,
                bottom: top + 21.0,
            };
            let search_hovered = self.is_hovered(search_rect);
            let search_rr = D2D1_ROUNDED_RECT {
                rect: search_rect,
                radiusX: 7.0,
                radiusY: 7.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &search_rr,
                if state.daily_search_open {
                    &self.pill_active_bg
                } else if search_hovered {
                    &self.pill_hover_bg
                } else {
                    &self.pill_bg
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &search_rr,
                if state.daily_search_open {
                    &self.pill_active_rim
                } else {
                    &self.rim_brush
                },
                1.0,
                None,
            );
            let glass_brush = if state.daily_search_open {
                &self.accent_brush
            } else {
                &self.text_primary
            };
            let lens = D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    X: right - 46.5,
                    Y: top + 8.5,
                },
                radiusX: 4.0,
                radiusY: 4.0,
            };
            self.d2d_ctx.DrawEllipse(&lens, glass_brush, 1.3, None);
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F {
                    X: right - 43.5,
                    Y: top + 11.5,
                },
                D2D_POINT_2F {
                    X: right - 40.0,
                    Y: top + 15.0,
                },
                glass_brush,
                1.4,
                None,
            );
            self.hit_targets
                .push((search_rect, NotchAction::DailyToggleSearch));

            let refresh_rect = D2D_RECT_F {
                left: right - 26.0,
                top: top - 1.0,
                right,
                bottom: top + 21.0,
            };
            self.draw_button(refresh_rect, "↻", false, false, NotchAction::DailyRefresh);

            let grid_top = if state.daily_search_open {
                // Inline city search bar (mirrors Weather widget)
                let input_rect = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left,
                        top: top + 26.0,
                        right: right - 70.0,
                        bottom: top + 52.0,
                    },
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&input_rect, &self.card_bg);
                self.d2d_ctx
                    .DrawRoundedRectangle(&input_rect, &self.pill_active_rim, 1.0, None);

                let display = if state.daily_search_query.is_empty() {
                    "City name (e.g. Shah Alam, Jakarta)..."
                } else {
                    state.daily_search_query
                };
                self.draw_text(
                    display,
                    &self.fmt_body,
                    if state.daily_search_query.is_empty() {
                        &self.text_muted
                    } else {
                        &self.text_primary
                    },
                    D2D_RECT_F {
                        left: left + 10.0,
                        top: top + 26.0,
                        right: right - 76.0,
                        bottom: top + 52.0,
                    },
                );
                if state.daily_caret_on {
                    let cw = self.measure_text_width(&self.fmt_body, state.daily_search_query);
                    let cx = (left + 10.0 + cw).min(right - 78.0);
                    self.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            X: cx,
                            Y: top + 31.0,
                        },
                        D2D_POINT_2F {
                            X: cx,
                            Y: top + 47.0,
                        },
                        &self.accent_brush,
                        1.5,
                        None,
                    );
                }

                let find_rect = D2D_RECT_F {
                    left: right - 64.0,
                    top: top + 26.0,
                    right,
                    bottom: top + 52.0,
                };
                self.draw_button(
                    find_rect,
                    "Find",
                    true,
                    true,
                    NotchAction::DailySubmitSearch,
                );
                self.draw_text(
                    "Type any city & press Enter (Esc cancels)",
                    &self.fmt_small,
                    &self.text_muted,
                    D2D_RECT_F {
                        left,
                        top: top + 54.0,
                        right,
                        bottom: top + 70.0,
                    },
                );
                top + 72.0
            } else {
                top + 28.0
            };

            let rows = scheduler.prayer_rows();
            let row_gap = if state.daily_search_open { 2.0 } else { 4.0 };
            let card_h = ((bottom - grid_top - row_gap * 4.0) / 5.0).clamp(18.0, 32.0);

            for (i, row) in rows.iter().take(5).enumerate() {
                let y = grid_top + (i as f32) * (card_h + row_gap);
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left,
                        top: y,
                        right,
                        bottom: y + card_h,
                    },
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                let is_soon = row.is_next && row.mins_until.map(|m| m <= 15).unwrap_or(false);
                if is_soon {
                    self.d2d_ctx.FillRoundedRectangle(&rr, &self.amber_bg);
                    self.d2d_ctx
                        .DrawRoundedRectangle(&rr, &self.amber_rim, 1.0, None);
                } else if row.is_next {
                    self.d2d_ctx.FillRoundedRectangle(&rr, &self.pill_active_bg);
                    self.d2d_ctx
                        .DrawRoundedRectangle(&rr, &self.pill_active_rim, 1.0, None);
                } else {
                    self.d2d_ctx.FillRoundedRectangle(&rr, &self.card_bg);
                }

                let name_txt = if row.is_next {
                    match row.mins_until {
                        Some(0) => format!("{}   ·   NOW", row.name),
                        Some(m) if m < 60 => format!("{}   ·   NEXT (in {}m)", row.name, m),
                        Some(m) => format!("{}   ·   NEXT (in {}h {}m)", row.name, m / 60, m % 60),
                        None => format!("{}   ·   NEXT", row.name),
                    }
                } else {
                    row.name.to_string()
                };
                let name_brush = if is_soon {
                    &self.amber_brush
                } else if row.is_next {
                    &self.accent_brush
                } else {
                    &self.text_primary
                };
                self.draw_text(
                    &name_txt,
                    &self.fmt_body,
                    name_brush,
                    D2D_RECT_F {
                        left: left + 12.0,
                        top: y,
                        right: right - 90.0,
                        bottom: y + card_h,
                    },
                );
                self.draw_text(
                    &row.time,
                    &self.fmt_right,
                    if row.is_next {
                        &self.text_primary
                    } else {
                        &self.text_muted
                    },
                    D2D_RECT_F {
                        left: right - 90.0,
                        top: y,
                        right: right - 12.0,
                        bottom: y + card_h,
                    },
                );
            }
        }
    }

    unsafe fn render_calendar_tab(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        state: &NotchRenderState<'_>,
    ) {
        unsafe {
            let (year, month, day) = state.today;
            let month_names = [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ];
            let month_name = month_names
                .get(month.saturating_sub(1) as usize)
                .copied()
                .unwrap_or("Month");
            let weekday_headers = ["S", "M", "T", "W", "T", "F", "S"];
            let grid_left = left + 6.0;
            let grid_top = top + 38.0;
            let grid_width = 390.0;
            let col_width = grid_width / 7.0;
            let row_height = 29.0;
            let first_weekday = day_of_week(year, month as i32, 1) as u32;
            let days = days_in_month(year, month);
            let hovered_day =
                hovered_calendar_date(state.cursor_local, grid_left, grid_top, state.today)
                    .map(|(_, _, day)| day);
            let hovered_holidays: Vec<&Holiday> = hovered_day
                .map(|date| {
                    let date_key = format!("{year:04}-{month:02}-{date:02}");
                    state
                        .holidays
                        .iter()
                        .filter(|item| item.date == date_key)
                        .collect()
                })
                .unwrap_or_default();

            self.draw_text(
                &format!("{month_name} {year}"),
                &self.fmt_body,
                &self.text_primary,
                D2D_RECT_F {
                    left: grid_left,
                    top,
                    right: grid_left + 180.0,
                    bottom: top + 22.0,
                },
            );
            self.draw_text(
                "PUBLIC HOLIDAYS",
                &self.fmt_small,
                &self.amber_brush,
                D2D_RECT_F {
                    left: left + 416.0,
                    top,
                    right: right - 30.0,
                    bottom: top + 22.0,
                },
            );
            self.draw_year_calendar_icon_button(D2D_RECT_F {
                left: right - 24.0,
                top: top - 1.0,
                right,
                bottom: top + 21.0,
            });

            for (col, label) in weekday_headers.iter().enumerate() {
                let x = grid_left + col as f32 * col_width;
                self.draw_text(
                    label,
                    &self.fmt_small_center,
                    &self.text_muted,
                    D2D_RECT_F {
                        left: x,
                        top: top + 20.0,
                        right: x + col_width,
                        bottom: top + 37.0,
                    },
                );
            }

            for date in 1..=days {
                let slot = first_weekday as usize + date as usize - 1;
                let col = slot % 7;
                let row = slot / 7;
                if row >= 6 {
                    break;
                }
                let x = grid_left + col as f32 * col_width;
                let y = grid_top + row as f32 * row_height;
                let date_key = format!("{year:04}-{month:02}-{date:02}");
                let holiday = state.holidays.iter().any(|item| item.date == date_key);
                let is_today = date == day;
                let cell = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 4.0,
                        top: y + 2.0,
                        right: x + col_width - 4.0,
                        bottom: y + row_height - 2.0,
                    },
                    radiusX: 7.0,
                    radiusY: 7.0,
                };
                if is_today {
                    self.d2d_ctx
                        .FillRoundedRectangle(&cell, &self.pill_active_bg);
                } else if holiday {
                    self.d2d_ctx.FillRoundedRectangle(&cell, &self.amber_bg);
                }
                self.draw_text(
                    &date.to_string(),
                    &self.fmt_center,
                    if is_today {
                        &self.accent_brush
                    } else if holiday {
                        &self.amber_brush
                    } else {
                        &self.text_primary
                    },
                    D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + col_width,
                        bottom: y + row_height,
                    },
                );
                if holiday {
                    let dot = D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            X: x + col_width * 0.5,
                            Y: y + row_height - 3.0,
                        },
                        radiusX: 1.7,
                        radiusY: 1.7,
                    };
                    self.d2d_ctx.FillEllipse(&dot, &self.amber_brush);
                }
            }

            let upcoming: Vec<&Holiday> = state
                .holidays
                .iter()
                .filter(|item| {
                    item.days_from(state.today)
                        .map(|days| (0..=7).contains(&days))
                        .unwrap_or(false)
                })
                .take(6)
                .collect();
            if upcoming.is_empty() && hovered_holidays.is_empty() {
                self.draw_text(
                    if state.holiday_data_available {
                        "No holidays in the next 7 days"
                    } else {
                        "Holiday data unavailable (check connection)"
                    },
                    &self.fmt_small,
                    &self.text_muted,
                    D2D_RECT_F {
                        left: left + 416.0,
                        top: top + 30.0,
                        right,
                        bottom: top + 52.0,
                    },
                );
            } else if hovered_holidays.is_empty() {
                for (idx, item) in upcoming.iter().enumerate() {
                    let y = top + 28.0 + idx as f32 * 34.0;
                    if y + 32.0 > bottom {
                        break;
                    }
                    let (_, h_month, h_day) = parse_date(&item.date).unwrap_or((year, month, 1));
                    let short_month = month_names
                        .get(h_month.saturating_sub(1) as usize)
                        .copied()
                        .and_then(|name| name.get(..3))
                        .unwrap_or("");
                    self.draw_text(
                        &item.name,
                        &self.fmt_small,
                        &self.text_primary,
                        D2D_RECT_F {
                            left: left + 416.0,
                            top: y,
                            right: right - 66.0,
                            bottom: y + 18.0,
                        },
                    );
                    self.draw_text(
                        &format!("{h_day:02} {short_month}"),
                        &self.fmt_right,
                        &self.amber_brush,
                        D2D_RECT_F {
                            left: right - 65.0,
                            top: y,
                            right,
                            bottom: y + 18.0,
                        },
                    );
                    let states = item.state_label();
                    self.draw_text(
                        &states,
                        &self.fmt_small,
                        &self.text_muted,
                        D2D_RECT_F {
                            left: left + 416.0,
                            top: y + 16.0,
                            right,
                            bottom: y + 32.0,
                        },
                    );
                }
            }

            if !hovered_holidays.is_empty() {
                let detail_left = left + 412.0;
                let popup = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: detail_left,
                        top: top + 26.0,
                        right,
                        bottom,
                    },
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                self.d2d_ctx.FillRoundedRectangle(&popup, &self.fill_brush);
                self.d2d_ctx
                    .DrawRoundedRectangle(&popup, &self.amber_rim, 1.0, None);
                let month_label = month_names
                    .get(month.saturating_sub(1) as usize)
                    .copied()
                    .unwrap_or("");
                let date = hovered_day.unwrap_or_default();
                self.draw_text(
                    &format!("{date:02} {month_label}"),
                    &self.fmt_small,
                    &self.amber_brush,
                    D2D_RECT_F {
                        left: detail_left + 8.0,
                        top: top + 29.0,
                        right: right - 8.0,
                        bottom: top + 49.0,
                    },
                );
                for (idx, item) in hovered_holidays.iter().enumerate() {
                    let y = top + 52.0 + idx as f32 * 38.0;
                    if y + 35.0 > bottom - 4.0 {
                        break;
                    }
                    self.draw_text(
                        &item.name,
                        &self.fmt_small,
                        &self.amber_brush,
                        D2D_RECT_F {
                            left: detail_left + 8.0,
                            top: y,
                            right: right - 8.0,
                            bottom: y + 18.0,
                        },
                    );
                    self.draw_text(
                        &item.state_label(),
                        &self.fmt_small,
                        &self.text_muted,
                        D2D_RECT_F {
                            left: detail_left + 8.0,
                            top: y + 17.0,
                            right: right - 8.0,
                            bottom: y + 35.0,
                        },
                    );
                }
            }
        }
    }

    unsafe fn render_power_menu(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        shutdown_confirm: bool,
        restart_confirm: bool,
    ) {
        unsafe {
            self.draw_text(
                "POWER OPTIONS",
                &self.fmt_small,
                &self.rose_brush,
                D2D_RECT_F {
                    left,
                    top,
                    right: left + 160.0,
                    bottom: top + 20.0,
                },
            );
            self.draw_text(
                "Click an action to execute immediately",
                &self.fmt_right,
                &self.text_muted,
                D2D_RECT_F {
                    left: left + 160.0,
                    top,
                    right,
                    bottom: top + 20.0,
                },
            );

            let card_gap = 8.0;
            let exit_bar_h = 44.0;
            let grid_top = top + 24.0;
            let card_w = (right - left - card_gap) * 0.5;
            let card_h =
                ((bottom - grid_top - exit_bar_h - card_gap * 2.0) * 0.5).clamp(44.0, 56.0);

            let sleep_rect = D2D_RECT_F {
                left,
                top: grid_top,
                right: left + card_w,
                bottom: grid_top + card_h,
            };
            let hib_rect = D2D_RECT_F {
                left: left + card_w + card_gap,
                top: grid_top,
                right,
                bottom: grid_top + card_h,
            };
            let switch_rect = D2D_RECT_F {
                left,
                top: grid_top + card_h + card_gap,
                right: left + card_w,
                bottom: grid_top + 2.0 * card_h + card_gap,
            };
            let shut_rect = D2D_RECT_F {
                left: left + card_w + card_gap,
                top: grid_top + card_h + card_gap,
                right,
                bottom: grid_top + 2.0 * card_h + card_gap,
            };
            let exit_top = grid_top + 2.0 * card_h + card_gap * 2.0;
            let restart_rect = D2D_RECT_F {
                left,
                top: exit_top,
                right: left + (right - left - card_gap) * 0.5,
                bottom: (exit_top + exit_bar_h).min(bottom),
            };
            let exit_rect = D2D_RECT_F {
                left: restart_rect.right + card_gap,
                top: exit_top,
                right,
                bottom: (exit_top + exit_bar_h).min(bottom),
            };

            self.draw_power_card(
                sleep_rect,
                "Sleep",
                "Suspend session to RAM",
                0,
                false,
                NotchAction::PowerSleep,
            );
            self.draw_power_card(
                hib_rect,
                "Hibernate",
                "Save state to disk & power off",
                1,
                false,
                NotchAction::PowerHibernate,
            );
            self.draw_power_card(
                switch_rect,
                "Switch User",
                "Return to Windows sign-in screen",
                2,
                false,
                NotchAction::PowerSwitchUser,
            );
            if shutdown_confirm {
                self.draw_power_card(
                    shut_rect,
                    "Confirm Shut Down",
                    "Click again to power off now",
                    3,
                    true,
                    NotchAction::PowerShutdown,
                );
            } else {
                self.draw_power_card(
                    shut_rect,
                    "Shut Down",
                    "Close apps & power off PC",
                    3,
                    false,
                    NotchAction::PowerShutdown,
                );
            }

            self.draw_power_card(
                restart_rect,
                if restart_confirm {
                    "Confirm Restart PC"
                } else {
                    "Restart PC"
                },
                if restart_confirm {
                    "Click again to restart"
                } else {
                    "Restart Windows"
                },
                4,
                restart_confirm,
                NotchAction::PowerRestart,
            );
            self.draw_power_card(
                exit_rect,
                "Exit VeloNotch",
                "Quit & restore taskbar",
                5,
                false,
                NotchAction::ExitApp,
            );
        }
    }

    unsafe fn draw_power_card(
        &mut self,
        rect: D2D_RECT_F,
        title: &str,
        subtitle: &str,
        icon_kind: u8,
        danger_active: bool,
        action: NotchAction,
    ) {
        unsafe {
            let hovered = self.is_hovered(rect);
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 12.0,
                radiusY: 12.0,
            };
            if danger_active {
                self.d2d_ctx.FillRoundedRectangle(&rr, &self.rose_bg);
                self.d2d_ctx
                    .DrawRoundedRectangle(&rr, &self.rose_rim, 1.2, None);
            } else {
                self.d2d_ctx.FillRoundedRectangle(
                    &rr,
                    if hovered {
                        &self.pill_hover_bg
                    } else {
                        &self.card_bg
                    },
                );
                let border = if hovered {
                    if icon_kind == 3 || icon_kind == 5 {
                        &self.rose_rim
                    } else {
                        &self.pill_active_rim
                    }
                } else {
                    &self.rim_brush
                };
                self.d2d_ctx.DrawRoundedRectangle(&rr, border, 1.0, None);
            }

            let icx = rect.left + 26.0;
            let icy = (rect.top + rect.bottom) * 0.5;
            let icon_bg = D2D1_ELLIPSE {
                point: D2D_POINT_2F { X: icx, Y: icy },
                radiusX: 15.0,
                radiusY: 15.0,
            };
            self.d2d_ctx.FillEllipse(&icon_bg, &self.pill_bg);

            match icon_kind {
                0 => {
                    // Sleep: crescent moon
                    let outer = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { X: icx, Y: icy },
                        radiusX: 6.5,
                        radiusY: 6.5,
                    };
                    self.d2d_ctx.FillEllipse(&outer, &self.accent_brush);
                    let cut = D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            X: icx + 3.0,
                            Y: icy - 2.2,
                        },
                        radiusX: 5.2,
                        radiusY: 5.2,
                    };
                    self.d2d_ctx.FillEllipse(&cut, &self.fill_brush);
                }
                1 => {
                    // Hibernate: disk/clock ring with dot
                    let ring = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { X: icx, Y: icy },
                        radiusX: 6.5,
                        radiusY: 6.5,
                    };
                    self.d2d_ctx
                        .DrawEllipse(&ring, &self.amber_brush, 1.6, None);
                    let inner = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { X: icx, Y: icy },
                        radiusX: 2.2,
                        radiusY: 2.2,
                    };
                    self.d2d_ctx.FillEllipse(&inner, &self.amber_brush);
                }
                2 => {
                    // Switch User: head & shoulders silhouette
                    let head = D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            X: icx,
                            Y: icy - 3.0,
                        },
                        radiusX: 3.0,
                        radiusY: 3.0,
                    };
                    self.d2d_ctx
                        .DrawEllipse(&head, &self.live_dot_brush, 1.5, None);
                    self.draw_open_arc(
                        icx,
                        icy + 6.5,
                        6.2,
                        std::f32::consts::PI,
                        std::f32::consts::TAU,
                        &self.live_dot_brush,
                        1.5,
                    );
                }
                4 => {
                    // Restart: circular arrow
                    let ring = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { X: icx, Y: icy },
                        radiusX: 6.5,
                        radiusY: 6.5,
                    };
                    self.d2d_ctx
                        .DrawEllipse(&ring, &self.accent_brush, 1.7, None);
                    self.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            X: icx + 2.5,
                            Y: icy - 5.8,
                        },
                        D2D_POINT_2F {
                            X: icx + 7.0,
                            Y: icy - 5.8,
                        },
                        &self.accent_brush,
                        1.7,
                        None,
                    );
                    self.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            X: icx + 7.0,
                            Y: icy - 5.8,
                        },
                        D2D_POINT_2F {
                            X: icx + 5.0,
                            Y: icy - 2.8,
                        },
                        &self.accent_brush,
                        1.7,
                        None,
                    );
                }
                5 => {
                    // Exit VeloNotch
                    self.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            X: icx - 4.0,
                            Y: icy - 4.0,
                        },
                        D2D_POINT_2F {
                            X: icx + 4.0,
                            Y: icy + 4.0,
                        },
                        &self.rose_brush,
                        1.7,
                        None,
                    );
                    self.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            X: icx + 4.0,
                            Y: icy - 4.0,
                        },
                        D2D_POINT_2F {
                            X: icx - 4.0,
                            Y: icy + 4.0,
                        },
                        &self.rose_brush,
                        1.7,
                        None,
                    );
                }
                _ => {
                    // Shut Down: power glyph
                    self.draw_power_glyph(icx, icy, 6.5, &self.rose_brush, 1.7);
                }
            }

            let title_brush = if danger_active {
                &self.rose_brush
            } else {
                &self.text_primary
            };
            let mid_y = (rect.top + rect.bottom) * 0.5;
            self.draw_text(
                title,
                &self.fmt_body,
                title_brush,
                D2D_RECT_F {
                    left: rect.left + 50.0,
                    top: mid_y - 18.0,
                    right: rect.right - 10.0,
                    bottom: mid_y + 1.0,
                },
            );
            self.draw_text(
                subtitle,
                &self.fmt_small,
                &self.text_muted,
                D2D_RECT_F {
                    left: rect.left + 50.0,
                    top: mid_y + 1.0,
                    right: rect.right - 10.0,
                    bottom: mid_y + 18.0,
                },
            );
            self.hit_targets.push((rect, action));
        }
    }

    unsafe fn render_tray_panel(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        items: &[TrayAppItem],
        scroll_row: usize,
    ) {
        unsafe {
            self.draw_text(
                &format!("SYSTEM TRAY ({})", items.len()),
                &self.fmt_small,
                &self.accent_brush,
                D2D_RECT_F {
                    left,
                    top,
                    right: left + 150.0,
                    bottom: top + 20.0,
                },
            );
            self.draw_text(
                "Click: Open  ·  Dbl-Click  ·  Right-Click: Menu",
                &self.fmt_small,
                &self.text_muted,
                D2D_RECT_F {
                    left: left + 132.0,
                    top,
                    right: right - 72.0,
                    bottom: top + 20.0,
                },
            );
            self.draw_button(
                D2D_RECT_F {
                    left: right - 64.0,
                    top: top - 2.0,
                    right,
                    bottom: top + 20.0,
                },
                "Refresh",
                false,
                false,
                NotchAction::TrayRefresh,
            );

            let grid_top = top + 28.0;
            if items.is_empty() {
                let empty_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left,
                        top: grid_top,
                        right,
                        bottom: bottom - 4.0,
                    },
                    radiusX: 12.0,
                    radiusY: 12.0,
                };
                self.d2d_ctx.FillRoundedRectangle(&empty_rr, &self.card_bg);
                self.d2d_ctx
                    .DrawRoundedRectangle(&empty_rr, &self.rim_brush, 1.0, None);
                self.draw_text(
                    "No tray icons captured yet — click Refresh or start a tray app",
                    &self.fmt_center,
                    &self.text_muted,
                    D2D_RECT_F {
                        left: left + 12.0,
                        top: grid_top,
                        right: right - 12.0,
                        bottom: bottom - 4.0,
                    },
                );
                return;
            }

            let total_rows = (items.len() + 1) / 2;
            let max_vis_rows = 4usize;
            let max_scroll = total_rows.saturating_sub(max_vis_rows);
            let eff_scroll = scroll_row.min(max_scroll);

            let col_gap = 8.0;
            let row_gap = 6.0;
            let avail_r = if max_scroll > 0 { right - 10.0 } else { right };
            let col_w = (avail_r - left - col_gap) * 0.5;
            let row_h = ((bottom - grid_top - row_gap * 3.0) / 4.0).clamp(28.0, 36.0);

            let start_idx = eff_scroll * 2;
            let end_idx = (start_idx + max_vis_rows * 2).min(items.len());

            for actual_idx in start_idx..end_idx {
                let rel = actual_idx - start_idx;
                let row = rel / 2;
                let col = rel % 2;
                let x = left + (col as f32) * (col_w + col_gap);
                let y = grid_top + (row as f32) * (row_h + row_gap);
                let card_rect = D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + col_w,
                    bottom: y + row_h,
                };
                let hovered = self.is_hovered(card_rect);
                let rr = D2D1_ROUNDED_RECT {
                    rect: card_rect,
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                self.d2d_ctx.FillRoundedRectangle(
                    &rr,
                    if hovered {
                        &self.pill_hover_bg
                    } else {
                        &self.card_bg
                    },
                );
                self.d2d_ctx.DrawRoundedRectangle(
                    &rr,
                    if hovered {
                        &self.pill_active_rim
                    } else {
                        &self.rim_brush
                    },
                    1.0,
                    None,
                );

                let item = &items[actual_idx];
                let icon_size = 20.0;
                let icon_y = y + (row_h - icon_size) * 0.5;
                let icon_rect = D2D_RECT_F {
                    left: x + 9.0,
                    top: icon_y,
                    right: x + 9.0 + icon_size,
                    bottom: icon_y + icon_size,
                };
                // Clone Rc-equivalent COM wrapper temporarily or upload inside scope
                let has_icon = {
                    let bmp_opt = self.get_or_upload_tray_icon(item).cloned();
                    if let Some(bmp) = bmp_opt {
                        self.d2d_ctx.DrawBitmap(
                            &bmp,
                            Some(&icon_rect),
                            1.0,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            None,
                            None,
                        );
                        true
                    } else {
                        false
                    }
                };
                if !has_icon {
                    let dot = D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            X: x + 19.0,
                            Y: y + row_h * 0.5,
                        },
                        radiusX: 5.0,
                        radiusY: 5.0,
                    };
                    self.d2d_ctx.FillEllipse(&dot, &self.accent_brush);
                }

                self.draw_text(
                    item.display_label(),
                    &self.fmt_body,
                    &self.text_primary,
                    D2D_RECT_F {
                        left: x + 36.0,
                        top: y,
                        right: x + col_w - 8.0,
                        bottom: y + row_h,
                    },
                );
                self.hit_targets
                    .push((card_rect, NotchAction::TrayItem(actual_idx)));
            }

            if max_scroll > 0 {
                let track_h = bottom - grid_top;
                let thumb_h = (track_h * (max_vis_rows as f32 / total_rows as f32)).max(18.0);
                let frac = eff_scroll as f32 / max_scroll as f32;
                let thumb_y = grid_top + (track_h - thumb_h) * frac;
                let bar = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: right - 4.0,
                        top: thumb_y,
                        right,
                        bottom: thumb_y + thumb_h,
                    },
                    radiusX: 2.0,
                    radiusY: 2.0,
                };
                self.d2d_ctx.FillRoundedRectangle(&bar, &self.accent_brush);
            }
        }
    }

    unsafe fn draw_tray_icon_button(&mut self, rect: D2D_RECT_F, active: bool, count: usize) {
        unsafe {
            let hovered = self.is_hovered(rect);
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            if active {
                self.d2d_ctx.FillRoundedRectangle(&rr, &self.pill_active_bg);
                self.d2d_ctx
                    .DrawRoundedRectangle(&rr, &self.pill_active_rim, 1.0, None);
            } else {
                self.d2d_ctx.FillRoundedRectangle(
                    &rr,
                    if hovered {
                        &self.pill_hover_bg
                    } else {
                        &self.pill_bg
                    },
                );
                self.d2d_ctx.DrawRoundedRectangle(
                    &rr,
                    if hovered {
                        &self.pill_active_rim
                    } else {
                        &self.rim_brush
                    },
                    1.0,
                    None,
                );
            }

            let brush = if active || hovered {
                &self.accent_brush
            } else {
                &self.text_primary
            };
            let has_count = count > 0;
            let cx = if has_count {
                rect.left + 11.0
            } else {
                (rect.left + rect.right) * 0.5
            };
            let cy = (rect.top + rect.bottom) * 0.5;
            let chevron = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 0.0,
                radiusY: 0.0,
            };
            let _ = chevron;
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F {
                    X: cx - 4.0,
                    Y: cy + 2.0,
                },
                D2D_POINT_2F { X: cx, Y: cy - 2.5 },
                brush,
                1.6,
                None,
            );
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F { X: cx, Y: cy - 2.5 },
                D2D_POINT_2F {
                    X: cx + 4.0,
                    Y: cy + 2.0,
                },
                brush,
                1.6,
                None,
            );
            if has_count {
                let label = count.min(99).to_string();
                self.draw_text(
                    &label,
                    &self.fmt_center,
                    brush,
                    D2D_RECT_F {
                        left: rect.left + 15.0,
                        top: rect.top,
                        right: rect.right - 3.0,
                        bottom: rect.bottom,
                    },
                );
            }
            self.hit_targets.push((rect, NotchAction::ToggleTrayPanel));
        }
    }

    unsafe fn draw_settings_icon_button(&mut self, rect: D2D_RECT_F) {
        unsafe {
            let hovered = self.is_hovered(rect);
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &rr,
                if hovered {
                    &self.pill_hover_bg
                } else {
                    &self.pill_bg
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &rr,
                if hovered {
                    &self.pill_active_rim
                } else {
                    &self.rim_brush
                },
                1.0,
                None,
            );

            let cx = (rect.left + rect.right) * 0.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            let brush = if hovered {
                &self.accent_brush
            } else {
                &self.text_primary
            };
            let ring = D2D1_ELLIPSE {
                point: D2D_POINT_2F { X: cx, Y: cy },
                radiusX: 4.0,
                radiusY: 4.0,
            };
            self.d2d_ctx.DrawEllipse(&ring, brush, 1.5, None);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (s, c) = ang.sin_cos();
                self.d2d_ctx.DrawLine(
                    D2D_POINT_2F {
                        X: cx + c * 4.5,
                        Y: cy + s * 4.5,
                    },
                    D2D_POINT_2F {
                        X: cx + c * 6.5,
                        Y: cy + s * 6.5,
                    },
                    brush,
                    1.5,
                    None,
                );
            }
            self.hit_targets.push((rect, NotchAction::OpenSettings));
        }
    }

    unsafe fn draw_year_calendar_icon_button(&mut self, rect: D2D_RECT_F) {
        unsafe {
            let hovered = self.is_hovered(rect);
            let button = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 7.0,
                radiusY: 7.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &button,
                if hovered {
                    &self.pill_hover_bg
                } else {
                    &self.pill_bg
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &button,
                if hovered {
                    &self.pill_active_rim
                } else {
                    &self.rim_brush
                },
                1.0,
                None,
            );

            let cx = (rect.left + rect.right) * 0.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            let brush = if hovered {
                &self.accent_brush
            } else {
                &self.text_primary
            };
            let calendar = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 5.5,
                    top: cy - 5.0,
                    right: cx + 5.5,
                    bottom: cy + 5.0,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            };
            self.d2d_ctx
                .DrawRoundedRectangle(&calendar, brush, 1.2, None);
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F {
                    X: cx - 5.0,
                    Y: cy - 1.5,
                },
                D2D_POINT_2F {
                    X: cx + 5.0,
                    Y: cy - 1.5,
                },
                brush,
                1.2,
                None,
            );
            for offset in [-2.5, 2.5] {
                self.d2d_ctx.DrawLine(
                    D2D_POINT_2F {
                        X: cx + offset,
                        Y: cy - 6.0,
                    },
                    D2D_POINT_2F {
                        X: cx + offset,
                        Y: cy - 3.5,
                    },
                    brush,
                    1.2,
                    None,
                );
            }
            self.hit_targets.push((rect, NotchAction::OpenYearCalendar));
        }
    }

    unsafe fn draw_wifi_icon_button(&mut self, rect: D2D_RECT_F) {
        unsafe {
            let hovered = self.is_hovered(rect);
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &rr,
                if hovered {
                    &self.pill_hover_bg
                } else {
                    &self.pill_bg
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &rr,
                if hovered {
                    &self.pill_active_rim
                } else {
                    &self.rim_brush
                },
                1.0,
                None,
            );
            let cx = (rect.left + rect.right) * 0.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            let brush = if hovered {
                &self.accent_brush
            } else {
                &self.text_primary
            };
            self.draw_wifi_glyph(cx, cy, brush);
            self.hit_targets.push((rect, NotchAction::OpenWifi));
        }
    }

    unsafe fn draw_bluetooth_icon_button(&mut self, rect: D2D_RECT_F) {
        unsafe {
            let hovered = self.is_hovered(rect);
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &rr,
                if hovered {
                    &self.pill_hover_bg
                } else {
                    &self.pill_bg
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &rr,
                if hovered {
                    &self.pill_active_rim
                } else {
                    &self.rim_brush
                },
                1.0,
                None,
            );
            let cx = (rect.left + rect.right) * 0.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            let brush = if hovered {
                &self.accent_brush
            } else {
                &self.text_primary
            };
            self.draw_bluetooth_glyph(cx, cy, brush);
            self.hit_targets.push((rect, NotchAction::OpenBluetooth));
        }
    }

    unsafe fn draw_connectivity_card(
        &mut self,
        rect: D2D_RECT_F,
        title: &str,
        subtitle: &str,
        is_wifi: bool,
        action: NotchAction,
    ) {
        unsafe {
            let hovered = self.is_hovered(rect);
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 11.0,
                radiusY: 11.0,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &rr,
                if hovered {
                    &self.pill_hover_bg
                } else {
                    &self.card_bg
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &rr,
                if hovered {
                    &self.pill_active_rim
                } else {
                    &self.rim_brush
                },
                1.0,
                None,
            );

            let icx = rect.left + 24.0;
            let icy = (rect.top + rect.bottom) * 0.5;
            let badge = D2D1_ELLIPSE {
                point: D2D_POINT_2F { X: icx, Y: icy },
                radiusX: 14.0,
                radiusY: 14.0,
            };
            self.d2d_ctx.FillEllipse(
                &badge,
                if hovered {
                    &self.pill_active_bg
                } else {
                    &self.pill_bg
                },
            );
            let icon_brush = if hovered {
                &self.text_primary
            } else {
                &self.accent_brush
            };
            if is_wifi {
                self.draw_wifi_glyph(icx, icy, icon_brush);
            } else {
                self.draw_bluetooth_glyph(icx, icy, icon_brush);
            }

            let mid_y = (rect.top + rect.bottom) * 0.5;
            self.draw_text(
                title,
                &self.fmt_body,
                &self.text_primary,
                D2D_RECT_F {
                    left: rect.left + 46.0,
                    top: mid_y - 16.0,
                    right: rect.right - 10.0,
                    bottom: mid_y + 1.0,
                },
            );
            self.draw_text(
                subtitle,
                &self.fmt_small,
                &self.text_muted,
                D2D_RECT_F {
                    left: rect.left + 46.0,
                    top: mid_y + 1.0,
                    right: rect.right - 10.0,
                    bottom: mid_y + 16.0,
                },
            );
            self.hit_targets.push((rect, action));
        }
    }

    unsafe fn draw_wifi_glyph(&self, cx: f32, cy: f32, brush: &ID2D1SolidColorBrush) {
        unsafe {
            let dot = D2D1_ELLIPSE {
                point: D2D_POINT_2F { X: cx, Y: cy + 4.5 },
                radiusX: 1.4,
                radiusY: 1.4,
            };
            self.d2d_ctx.FillEllipse(&dot, brush);
            for r in [4.2f32, 7.4, 10.6] {
                self.draw_open_arc(cx, cy + 4.5, r, -2.35, -0.79, brush, 1.45);
            }
        }
    }

    unsafe fn draw_bluetooth_glyph(&self, cx: f32, cy: f32, brush: &ID2D1SolidColorBrush) {
        unsafe {
            let top = D2D_POINT_2F { X: cx, Y: cy - 6.0 };
            let bot = D2D_POINT_2F { X: cx, Y: cy + 6.0 };
            let up_r = D2D_POINT_2F {
                X: cx + 4.2,
                Y: cy - 2.6,
            };
            let lo_r = D2D_POINT_2F {
                X: cx + 4.2,
                Y: cy + 2.6,
            };
            let up_l = D2D_POINT_2F {
                X: cx - 3.6,
                Y: cy - 2.6,
            };
            let lo_l = D2D_POINT_2F {
                X: cx - 3.6,
                Y: cy + 2.6,
            };
            self.d2d_ctx.DrawLine(top, bot, brush, 1.4, None);
            self.d2d_ctx.DrawLine(top, up_r, brush, 1.4, None);
            self.d2d_ctx.DrawLine(up_r, lo_l, brush, 1.4, None);
            self.d2d_ctx.DrawLine(up_l, lo_r, brush, 1.4, None);
            self.d2d_ctx.DrawLine(lo_r, bot, brush, 1.4, None);
        }
    }

    unsafe fn draw_power_icon_button(&mut self, rect: D2D_RECT_F, active: bool) {
        unsafe {
            let hovered = self.is_hovered(rect);
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            if active {
                self.d2d_ctx.FillRoundedRectangle(&rr, &self.rose_bg);
                self.d2d_ctx
                    .DrawRoundedRectangle(&rr, &self.rose_rim, 1.0, None);
            } else {
                self.d2d_ctx.FillRoundedRectangle(
                    &rr,
                    if hovered {
                        &self.pill_hover_bg
                    } else {
                        &self.pill_bg
                    },
                );
                self.d2d_ctx.DrawRoundedRectangle(
                    &rr,
                    if hovered {
                        &self.rose_rim
                    } else {
                        &self.rim_brush
                    },
                    1.0,
                    None,
                );
            }

            let cx = (rect.left + rect.right) * 0.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            let brush = if active || hovered {
                &self.rose_brush
            } else {
                &self.text_primary
            };
            self.draw_power_glyph(cx, cy, 5.5, brush, 1.6);
            self.hit_targets.push((rect, NotchAction::TogglePowerMenu));
        }
    }

    unsafe fn draw_power_glyph(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        brush: &ID2D1SolidColorBrush,
        stroke: f32,
    ) {
        unsafe {
            // Open top gap from -128 deg to -52 deg; draw arc across the bottom 284 degrees
            let start = -0.29 * std::f32::consts::PI;
            let end = 1.29 * std::f32::consts::PI;
            self.draw_open_arc(cx, cy + 0.5, radius, start, end, brush, stroke);
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F {
                    X: cx,
                    Y: cy - radius - 1.2,
                },
                D2D_POINT_2F { X: cx, Y: cy + 0.5 },
                brush,
                stroke,
                None,
            );
        }
    }

    unsafe fn draw_open_arc(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        start_rad: f32,
        end_rad: f32,
        brush: &ID2D1SolidColorBrush,
        stroke: f32,
    ) {
        unsafe {
            let steps = 16usize;
            if let Ok(geom) = self.d2d_factory.CreatePathGeometry() {
                let geom: ID2D1PathGeometry = geom.into();
                if let Ok(sink) = geom.Open() {
                    let mut pts = Vec::with_capacity(steps);
                    for i in 0..=steps {
                        let t = i as f32 / steps as f32;
                        let ang = start_rad + (end_rad - start_rad) * t;
                        let pt = D2D_POINT_2F {
                            X: cx + ang.cos() * radius,
                            Y: cy + ang.sin() * radius,
                        };
                        if i == 0 {
                            sink.BeginFigure(pt, D2D1_FIGURE_BEGIN_HOLLOW);
                        } else {
                            pts.push(pt);
                        }
                    }
                    sink.AddLines(&pts);
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    if sink.Close().is_ok() {
                        self.d2d_ctx.DrawGeometry(&geom, brush, stroke, None);
                    }
                }
            }
        }
    }

    fn is_hovered(&self, rect: D2D_RECT_F) -> bool {
        if let Some((cx, cy)) = self.cursor_local {
            cx >= rect.left && cx <= rect.right && cy >= rect.top && cy <= rect.bottom
        } else {
            false
        }
    }

    unsafe fn draw_prev_button(&mut self, rect: D2D_RECT_F) {
        unsafe {
            let hovered = self.is_hovered(rect);
            let radius = (rect.bottom - rect.top) * 0.5;
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &rr,
                if hovered {
                    &self.pill_hover_bg
                } else {
                    &self.pill_bg
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &rr,
                if hovered {
                    &self.pill_active_rim
                } else {
                    &self.rim_brush
                },
                1.0,
                None,
            );

            let cx = (rect.left + rect.right) * 0.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            let bar = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 7.5,
                    top: cy - 5.5,
                    right: cx - 5.0,
                    bottom: cy + 5.5,
                },
                radiusX: 1.0,
                radiusY: 1.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&bar, &self.text_primary);
            self.fill_triangle(
                D2D_POINT_2F { X: cx - 3.5, Y: cy },
                D2D_POINT_2F {
                    X: cx + 6.5,
                    Y: cy - 6.0,
                },
                D2D_POINT_2F {
                    X: cx + 6.5,
                    Y: cy + 6.0,
                },
                &self.text_primary,
            );
            self.hit_targets.push((rect, NotchAction::MediaPrev));
        }
    }

    unsafe fn draw_next_button(&mut self, rect: D2D_RECT_F) {
        unsafe {
            let hovered = self.is_hovered(rect);
            let radius = (rect.bottom - rect.top) * 0.5;
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &rr,
                if hovered {
                    &self.pill_hover_bg
                } else {
                    &self.pill_bg
                },
            );
            self.d2d_ctx.DrawRoundedRectangle(
                &rr,
                if hovered {
                    &self.pill_active_rim
                } else {
                    &self.rim_brush
                },
                1.0,
                None,
            );

            let cx = (rect.left + rect.right) * 0.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            self.fill_triangle(
                D2D_POINT_2F { X: cx + 3.5, Y: cy },
                D2D_POINT_2F {
                    X: cx - 6.5,
                    Y: cy - 6.0,
                },
                D2D_POINT_2F {
                    X: cx - 6.5,
                    Y: cy + 6.0,
                },
                &self.text_primary,
            );
            let bar = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx + 5.0,
                    top: cy - 5.5,
                    right: cx + 7.5,
                    bottom: cy + 5.5,
                },
                radiusX: 1.0,
                radiusY: 1.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&bar, &self.text_primary);
            self.hit_targets.push((rect, NotchAction::MediaNext));
        }
    }

    unsafe fn draw_play_pause_button(&mut self, rect: D2D_RECT_F, playing: bool) {
        unsafe {
            let hovered = self.is_hovered(rect);
            let radius = (rect.bottom - rect.top) * 0.5;
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            self.d2d_ctx.FillRoundedRectangle(
                &rr,
                if hovered {
                    &self.accent_hover_brush
                } else {
                    &self.accent_brush
                },
            );

            let cx = (rect.left + rect.right) * 0.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            if playing {
                let left_bar = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cx - 5.5,
                        top: cy - 6.5,
                        right: cx - 1.5,
                        bottom: cy + 6.5,
                    },
                    radiusX: 1.5,
                    radiusY: 1.5,
                };
                let right_bar = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cx + 1.5,
                        top: cy - 6.5,
                        right: cx + 5.5,
                        bottom: cy + 6.5,
                    },
                    radiusX: 1.5,
                    radiusY: 1.5,
                };
                self.d2d_ctx
                    .FillRoundedRectangle(&left_bar, &self.dark_icon_brush);
                self.d2d_ctx
                    .FillRoundedRectangle(&right_bar, &self.dark_icon_brush);
            } else {
                self.fill_triangle(
                    D2D_POINT_2F { X: cx + 7.0, Y: cy },
                    D2D_POINT_2F {
                        X: cx - 5.0,
                        Y: cy - 7.5,
                    },
                    D2D_POINT_2F {
                        X: cx - 5.0,
                        Y: cy + 7.5,
                    },
                    &self.dark_icon_brush,
                );
            }
            self.hit_targets.push((rect, NotchAction::MediaTogglePlay));
        }
    }

    unsafe fn fill_triangle(
        &self,
        p1: D2D_POINT_2F,
        p2: D2D_POINT_2F,
        p3: D2D_POINT_2F,
        brush: &ID2D1SolidColorBrush,
    ) {
        unsafe {
            if let Ok(geom) = self.d2d_factory.CreatePathGeometry() {
                let geom: ID2D1PathGeometry = geom.into();
                if let Ok(sink) = geom.Open() {
                    sink.BeginFigure(p1, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLines(&[p2, p3]);
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    if sink.Close().is_ok() {
                        self.d2d_ctx.FillGeometry(&geom, brush, None);
                    }
                }
            }
        }
    }

    unsafe fn draw_marquee_text(&mut self, text: &str, clip_rect: D2D_RECT_F) {
        unsafe {
            let now = Instant::now();
            let dt = (now - self.marquee_last_tick)
                .as_secs_f32()
                .clamp(0.0, 0.05);
            self.marquee_last_tick = now;

            if self.marquee_text != text {
                self.marquee_text = text.to_string();
                self.marquee_offset_px = 0.0;
                self.marquee_pause_secs = 0.45;
            }

            let avail_w = (clip_rect.right - clip_rect.left).max(10.0);
            let text_w = self.measure_text_width(&self.fmt_body, text);

            if text_w <= avail_w - 2.0 {
                self.marquee_overflowing = false;
                self.draw_text(text, &self.fmt_body, &self.text_primary, clip_rect);
                return;
            }
            self.marquee_overflowing = true;

            let cycle = text_w + 36.0;
            if self.marquee_pause_secs > 0.0 {
                self.marquee_pause_secs = (self.marquee_pause_secs - dt).max(0.0);
            } else {
                self.marquee_offset_px = (self.marquee_offset_px + 34.0 * dt) % cycle;
            }

            self.d2d_ctx
                .PushAxisAlignedClip(&clip_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            let x1 = clip_rect.left - self.marquee_offset_px;
            let r1 = D2D_RECT_F {
                left: x1,
                top: clip_rect.top,
                right: x1 + text_w + 8.0,
                bottom: clip_rect.bottom,
            };
            self.draw_text(text, &self.fmt_body, &self.text_primary, r1);

            let x2 = x1 + cycle;
            if x2 < clip_rect.right {
                let r2 = D2D_RECT_F {
                    left: x2,
                    top: clip_rect.top,
                    right: x2 + text_w + 8.0,
                    bottom: clip_rect.bottom,
                };
                self.draw_text(text, &self.fmt_body, &self.text_primary, r2);
            }

            self.d2d_ctx.PopAxisAlignedClip();
        }
    }

    unsafe fn measure_text_width(&self, format: &IDWriteTextFormat, text: &str) -> f32 {
        unsafe {
            let wide: Vec<u16> = text.encode_utf16().collect();
            if wide.is_empty() {
                return 0.0;
            }
            if let Ok(layout) = self.dwrite.CreateTextLayout(&wide, format, 10000.0, 40.0) {
                let mut metrics = DWRITE_TEXT_METRICS::default();
                if layout.GetMetrics(&mut metrics).is_ok() {
                    return metrics.widthIncludingTrailingWhitespace;
                }
            }
            (text.chars().count() as f32) * 7.0
        }
    }

    unsafe fn draw_button(
        &mut self,
        rect: D2D_RECT_F,
        label: &str,
        active: bool,
        bold: bool,
        action: NotchAction,
    ) {
        unsafe {
            let hovered = self.is_hovered(rect);
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 10.0,
                radiusY: 10.0,
            };
            if active {
                self.d2d_ctx.FillRoundedRectangle(&rr, &self.pill_active_bg);
                self.d2d_ctx
                    .DrawRoundedRectangle(&rr, &self.pill_active_rim, 1.0, None);
            } else {
                self.d2d_ctx.FillRoundedRectangle(
                    &rr,
                    if hovered {
                        &self.pill_hover_bg
                    } else {
                        &self.pill_bg
                    },
                );
                self.d2d_ctx.DrawRoundedRectangle(
                    &rr,
                    if hovered {
                        &self.pill_active_rim
                    } else {
                        &self.rim_brush
                    },
                    1.0,
                    None,
                );
            }
            let fmt = if bold {
                &self.fmt_center_bold
            } else {
                &self.fmt_center
            };
            let brush = if active {
                &self.accent_brush
            } else {
                &self.text_primary
            };
            self.draw_text(label, fmt, brush, rect);
            self.hit_targets.push((rect, action));
        }
    }

    unsafe fn draw_list_row(&mut self, rect: D2D_RECT_F, text: &str, action: NotchAction) {
        unsafe {
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: 8.0,
                radiusY: 8.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&rr, &self.pill_bg);
            self.d2d_ctx
                .DrawRoundedRectangle(&rr, &self.rim_brush, 1.0, None);
            self.draw_text(
                text,
                &self.fmt_small,
                &self.text_primary,
                D2D_RECT_F {
                    left: rect.left + 10.0,
                    top: rect.top,
                    right: rect.right - 10.0,
                    bottom: rect.bottom,
                },
            );
            self.hit_targets.push((rect, action));
        }
    }

    unsafe fn draw_progress_bar(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        frac: f32,
        fill: &ID2D1SolidColorBrush,
    ) {
        unsafe {
            let bg = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                radiusX: h * 0.5,
                radiusY: h * 0.5,
            };
            self.d2d_ctx.FillRoundedRectangle(&bg, &self.track_bg);
            let fill_w = (w * frac.clamp(0.0, 1.0)).max(0.0);
            if fill_w > 1.5 {
                let fg = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + fill_w.max(h),
                        bottom: y + h,
                    },
                    radiusX: h * 0.5,
                    radiusY: h * 0.5,
                };
                self.d2d_ctx.FillRoundedRectangle(&fg, fill);
            }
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

fn format_mm_ss(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u32;
    format!("{}:{:02}", total / 60, total % 60)
}

unsafe fn decode_rounded_cover_bitmap(
    d2d_ctx: &ID2D1DeviceContext,
    bytes: &[u8],
    out_px: u32,
    corner_radius: f32,
) -> Option<ID2D1Bitmap1> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;

        let mut src_w = 0u32;
        let mut src_h = 0u32;
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        if src_w == 0 || src_h == 0 {
            return None;
        }

        let side = src_w.min(src_h);
        let crop_rect = WICRect {
            X: ((src_w - side) / 2) as i32,
            Y: ((src_h - side) / 2) as i32,
            Width: side as i32,
            Height: side as i32,
        };
        let clipper = factory.CreateBitmapClipper().ok()?;
        clipper.Initialize(&frame, &crop_rect).ok()?;

        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&clipper, out_px, out_px, WICBitmapInterpolationModeFant)
            .ok()?;

        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;

        let stride = out_px * 4;
        let mut pixels = vec![0u8; (stride * out_px) as usize];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut pixels)
            .ok()?;

        // Anti-aliased rounded-square alpha mask (premultiplied BGRA)
        let half = out_px as f32 * 0.5;
        let max_b = half - corner_radius;
        for y in 0..out_px {
            for x in 0..out_px {
                let px = (x as f32 + 0.5 - half).abs();
                let py = (y as f32 + 0.5 - half).abs();
                let dx = (px - max_b).max(0.0);
                let dy = (py - max_b).max(0.0);
                let sdf = (dx * dx + dy * dy).sqrt() - corner_radius;
                if sdf > 0.5 {
                    let idx = ((y * out_px + x) * 4) as usize;
                    pixels[idx] = 0;
                    pixels[idx + 1] = 0;
                    pixels[idx + 2] = 0;
                    pixels[idx + 3] = 0;
                } else if sdf > -0.5 {
                    let cov = (0.5 - sdf).clamp(0.0, 1.0);
                    let idx = ((y * out_px + x) * 4) as usize;
                    pixels[idx] = (pixels[idx] as f32 * cov).round() as u8;
                    pixels[idx + 1] = (pixels[idx + 1] as f32 * cov).round() as u8;
                    pixels[idx + 2] = (pixels[idx + 2] as f32 * cov).round() as u8;
                    pixels[idx + 3] = (pixels[idx + 3] as f32 * cov).round() as u8;
                }
            }
        }

        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        d2d_ctx
            .CreateBitmap(
                D2D_SIZE_U {
                    width: out_px,
                    height: out_px,
                },
                Some(pixels.as_ptr() as *const c_void),
                stride,
                &props,
            )
            .ok()
    }
}
