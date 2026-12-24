use crate::config::{VeloConfig, WeatherConfig, WidgetsConfig};
use crate::gpu::GpuContext;
use crate::holiday::{Holiday, today_local};
use crate::telemetry::{HardwareVitals, PowerMode, TelemetryReader};
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
    ID2D1Device, ID2D1DeviceContext, ID2D1Image, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE,
    DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2,
    IDXGISurface, IDXGISwapChain1,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN,
    VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DefWindowProcW, GetCursorPos, GetForegroundWindow,
    GetSystemMetrics, GetWindowRect, HMENU, HTCAPTION, HTCLIENT, HWND_BOTTOM, HWND_NOTOPMOST,
    HWND_TOP, HWND_TOPMOST, IDC_SIZEWE, LoadCursorW, RegisterClassExW, SM_CXSCREEN,
    SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SendMessageW, SetCursor, SetForegroundWindow, SetWindowPos, ShowWindow,
    WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR, WM_EXITSIZEMOVE, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCLBUTTONDOWN, WM_SETCURSOR,
    WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};
use windows_numerics::Vector2 as D2D_POINT_2F;

const WIDGET_W: i32 = 312;
const NOTES_MIN_W: i32 = 280;
const NOTES_DEFAULT_W: i32 = 420;
const NOTES_MAX_W: i32 = 780;
const WEATHER_H: i32 = 152;
const VITALS_H: i32 = 286;
const CALENDAR_H: i32 = 306;
const FOOTPRINT_H: i32 = 132;
const YEAR_CALENDAR_HEADER_H: f32 = 50.0;
const YEAR_CALENDAR_MARGIN: f32 = 16.0;
const YEAR_CALENDAR_GAP: f32 = 10.0;
const YEAR_CALENDAR_PREV_LEFT: f32 = 14.0;
const YEAR_CALENDAR_PREV_RIGHT: f32 = 38.0;
const YEAR_CALENDAR_NEXT_LEFT: f32 = 274.0;
const YEAR_CALENDAR_NEXT_RIGHT: f32 = 298.0;
const NOTES_MIN_ROWS: usize = 5;
const NOTES_ROW_H: i32 = 21;

fn max_notes_rows_for_screen() -> usize {
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(600);
    let max_card_h = (screen_h - 76).max(320);
    ((max_card_h - 86) / NOTES_ROW_H).max(NOTES_MIN_ROWS as i32) as usize
}

fn calc_notes_rows(visual_row_count: usize) -> usize {
    visual_row_count.clamp(NOTES_MIN_ROWS, max_notes_rows_for_screen())
}

fn calc_notes_height(visual_row_count: usize) -> i32 {
    38 + 10 + (calc_notes_rows(visual_row_count) as i32) * NOTES_ROW_H + 38
}

static WEATHER_WIDGET_HWND: AtomicIsize = AtomicIsize::new(0);
static VITALS_WIDGET_HWND: AtomicIsize = AtomicIsize::new(0);
static CALENDAR_WIDGET_HWND: AtomicIsize = AtomicIsize::new(0);
static YEAR_CALENDAR_HWND: AtomicIsize = AtomicIsize::new(0);
static FOOTPRINT_WIDGET_HWND: AtomicIsize = AtomicIsize::new(0);
static NOTES_WIDGET_HWND: AtomicIsize = AtomicIsize::new(0);
static NOTES_WIDGET_W: AtomicI32 = AtomicI32::new(NOTES_DEFAULT_W);
static NOTES_WIDGET_H: AtomicI32 = AtomicI32::new(191);
static NOTES_RESIZING_W: AtomicBool = AtomicBool::new(false);
static NOTES_RESIZE_START_X: AtomicI32 = AtomicI32::new(0);
static NOTES_RESIZE_START_W: AtomicI32 = AtomicI32::new(NOTES_DEFAULT_W);
static NOTES_DRAG_SELECTING: AtomicBool = AtomicBool::new(false);
static WEATHER_SEARCH_ACTIVE: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone)]
enum WidgetEvent {
    VitalsSetPower(PowerMode),
    WeatherToggleSearch,
    WeatherRefresh,
    YearCalendarClose,
    YearCalendarPreviousYear,
    YearCalendarNextYear,
    WeatherChar(char),
    WeatherBackspace,
    WeatherSubmit,
    WeatherCancel,
    NotesClickBody(f32, f32),
    NotesDragSelect(f32, f32),
    NotesDoubleClickBody(f32, f32),
    NotesResizeWidth(i32),
    NotesPersistWidth,
    NotesAddTask,
    NotesAddNote,
    NotesToggleOnTop,
    NotesCopy { prefer_selection: bool },
    NotesCut,
    NotesSelectAll,
    NotesChar(char),
    NotesBackspace,
    NotesDelete,
    NotesEnter,
    NotesArrowUp { select: bool },
    NotesArrowDown { select: bool },
    NotesArrowLeft { select: bool },
    NotesArrowRight { select: bool },
    NotesHome { select: bool },
    NotesEnd { select: bool },
    NotesToggleBold,
    NotesToggleCheckbox,
    NotesPaste,
    NotesScroll(i32),
    NotesBlur,
}

static WIDGET_EVENTS: OnceLock<Mutex<Vec<WidgetEvent>>> = OnceLock::new();

fn push_widget_event(ev: WidgetEvent) {
    let q = WIDGET_EVENTS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = q.lock() {
        guard.push(ev);
    }
}

fn drain_widget_events() -> Vec<WidgetEvent> {
    let q = WIDGET_EVENTS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = q.lock() {
        std::mem::take(&mut *guard)
    } else {
        Vec::new()
    }
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct LocalSystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(lp_system_time: *mut LocalSystemTime);
}

#[derive(Debug, Clone)]
struct LiveWeatherData {
    city: String,
    location_id: String,
    date: String,
    min_temp_c: f32,
    max_temp_c: f32,
    morning_forecast: String,
    afternoon_forecast: String,
    night_forecast: String,
    active_period: String,
    condition: String,
    active_warning: Option<String>,
    updated_at: String,
    loaded: bool,
    status_hint: String,
}

impl Default for LiveWeatherData {
    fn default() -> Self {
        Self {
            city: "Cyberjaya".to_string(),
            location_id: String::new(),
            date: String::new(),
            min_temp_c: 0.0,
            max_temp_c: 0.0,
            morning_forecast: String::new(),
            afternoon_forecast: String::new(),
            night_forecast: String::new(),
            active_period: "Today".to_string(),
            condition: "Syncing weather...".to_string(),
            active_warning: None,
            updated_at: "MET MY".to_string(),
            loaded: false,
            status_hint: String::new(),
        }
    }
}

#[derive(Deserialize)]
struct MetForecastLocation {
    location_id: Option<String>,
    location_name: Option<String>,
}

#[derive(Deserialize)]
struct MetForecastRecord {
    location: Option<MetForecastLocation>,
    date: Option<String>,
    morning_forecast: Option<String>,
    afternoon_forecast: Option<String>,
    night_forecast: Option<String>,
    summary_forecast: Option<String>,
    min_temp: Option<f32>,
    max_temp: Option<f32>,
}

#[derive(Deserialize)]
struct MetWarningIssue {
    title_en: Option<String>,
    title_bm: Option<String>,
}

#[derive(Deserialize)]
struct MetWarningRecord {
    warning_issue: Option<MetWarningIssue>,
    heading_en: Option<String>,
    heading_bm: Option<String>,
    text_en: Option<String>,
    text_bm: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineKind {
    Note,
    Unchecked,
    Checked,
}

fn parse_note_prefix(line: &str) -> (LineKind, &str) {
    if let Some(rest) = line
        .strip_prefix("[x] ")
        .or_else(|| line.strip_prefix("[X] "))
    {
        (LineKind::Checked, rest)
    } else if let Some(rest) = line.strip_prefix("[ ] ") {
        (LineKind::Unchecked, rest)
    } else {
        (LineKind::Note, line)
    }
}

fn compose_note_prefix(kind: LineKind, text: &str) -> String {
    match kind {
        LineKind::Note => text.to_string(),
        LineKind::Unchecked => format!("[ ] {}", text),
        LineKind::Checked => format!("[x] {}", text),
    }
}

#[derive(Debug, Clone)]
struct NoteLine {
    kind: LineKind,
    text: String,
    /// Sorted, non-overlapping half-open character ranges `[start, end)` rendered in bold
    bold_ranges: Vec<(usize, usize)>,
}

impl NoteLine {
    fn from_raw(raw: &str) -> Self {
        let (kind, rest) = parse_note_prefix(raw);
        let mut text = String::with_capacity(rest.len());
        let mut bold_ranges = Vec::new();
        let mut rem = rest;
        let mut bold_start: Option<usize> = None;
        let mut char_pos = 0usize;

        while !rem.is_empty() {
            if let Some(after_open) = rem.strip_prefix("**") {
                if let Some(start_c) = bold_start {
                    if char_pos > start_c {
                        bold_ranges.push((start_c, char_pos));
                    }
                    bold_start = None;
                    rem = after_open;
                    continue;
                } else if after_open.contains("**") {
                    bold_start = Some(char_pos);
                    rem = after_open;
                    continue;
                }
            }
            let Some(ch) = rem.chars().next() else {
                break;
            };
            text.push(ch);
            char_pos += 1;
            rem = &rem[ch.len_utf8()..];
        }

        let mut line = Self {
            kind,
            text,
            bold_ranges,
        };
        line.normalize_bold();
        line
    }

    fn to_raw(&self) -> String {
        let mut norm = self.clone();
        norm.normalize_bold();
        let mut out = String::with_capacity(norm.text.len() + norm.bold_ranges.len() * 4);
        for (idx, ch) in norm.text.chars().enumerate() {
            if norm.bold_ranges.iter().any(|&(s, _)| s == idx) {
                out.push_str("**");
            }
            out.push(ch);
            if norm.bold_ranges.iter().any(|&(_, e)| e == idx + 1) {
                out.push_str("**");
            }
        }
        compose_note_prefix(norm.kind, &out)
    }

    fn normalize_bold(&mut self) {
        let max_len = self.text.chars().count();
        for (s, e) in &mut self.bold_ranges {
            *s = (*s).min(max_len);
            *e = (*e).min(max_len);
        }
        self.bold_ranges.retain(|&(s, e)| s < e);
        self.bold_ranges.sort_by_key(|&(s, e)| (s, e));
        let mut merged: Vec<(usize, usize)> = Vec::with_capacity(self.bold_ranges.len());
        for (s, e) in self.bold_ranges.drain(..) {
            if let Some(last) = merged.last_mut() {
                if s <= last.1 {
                    last.1 = last.1.max(e);
                    continue;
                }
            }
            merged.push((s, e));
        }
        self.bold_ranges = merged;
    }

    fn is_bold_at(&self, col: usize) -> bool {
        self.bold_ranges
            .iter()
            .any(|&(s, e)| (s <= col && col < e) || (col > 0 && s <= col - 1 && col - 1 < e))
    }

    fn word_bounds_at(&self, col: usize) -> Option<(usize, usize)> {
        let chars: Vec<char> = self.text.chars().collect();
        if chars.is_empty() {
            return None;
        }
        let anchor = if col < chars.len() && !chars[col].is_whitespace() {
            col
        } else if col > 0 && !chars[col - 1].is_whitespace() {
            col - 1
        } else {
            return None;
        };
        let mut start = anchor;
        while start > 0 && !chars[start - 1].is_whitespace() {
            start -= 1;
        }
        let mut end = anchor + 1;
        while end < chars.len() && !chars[end].is_whitespace() {
            end += 1;
        }
        Some((start, end))
    }

    fn toggle_bold_range(&mut self, start: usize, end: usize) -> bool {
        if start >= end {
            return false;
        }
        let already_bold = self
            .bold_ranges
            .iter()
            .any(|&(s, e)| s <= start && end <= e);
        if already_bold {
            let mut next = Vec::with_capacity(self.bold_ranges.len() + 1);
            for &(s, e) in &self.bold_ranges {
                if e <= start || s >= end {
                    next.push((s, e));
                } else {
                    if s < start {
                        next.push((s, start));
                    }
                    if end < e {
                        next.push((end, e));
                    }
                }
            }
            self.bold_ranges = next;
            self.normalize_bold();
            false
        } else {
            self.bold_ranges.push((start, end));
            self.normalize_bold();
            true
        }
    }

    fn insert_char(&mut self, col: usize, ch: char, typing_bold: bool) {
        let byte_idx = char_to_byte_idx(&self.text, col);
        self.text.insert(byte_idx, ch);
        for (s, e) in &mut self.bold_ranges {
            if *s >= col {
                *s += 1;
                *e += 1;
            } else if *s < col && col < *e {
                *e += 1;
            }
        }
        if typing_bold {
            self.bold_ranges.push((col, col + 1));
        }
        self.normalize_bold();
    }

    fn remove_char_at(&mut self, col: usize) {
        let len = self.text.chars().count();
        if col >= len {
            return;
        }
        let start = char_to_byte_idx(&self.text, col);
        let end = char_to_byte_idx(&self.text, col + 1);
        self.text.replace_range(start..end, "");
        for (s, e) in &mut self.bold_ranges {
            if *s > col {
                *s -= 1;
            }
            if *e > col {
                *e -= 1;
            }
        }
        self.normalize_bold();
    }

    fn split_at(&mut self, col: usize) -> Self {
        let split_byte = char_to_byte_idx(&self.text, col);
        let right_text = self.text[split_byte..].to_string();
        self.text.truncate(split_byte);

        let mut left_bold = Vec::new();
        let mut right_bold = Vec::new();
        for &(s, e) in &self.bold_ranges {
            if s < col {
                left_bold.push((s, e.min(col)));
            }
            if e > col {
                right_bold.push((s.saturating_sub(col), e - col));
            }
        }
        self.bold_ranges = left_bold;
        self.normalize_bold();

        let next_kind = if self.kind != LineKind::Note {
            LineKind::Unchecked
        } else {
            LineKind::Note
        };
        let mut right = Self {
            kind: next_kind,
            text: right_text,
            bold_ranges: right_bold,
        };
        right.normalize_bold();
        right
    }

    fn append_from(&mut self, other: &Self) {
        let offset = self.text.chars().count();
        self.text.push_str(&other.text);
        for &(s, e) in &other.bold_ranges {
            self.bold_ranges.push((s + offset, e + offset));
        }
        self.normalize_bold();
    }
}

fn slice_bold_spans(
    bold_ranges: &[(usize, usize)],
    c_start: usize,
    c_end: usize,
) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for &(bs, be) in bold_ranges {
        let lo = bs.max(c_start);
        let hi = be.min(c_end);
        if lo < hi {
            out.push((lo - c_start, hi - c_start));
        }
    }
    out
}

#[derive(Debug, Clone)]
struct VisualNoteRow {
    line_idx: usize,
    kind: LineKind,
    is_first_wrap: bool,
    char_start: usize,
    char_end: usize,
    text: String,
    bold_spans: Vec<(usize, usize)>,
    text_left: f32,
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn wrap_note_line(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    txt: &str,
    bold_ranges: &[(usize, usize)],
    max_w: f32,
) -> Vec<(usize, usize)> {
    let total_chars = txt.chars().count();
    if total_chars == 0 {
        return vec![(0, 0)];
    }
    let chars: Vec<char> = txt.chars().collect();
    let mut out = Vec::new();
    let mut start = 0usize;

    while start < total_chars {
        let start_byte = char_to_byte_idx(txt, start);
        let rem_bold = slice_bold_spans(bold_ranges, start, total_chars);
        if measure_styled_width(dwrite, fmt, &txt[start_byte..], &rem_bold) <= max_w {
            out.push((start, total_chars));
            break;
        }

        let mut lo = start + 1;
        let mut hi = total_chars;
        let mut fit = start + 1;
        while lo <= hi {
            let mid = (lo + hi) / 2;
            let end_byte = char_to_byte_idx(txt, mid);
            let sub_bold = slice_bold_spans(bold_ranges, start, mid);
            if measure_styled_width(dwrite, fmt, &txt[start_byte..end_byte], &sub_bold) <= max_w {
                fit = mid;
                lo = mid + 1;
            } else {
                if mid == 0 {
                    break;
                }
                hi = mid - 1;
            }
        }

        let mut split = fit.max(start + 1);
        for i in (start + 1..fit).rev() {
            if chars[i] == ' ' || chars[i] == '\t' {
                split = i + 1;
                break;
            }
        }
        out.push((start, split));
        start = split;
    }

    if out.is_empty() {
        out.push((0, 0));
    }
    out
}

fn build_visual_note_rows(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    lines: &[NoteLine],
    card_w: f32,
) -> Vec<VisualNoteRow> {
    let mut rows = Vec::with_capacity(lines.len().max(1));
    for (line_idx, line) in lines.iter().enumerate() {
        let txt = line.text.as_str();
        let text_left: f32 = if line.kind != LineKind::Note {
            42.0
        } else {
            22.0
        };
        let max_w = ((card_w - 40.0) - text_left).max(60.0);
        let spans = wrap_note_line(dwrite, fmt, txt, &line.bold_ranges, max_w);
        for (wrap_idx, (c_start, c_end)) in spans.into_iter().enumerate() {
            let b_start = char_to_byte_idx(txt, c_start);
            let b_end = char_to_byte_idx(txt, c_end);
            rows.push(VisualNoteRow {
                line_idx,
                kind: line.kind,
                is_first_wrap: wrap_idx == 0,
                char_start: c_start,
                char_end: c_end,
                text: txt[b_start..b_end].to_string(),
                bold_spans: slice_bold_spans(&line.bold_ranges, c_start, c_end),
                text_left,
            });
        }
    }
    if rows.is_empty() {
        rows.push(VisualNoteRow {
            line_idx: 0,
            kind: LineKind::Note,
            is_first_wrap: true,
            char_start: 0,
            char_end: 0,
            text: String::new(),
            bold_spans: Vec::new(),
            text_left: 22.0,
        });
    }
    rows
}

fn cursor_visual_row_index(
    visual_rows: &[VisualNoteRow],
    cursor_line: usize,
    cursor_col: usize,
) -> usize {
    let mut fallback: Option<usize> = None;
    for (idx, r) in visual_rows.iter().enumerate() {
        if r.line_idx == cursor_line {
            fallback = Some(idx);
            if cursor_col >= r.char_start && cursor_col < r.char_end {
                return idx;
            }
        }
    }
    fallback.unwrap_or(0)
}

struct WidgetPalette {
    bg: ID2D1SolidColorBrush,
    rim: ID2D1SolidColorBrush,
    rim_active: ID2D1SolidColorBrush,
    subcard_bg: ID2D1SolidColorBrush,
    subcard_rim: ID2D1SolidColorBrush,
    divider: ID2D1SolidColorBrush,
    seg_active: ID2D1SolidColorBrush,
    accent: ID2D1SolidColorBrush,
    emerald: ID2D1SolidColorBrush,
    amber: ID2D1SolidColorBrush,
    rose: ID2D1SolidColorBrush,
    text_primary: ID2D1SolidColorBrush,
    text_secondary: ID2D1SolidColorBrush,
    text_muted: ID2D1SolidColorBrush,
    text_dim: ID2D1SolidColorBrush,
    track_bg: ID2D1SolidColorBrush,
    pill_bg: ID2D1SolidColorBrush,
}

struct WidgetFonts {
    kicker: IDWriteTextFormat,
    kicker_right: IDWriteTextFormat,
    title: IDWriteTextFormat,
    hero: IDWriteTextFormat,
    med_hero: IDWriteTextFormat,
    body: IDWriteTextFormat,
    body_bold: IDWriteTextFormat,
    small: IDWriteTextFormat,
    small_right: IDWriteTextFormat,
    small_center: IDWriteTextFormat,
    mono: IDWriteTextFormat,
    mono_bold: IDWriteTextFormat,
    mono_right: IDWriteTextFormat,
    mono_center: IDWriteTextFormat,
    cal_head: IDWriteTextFormat,
    cal_cell: IDWriteTextFormat,
}

struct WidgetSurface {
    hwnd: HWND,
    width: f32,
    height: f32,
    visible: bool,
    swap_chain: IDXGISwapChain1,
    d2d_ctx: ID2D1DeviceContext,
    palette: WidgetPalette,
    _dcomp_target: IDCompositionTarget,
    dcomp_visual: IDCompositionVisual,
}

/// Manages all 5 native draggable Windows 11 desktop widgets using ONE shared GPU device
/// (Direct3D 11 + Direct2D + DirectWrite + DirectComposition) so total RAM stays minimal.
pub struct DesktopWidgetsManager {
    weather_card: WidgetSurface,
    vitals_card: WidgetSurface,
    calendar_card: WidgetSurface,
    calendar_hover: Option<(i32, u32, u32)>,
    year_calendar_card: WidgetSurface,
    year_calendar_hover: Option<(i32, u32, u32)>,
    year_calendar_year: i32,
    footprint_card: WidgetSurface,
    notes_card: WidgetSurface,
    fonts: WidgetFonts,
    dwrite: IDWriteFactory,
    dcomp_device: IDCompositionDevice,
    always_on_top: bool,
    notes_always_on_top: bool,
    telemetry: TelemetryReader,
    last_vitals: HardwareVitals,
    weather_state: Arc<Mutex<LiveWeatherData>>,
    weather_search_open: bool,
    weather_search_query: String,
    notes_lines: Vec<NoteLine>,
    notes_mtime: Option<SystemTime>,
    notes_editing: bool,
    notes_cursor_line: usize,
    notes_cursor_col: usize,
    notes_sel_anchor: Option<(usize, usize)>,
    notes_typing_bold: bool,
    notes_scroll: usize,
    notes_copied_until: Option<Instant>,
    caret_epoch: Instant,
    last_render: Instant,
    last_caret_render: Instant,
    dirty: bool,
}

impl DesktopWidgetsManager {
    pub fn new(
        gpu: &GpuContext,
        cfg: &WidgetsConfig,
        weather_cfg: &WeatherConfig,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("VeloNotchWidgetCardClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(widget_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let fonts = create_fonts(&gpu.dwrite)?;

            let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
            let screen_h = GetSystemMetrics(SM_CYSCREEN).max(600);

            // Neat, non-overlapping desktop layout framed between the Top Notch and Bottom Dock
            let left_x = 28;
            let right_x = (screen_w - WIDGET_W - 28).max(left_x + WIDGET_W + 24);

            let notes_w = cfg.scratchpad_width.clamp(NOTES_MIN_W, NOTES_MAX_W);
            NOTES_WIDGET_W.store(notes_w, Ordering::SeqCst);

            let (notes_lines, notes_mtime) = read_notes_file();
            let initial_visual_rows =
                build_visual_note_rows(&gpu.dwrite, &fonts.body, &notes_lines, notes_w as f32);
            let initial_notes_h = calc_notes_height(initial_visual_rows.len());
            NOTES_WIDGET_H.store(initial_notes_h, Ordering::SeqCst);

            let (wx, wy) = clamp_pos(
                cfg.positions.weather,
                left_x,
                76,
                WIDGET_W,
                WEATHER_H,
                screen_w,
                screen_h,
            );
            let (vx, vy) = clamp_pos(
                cfg.positions.system_vitals,
                left_x,
                76 + WEATHER_H + 14,
                WIDGET_W,
                VITALS_H,
                screen_w,
                screen_h,
            );
            let (fx, fy) = clamp_pos(
                cfg.positions.resource_footprint,
                left_x,
                76 + WEATHER_H + VITALS_H + 28,
                WIDGET_W,
                FOOTPRINT_H,
                screen_w,
                screen_h,
            );
            let (cx, cy) = clamp_pos(
                cfg.positions.calendar_agenda,
                right_x,
                76,
                WIDGET_W,
                CALENDAR_H,
                screen_w,
                screen_h,
            );
            let notes_right_x = (screen_w - notes_w - 28).max(left_x + WIDGET_W + 24);
            let (nx, ny) = clamp_pos(
                cfg.positions.scratchpad_notes,
                notes_right_x,
                76 + CALENDAR_H + 14,
                notes_w,
                initial_notes_h,
                screen_w,
                screen_h,
            );

            let weather_card = create_surface(
                hinstance,
                class_name,
                &gpu.dxgi_device,
                &gpu.dxgi_factory,
                &gpu.d2d_device,
                &gpu.dcomp_device,
                w!("VeloNotch Weather"),
                wx,
                wy,
                WIDGET_W,
                WEATHER_H,
                cfg.weather,
                cfg.always_on_top,
            )?;
            let vitals_card = create_surface(
                hinstance,
                class_name,
                &gpu.dxgi_device,
                &gpu.dxgi_factory,
                &gpu.d2d_device,
                &gpu.dcomp_device,
                w!("VeloNotch Vitals"),
                vx,
                vy,
                WIDGET_W,
                VITALS_H,
                cfg.system_vitals,
                cfg.always_on_top,
            )?;
            let calendar_card = create_surface(
                hinstance,
                class_name,
                &gpu.dxgi_device,
                &gpu.dxgi_factory,
                &gpu.d2d_device,
                &gpu.dcomp_device,
                w!("VeloNotch Calendar"),
                cx,
                cy,
                WIDGET_W,
                CALENDAR_H,
                cfg.calendar_agenda,
                cfg.always_on_top,
            )?;
            let year_calendar_w = (screen_w - 40).clamp(720, 1200);
            let year_calendar_h = (screen_h - 50).clamp(520, 820);
            let year_calendar_card = create_surface(
                hinstance,
                class_name,
                &gpu.dxgi_device,
                &gpu.dxgi_factory,
                &gpu.d2d_device,
                &gpu.dcomp_device,
                w!("VeloNotch Year Calendar"),
                (screen_w - year_calendar_w) / 2,
                (screen_h - year_calendar_h) / 2,
                year_calendar_w,
                year_calendar_h,
                false,
                cfg.always_on_top,
            )?;
            let footprint_card = create_surface(
                hinstance,
                class_name,
                &gpu.dxgi_device,
                &gpu.dxgi_factory,
                &gpu.d2d_device,
                &gpu.dcomp_device,
                w!("VeloNotch Footprint"),
                fx,
                fy,
                WIDGET_W,
                FOOTPRINT_H,
                cfg.resource_footprint,
                cfg.always_on_top,
            )?;
            let notes_on_top = cfg.scratchpad_always_on_top || cfg.always_on_top;
            let notes_card = create_surface(
                hinstance,
                class_name,
                &gpu.dxgi_device,
                &gpu.dxgi_factory,
                &gpu.d2d_device,
                &gpu.dcomp_device,
                w!("VeloNotch Notes"),
                nx,
                ny,
                notes_w,
                initial_notes_h,
                cfg.scratchpad_notes,
                notes_on_top,
            )?;

            WEATHER_WIDGET_HWND.store(weather_card.hwnd.0 as isize, Ordering::SeqCst);
            VITALS_WIDGET_HWND.store(vitals_card.hwnd.0 as isize, Ordering::SeqCst);
            CALENDAR_WIDGET_HWND.store(calendar_card.hwnd.0 as isize, Ordering::SeqCst);
            YEAR_CALENDAR_HWND.store(year_calendar_card.hwnd.0 as isize, Ordering::SeqCst);
            FOOTPRINT_WIDGET_HWND.store(footprint_card.hwnd.0 as isize, Ordering::SeqCst);
            NOTES_WIDGET_HWND.store(notes_card.hwnd.0 as isize, Ordering::SeqCst);
            gpu.dcomp_device.Commit()?;

            let weather_state = Arc::new(Mutex::new(LiveWeatherData {
                city: weather_cfg.city.clone(),
                location_id: weather_cfg.location_id.clone(),
                ..LiveWeatherData::default()
            }));
            spawn_weather_worker(weather_state.clone());

            let mut telemetry = TelemetryReader::new();
            let last_vitals = telemetry.sample();

            Ok(Self {
                weather_card,
                vitals_card,
                calendar_card,
                calendar_hover: None,
                year_calendar_card,
                year_calendar_hover: None,
                year_calendar_year: today_local().0,
                footprint_card,
                notes_card,
                fonts,
                dwrite: gpu.dwrite.clone(),
                dcomp_device: gpu.dcomp_device.clone(),
                always_on_top: cfg.always_on_top,
                notes_always_on_top: notes_on_top,
                telemetry,
                last_vitals,
                weather_state,
                weather_search_open: false,
                weather_search_query: String::new(),
                notes_lines,
                notes_mtime,
                notes_editing: false,
                notes_cursor_line: 0,
                notes_cursor_col: 0,
                notes_sel_anchor: None,
                notes_typing_bold: false,
                notes_scroll: 0,
                notes_copied_until: None,
                caret_epoch: Instant::now(),
                last_render: Instant::now() - Duration::from_secs(5),
                last_caret_render: Instant::now(),
                dirty: true,
            })
        }
    }

    pub fn visibility_flags(&self) -> (bool, bool, bool, bool, bool, bool) {
        (
            self.weather_card.visible,
            self.vitals_card.visible,
            self.calendar_card.visible,
            self.footprint_card.visible,
            self.notes_card.visible,
            self.always_on_top,
        )
    }

    pub fn toggle_weather(&mut self) {
        self.weather_card
            .set_visible(!self.weather_card.visible, self.always_on_top);
        self.dirty = true;
    }

    pub fn toggle_vitals(&mut self) {
        self.vitals_card
            .set_visible(!self.vitals_card.visible, self.always_on_top);
        self.dirty = true;
    }

    pub fn toggle_calendar(&mut self) {
        self.calendar_card
            .set_visible(!self.calendar_card.visible, self.always_on_top);
        self.dirty = true;
    }

    pub fn toggle_year_calendar(&mut self) {
        let show = !self.year_calendar_card.visible;
        self.year_calendar_card
            .set_visible(show, self.always_on_top);
        if show {
            unsafe {
                let _ = SetForegroundWindow(self.year_calendar_card.hwnd);
            }
        }
        self.dirty = true;
    }

    pub fn toggle_footprint(&mut self) {
        self.footprint_card
            .set_visible(!self.footprint_card.visible, self.always_on_top);
        self.dirty = true;
    }

    pub fn toggle_notes(&mut self) {
        self.notes_card
            .set_visible(!self.notes_card.visible, self.notes_always_on_top);
        self.dirty = true;
    }

    pub fn summon_or_toggle_scratchpad(&mut self) {
        unsafe {
            if self.notes_card.visible && GetForegroundWindow() == self.notes_card.hwnd {
                self.notes_card.set_visible(false, self.notes_always_on_top);
                self.notes_editing = false;
                self.dirty = true;
            } else {
                self.notes_card.visible = true;
                let _ = ShowWindow(self.notes_card.hwnd, SW_SHOW);
                let z_insert = if self.notes_always_on_top {
                    HWND_TOPMOST
                } else {
                    HWND_TOP
                };
                let _ = SetWindowPos(
                    self.notes_card.hwnd,
                    Some(z_insert),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE,
                );
                let _ = SetForegroundWindow(self.notes_card.hwnd);
                let _ = SetFocus(Some(self.notes_card.hwnd));
                self.notes_editing = true;
                self.clamp_notes_cursor();
                self.caret_epoch = Instant::now();
                self.dirty = true;
            }
        }
    }

    pub fn is_notes_always_on_top(&self) -> bool {
        self.notes_always_on_top
    }

    pub fn toggle_notes_always_on_top(&mut self) -> bool {
        self.notes_always_on_top = !self.notes_always_on_top;
        self.notes_card.apply_topmost_only(self.notes_always_on_top);
        VeloConfig::save_scratchpad_on_top(self.notes_always_on_top);
        crate::tray::set_scratchpad_on_top_checked(self.notes_always_on_top);
        self.dirty = true;
        self.notes_always_on_top
    }

    pub fn toggle_always_on_top(&mut self) {
        self.always_on_top = !self.always_on_top;
        self.notes_always_on_top = self.always_on_top;
        let on_top = self.always_on_top;
        self.weather_card.apply_z_order(on_top);
        self.vitals_card.apply_z_order(on_top);
        self.calendar_card.apply_z_order(on_top);
        self.year_calendar_card.apply_z_order(on_top);
        self.footprint_card.apply_z_order(on_top);
        self.notes_card.apply_z_order(on_top);
        VeloConfig::save_scratchpad_on_top(on_top);
        self.dirty = true;
    }

    pub fn latest_vitals(&self) -> HardwareVitals {
        self.last_vitals
    }

    /// Processes interactive widget clicks/keystrokes immediately (<2ms) while throttling
    /// background telemetry & clock refreshes to 1 Hz (<0.1% combined CPU).
    pub fn tick_and_render(
        &mut self,
        force_sample_vitals: bool,
        holidays: &[Holiday],
        holiday_data_available: bool,
    ) -> windows::core::Result<()> {
        let mut weather_dirty = false;
        let mut vitals_dirty = false;
        let mut notes_dirty = false;
        let hovered_date = if self.calendar_card.visible {
            hovered_calendar_date(&self.calendar_card)
        } else {
            None
        };
        let calendar_hover_changed = hovered_date != self.calendar_hover;
        self.calendar_hover = hovered_date;
        let today = today_local();
        self.year_calendar_year = self
            .year_calendar_year
            .clamp(today.0, today.0.saturating_add(1));
        let year_hovered_date = if self.year_calendar_card.visible {
            hovered_year_calendar_date(&self.year_calendar_card, self.year_calendar_year)
        } else {
            None
        };
        let year_calendar_hover_changed = year_hovered_date != self.year_calendar_hover;
        self.year_calendar_hover = year_hovered_date;

        for ev in drain_widget_events() {
            match ev {
                WidgetEvent::VitalsSetPower(mode) => {
                    self.telemetry.set_power_mode(mode);
                    self.last_vitals.power_mode = mode;
                    vitals_dirty = true;
                }
                WidgetEvent::WeatherToggleSearch => {
                    self.weather_search_open = !self.weather_search_open;
                    WEATHER_SEARCH_ACTIVE.store(self.weather_search_open, Ordering::SeqCst);
                    if self.weather_search_open {
                        self.weather_search_query.clear();
                        self.caret_epoch = Instant::now();
                        unsafe {
                            let _ = SetForegroundWindow(self.weather_card.hwnd);
                            let _ = SetFocus(Some(self.weather_card.hwnd));
                        }
                    }
                    weather_dirty = true;
                }
                WidgetEvent::WeatherRefresh => {
                    trigger_weather_refresh(self.weather_state.clone());
                    weather_dirty = true;
                }
                WidgetEvent::YearCalendarClose => {
                    self.year_calendar_card
                        .set_visible(false, self.always_on_top);
                    self.dirty = true;
                }
                WidgetEvent::YearCalendarPreviousYear => {
                    self.year_calendar_year =
                        self.year_calendar_year.saturating_sub(1).max(today.0);
                    self.year_calendar_hover = None;
                    self.dirty = true;
                }
                WidgetEvent::YearCalendarNextYear => {
                    self.year_calendar_year = self
                        .year_calendar_year
                        .saturating_add(1)
                        .min(today.0.saturating_add(1));
                    self.year_calendar_hover = None;
                    self.dirty = true;
                }
                WidgetEvent::WeatherChar(ch) => {
                    if self.weather_search_open && self.weather_search_query.chars().count() < 32 {
                        self.weather_search_query.push(ch);
                        self.caret_epoch = Instant::now();
                        weather_dirty = true;
                    }
                }
                WidgetEvent::WeatherBackspace => {
                    if self.weather_search_open {
                        self.weather_search_query.pop();
                        self.caret_epoch = Instant::now();
                        weather_dirty = true;
                    }
                }
                WidgetEvent::WeatherSubmit => {
                    if self.weather_search_open {
                        let q = self.weather_search_query.trim().to_string();
                        self.weather_search_open = false;
                        WEATHER_SEARCH_ACTIVE.store(false, Ordering::SeqCst);
                        if q.len() >= 2 {
                            spawn_city_search_and_fetch(self.weather_state.clone(), q);
                        }
                        weather_dirty = true;
                    }
                }
                WidgetEvent::WeatherCancel => {
                    if self.weather_search_open {
                        self.weather_search_open = false;
                        WEATHER_SEARCH_ACTIVE.store(false, Ordering::SeqCst);
                        weather_dirty = true;
                    }
                }
                WidgetEvent::NotesClickBody(x, y) => {
                    self.handle_notes_body_click(x, y);
                    notes_dirty = true;
                }
                WidgetEvent::NotesDragSelect(x, y) => {
                    self.handle_notes_drag_select(x, y);
                    notes_dirty = true;
                }
                WidgetEvent::NotesDoubleClickBody(x, y) => {
                    self.handle_notes_double_click(x, y);
                    notes_dirty = true;
                }
                WidgetEvent::NotesResizeWidth(new_w) => {
                    let clamped_w = new_w.clamp(NOTES_MIN_W, NOTES_MAX_W);
                    if clamped_w != self.notes_card.width as i32 {
                        let v_rows = build_visual_note_rows(
                            &self.dwrite,
                            &self.fonts.body,
                            &self.notes_lines,
                            clamped_w as f32,
                        );
                        let desired_h = calc_notes_height(v_rows.len());
                        if self
                            .notes_card
                            .resize(&self.dcomp_device, clamped_w, desired_h)
                            .is_ok()
                        {
                            NOTES_WIDGET_W.store(clamped_w, Ordering::SeqCst);
                            NOTES_WIDGET_H.store(desired_h, Ordering::SeqCst);
                            self.ensure_cursor_visible();
                            notes_dirty = true;
                        }
                    }
                }
                WidgetEvent::NotesPersistWidth => {
                    VeloConfig::save_scratchpad_width(self.notes_card.width as i32);
                }
                WidgetEvent::NotesAddTask => {
                    self.append_note_line(true);
                    notes_dirty = true;
                }
                WidgetEvent::NotesAddNote => {
                    self.append_note_line(false);
                    notes_dirty = true;
                }
                WidgetEvent::NotesToggleOnTop => {
                    self.toggle_notes_always_on_top();
                    notes_dirty = true;
                }
                WidgetEvent::NotesCopy { prefer_selection } => {
                    let text_to_copy = if prefer_selection {
                        self.selected_text().unwrap_or_else(|| {
                            self.notes_lines
                                .iter()
                                .map(|l| l.text.as_str())
                                .collect::<Vec<_>>()
                                .join("\r\n")
                        })
                    } else {
                        self.notes_lines
                            .iter()
                            .map(|l| l.text.as_str())
                            .collect::<Vec<_>>()
                            .join("\r\n")
                    };
                    crate::shelf::copy_text_to_clipboard(&text_to_copy);
                    if !prefer_selection {
                        self.notes_copied_until =
                            Some(Instant::now() + Duration::from_millis(1500));
                    }
                    notes_dirty = true;
                }
                WidgetEvent::NotesCut => {
                    if let Some(sel) = self.selected_text() {
                        crate::shelf::copy_text_to_clipboard(&sel);
                        if self.delete_active_selection() {
                            self.sync_typing_bold_to_cursor();
                            self.caret_epoch = Instant::now();
                            self.ensure_cursor_visible();
                            self.save_notes_file();
                            notes_dirty = true;
                        }
                    }
                }
                WidgetEvent::NotesSelectAll => {
                    if !self.notes_lines.is_empty() {
                        self.notes_editing = true;
                        self.notes_sel_anchor = Some((0, 0));
                        let last_line = self.notes_lines.len() - 1;
                        self.notes_cursor_line = last_line;
                        self.notes_cursor_col = self.notes_lines[last_line].text.chars().count();
                        self.caret_epoch = Instant::now();
                        self.ensure_cursor_visible();
                        notes_dirty = true;
                    }
                }
                WidgetEvent::NotesChar(ch) => {
                    self.notes_insert_char(ch);
                    notes_dirty = true;
                }
                WidgetEvent::NotesBackspace => {
                    self.notes_backspace();
                    notes_dirty = true;
                }
                WidgetEvent::NotesDelete => {
                    self.notes_delete();
                    notes_dirty = true;
                }
                WidgetEvent::NotesEnter => {
                    self.notes_enter();
                    notes_dirty = true;
                }
                WidgetEvent::NotesArrowUp { select } => {
                    if select {
                        if self.notes_sel_anchor.is_none() {
                            self.notes_sel_anchor =
                                Some((self.notes_cursor_line, self.notes_cursor_col));
                        }
                    } else {
                        self.notes_sel_anchor = None;
                    }
                    self.move_notes_cursor_vertical(-1);
                    notes_dirty = true;
                }
                WidgetEvent::NotesArrowDown { select } => {
                    if select {
                        if self.notes_sel_anchor.is_none() {
                            self.notes_sel_anchor =
                                Some((self.notes_cursor_line, self.notes_cursor_col));
                        }
                    } else {
                        self.notes_sel_anchor = None;
                    }
                    self.move_notes_cursor_vertical(1);
                    notes_dirty = true;
                }
                WidgetEvent::NotesArrowLeft { select } => {
                    if select {
                        if self.notes_sel_anchor.is_none() {
                            self.notes_sel_anchor =
                                Some((self.notes_cursor_line, self.notes_cursor_col));
                        }
                        if self.notes_cursor_col > 0 {
                            self.notes_cursor_col -= 1;
                        } else if self.notes_cursor_line > 0 {
                            self.notes_cursor_line -= 1;
                            self.notes_cursor_col = self.notes_lines[self.notes_cursor_line]
                                .text
                                .chars()
                                .count();
                        }
                    } else {
                        self.notes_sel_anchor = None;
                        if self.notes_cursor_col > 0 {
                            self.notes_cursor_col -= 1;
                        } else if self.notes_cursor_line > 0 {
                            self.notes_cursor_line -= 1;
                            self.notes_cursor_col = self.notes_lines[self.notes_cursor_line]
                                .text
                                .chars()
                                .count();
                        }
                    }
                    self.sync_typing_bold_to_cursor();
                    self.ensure_cursor_visible();
                    self.caret_epoch = Instant::now();
                    notes_dirty = true;
                }
                WidgetEvent::NotesArrowRight { select } => {
                    let len = self
                        .notes_lines
                        .get(self.notes_cursor_line)
                        .map(|l| l.text.chars().count())
                        .unwrap_or(0);
                    if select {
                        if self.notes_sel_anchor.is_none() {
                            self.notes_sel_anchor =
                                Some((self.notes_cursor_line, self.notes_cursor_col));
                        }
                        if self.notes_cursor_col < len {
                            self.notes_cursor_col += 1;
                        } else if self.notes_cursor_line + 1 < self.notes_lines.len() {
                            self.notes_cursor_line += 1;
                            self.notes_cursor_col = 0;
                        }
                    } else {
                        self.notes_sel_anchor = None;
                        if self.notes_cursor_col < len {
                            self.notes_cursor_col += 1;
                        } else if self.notes_cursor_line + 1 < self.notes_lines.len() {
                            self.notes_cursor_line += 1;
                            self.notes_cursor_col = 0;
                        }
                    }
                    self.sync_typing_bold_to_cursor();
                    self.ensure_cursor_visible();
                    self.caret_epoch = Instant::now();
                    notes_dirty = true;
                }
                WidgetEvent::NotesHome { select } => {
                    if select {
                        if self.notes_sel_anchor.is_none() {
                            self.notes_sel_anchor =
                                Some((self.notes_cursor_line, self.notes_cursor_col));
                        }
                    } else {
                        self.notes_sel_anchor = None;
                    }
                    self.notes_cursor_col = 0;
                    self.sync_typing_bold_to_cursor();
                    self.caret_epoch = Instant::now();
                    notes_dirty = true;
                }
                WidgetEvent::NotesEnd { select } => {
                    let len = self
                        .notes_lines
                        .get(self.notes_cursor_line)
                        .map(|l| l.text.chars().count())
                        .unwrap_or(0);
                    if select {
                        if self.notes_sel_anchor.is_none() {
                            self.notes_sel_anchor =
                                Some((self.notes_cursor_line, self.notes_cursor_col));
                        }
                    } else {
                        self.notes_sel_anchor = None;
                    }
                    self.notes_cursor_col = len;
                    self.sync_typing_bold_to_cursor();
                    self.caret_epoch = Instant::now();
                    notes_dirty = true;
                }
                WidgetEvent::NotesToggleBold => {
                    self.toggle_notes_bold();
                    notes_dirty = true;
                }
                WidgetEvent::NotesToggleCheckbox => {
                    if let Some(line) = self.notes_lines.get_mut(self.notes_cursor_line) {
                        line.kind = if line.kind == LineKind::Note {
                            LineKind::Unchecked
                        } else {
                            LineKind::Note
                        };
                        self.save_notes_file();
                        self.caret_epoch = Instant::now();
                        notes_dirty = true;
                    }
                }
                WidgetEvent::NotesPaste => {
                    if let Some(clip) = crate::shelf::read_clipboard_text_preview() {
                        for ch in clip.chars().take(2000) {
                            if ch == '\r' {
                                continue;
                            } else if ch == '\n' {
                                self.notes_enter();
                            } else if !ch.is_control() {
                                self.notes_insert_char(ch);
                            }
                        }
                        notes_dirty = true;
                    }
                }
                WidgetEvent::NotesScroll(delta) => {
                    let visual_rows = self.visual_note_rows();
                    let vis_rows = calc_notes_rows(visual_rows.len());
                    let max_scroll = visual_rows.len().saturating_sub(vis_rows);
                    if delta > 0 {
                        self.notes_scroll = self.notes_scroll.saturating_sub(1);
                    } else if delta < 0 {
                        self.notes_scroll = (self.notes_scroll + 1).min(max_scroll);
                    }
                    notes_dirty = true;
                }
                WidgetEvent::NotesBlur => {
                    if self.notes_editing {
                        self.notes_editing = false;
                        notes_dirty = true;
                    }
                    if self.weather_search_open {
                        self.weather_search_open = false;
                        WEATHER_SEARCH_ACTIVE.store(false, Ordering::SeqCst);
                        weather_dirty = true;
                    }
                }
            }
        }

        // Caret blink refresh every 500ms only while actively typing in Notes or Weather search
        let caret_tick = (self.notes_editing || self.weather_search_open)
            && self.last_caret_render.elapsed() >= Duration::from_millis(500);
        if caret_tick {
            self.last_caret_render = Instant::now();
            if self.notes_editing {
                notes_dirty = true;
            }
            if self.weather_search_open {
                weather_dirty = true;
            }
        }

        let periodic_tick = self.dirty || self.last_render.elapsed() >= Duration::from_millis(1000);
        if periodic_tick {
            self.last_render = Instant::now();
            self.dirty = false;
            if self.vitals_card.visible || self.footprint_card.visible || force_sample_vitals {
                self.last_vitals = self.telemetry.sample();
            }
            if self.notes_card.visible && !self.notes_editing {
                self.refresh_notes_if_changed();
            }
            weather_dirty = true;
            vitals_dirty = true;
            notes_dirty = true;
        }

        if !periodic_tick
            && !weather_dirty
            && !vitals_dirty
            && !notes_dirty
            && !calendar_hover_changed
            && !year_calendar_hover_changed
        {
            return Ok(());
        }

        let caret_on = (self.caret_epoch.elapsed().as_millis() / 520) % 2 == 0;

        if self.weather_card.visible && weather_dirty {
            let snap = self
                .weather_state
                .lock()
                .map(|g| g.clone())
                .unwrap_or_else(|_| LiveWeatherData {
                    city: "Malaysia".to_string(),
                    condition: "Offline".to_string(),
                    updated_at: "Offline".to_string(),
                    ..LiveWeatherData::default()
                });
            render_weather(
                &self.weather_card,
                &self.fonts,
                &self.dwrite,
                &snap,
                self.weather_search_open,
                &self.weather_search_query,
                caret_on,
            )?;
        }
        if self.vitals_card.visible && vitals_dirty {
            render_vitals(&self.vitals_card, &self.fonts, &self.last_vitals)?;
        }
        if self.calendar_card.visible && (periodic_tick || calendar_hover_changed) {
            render_calendar(
                &self.calendar_card,
                &self.fonts,
                holidays,
                self.calendar_hover,
                holiday_data_available,
            )?;
        }
        if self.year_calendar_card.visible && (periodic_tick || year_calendar_hover_changed) {
            render_year_calendar(
                &self.year_calendar_card,
                &self.fonts,
                holidays,
                today,
                self.year_calendar_year,
                self.year_calendar_hover,
                holiday_data_available,
            )?;
        }
        if self.footprint_card.visible && periodic_tick {
            render_footprint(&self.footprint_card, &self.fonts, &self.last_vitals)?;
        }
        if self.notes_card.visible && notes_dirty {
            let visual_rows = self.visual_note_rows();
            self.sync_notes_height_for(visual_rows.len());
            let active_vrow = cursor_visual_row_index(
                &visual_rows,
                self.notes_cursor_line,
                self.notes_cursor_col,
            );
            let show_copied = self
                .notes_copied_until
                .map(|t| Instant::now() < t)
                .unwrap_or(false);
            render_notes(
                &self.notes_card,
                &self.fonts,
                &self.dwrite,
                &visual_rows,
                &self.notes_lines,
                self.notes_scroll,
                self.notes_editing,
                active_vrow,
                self.notes_cursor_col,
                self.active_selection_bounds(),
                caret_on,
                show_copied,
                self.notes_always_on_top,
            )?;
        }
        Ok(())
    }

    fn active_selection_bounds(&self) -> Option<((usize, usize), (usize, usize))> {
        let a = self.notes_sel_anchor?;
        let b = (self.notes_cursor_line, self.notes_cursor_col);
        if a == b {
            None
        } else if a < b {
            Some((a, b))
        } else {
            Some((b, a))
        }
    }

    fn selected_text(&self) -> Option<String> {
        let ((sl, sc), (el, ec)) = self.active_selection_bounds()?;
        if sl >= self.notes_lines.len() || el >= self.notes_lines.len() {
            return None;
        }
        if sl == el {
            let txt = &self.notes_lines[sl].text;
            let b0 = char_to_byte_idx(txt, sc);
            let b1 = char_to_byte_idx(txt, ec);
            return Some(txt[b0..b1].to_string());
        }
        let mut out = String::new();
        let first = &self.notes_lines[sl].text;
        out.push_str(&first[char_to_byte_idx(first, sc)..]);
        for li in (sl + 1)..el {
            out.push_str("\r\n");
            out.push_str(&self.notes_lines[li].text);
        }
        out.push_str("\r\n");
        let last = &self.notes_lines[el].text;
        out.push_str(&last[..char_to_byte_idx(last, ec)]);
        Some(out)
    }

    fn delete_active_selection(&mut self) -> bool {
        let Some(((sl, sc), (el, ec))) = self.active_selection_bounds() else {
            return false;
        };
        if sl >= self.notes_lines.len() || el >= self.notes_lines.len() {
            self.notes_sel_anchor = None;
            return false;
        }
        if sl == el {
            let line = &mut self.notes_lines[sl];
            for _ in sc..ec {
                line.remove_char_at(sc);
            }
            self.notes_cursor_line = sl;
            self.notes_cursor_col = sc;
            self.notes_sel_anchor = None;
            return true;
        }
        let _ = self.notes_lines[sl].split_at(sc);
        let right_tail = self.notes_lines[el].split_at(ec);
        self.notes_lines[sl].append_from(&right_tail);
        self.notes_lines.drain((sl + 1)..=el);
        self.notes_cursor_line = sl;
        self.notes_cursor_col = sc;
        self.notes_sel_anchor = None;
        true
    }

    fn sync_typing_bold_to_cursor(&mut self) {
        self.notes_typing_bold = self
            .notes_lines
            .get(self.notes_cursor_line)
            .map(|l| l.is_bold_at(self.notes_cursor_col))
            .unwrap_or(false);
    }

    fn toggle_notes_bold(&mut self) {
        if !self.notes_editing {
            return;
        }
        if let Some(((sl, sc), (el, ec))) = self.active_selection_bounds() {
            if el < self.notes_lines.len() {
                let mut now_bold = false;
                for li in sl..=el {
                    let len = self.notes_lines[li].text.chars().count();
                    let s = if li == sl { sc } else { 0 };
                    let e = if li == el { ec } else { len };
                    if s < e {
                        let b = self.notes_lines[li].toggle_bold_range(s, e);
                        if li == sl {
                            now_bold = b;
                        }
                    }
                }
                self.notes_typing_bold = now_bold;
                self.save_notes_file();
            }
        } else if let Some(line) = self.notes_lines.get_mut(self.notes_cursor_line) {
            if let Some((ws, we)) = line.word_bounds_at(self.notes_cursor_col) {
                let now_bold = line.toggle_bold_range(ws, we);
                self.notes_typing_bold = now_bold;
                self.save_notes_file();
            } else {
                self.notes_typing_bold = !self.notes_typing_bold;
            }
        }
        self.caret_epoch = Instant::now();
    }

    fn visual_note_rows(&self) -> Vec<VisualNoteRow> {
        build_visual_note_rows(
            &self.dwrite,
            &self.fonts.body,
            &self.notes_lines,
            self.notes_card.width,
        )
    }

    fn move_notes_cursor_vertical(&mut self, dir: isize) {
        let visual_rows = self.visual_note_rows();
        if visual_rows.is_empty() {
            return;
        }
        let v_idx =
            cursor_visual_row_index(&visual_rows, self.notes_cursor_line, self.notes_cursor_col);
        let target_isize = v_idx as isize + dir;
        if target_isize < 0 || target_isize >= visual_rows.len() as isize {
            return;
        }
        let target_idx = target_isize as usize;
        let cur = &visual_rows[v_idx];
        let local_col = self
            .notes_cursor_col
            .saturating_sub(cur.char_start)
            .min(cur.text.chars().count());
        let byte_end = char_to_byte_idx(&cur.text, local_col);
        let cur_x = cur.text_left
            + measure_styled_width(
                &self.dwrite,
                &self.fonts.body,
                &cur.text[..byte_end],
                &cur.bold_spans,
            );

        let target = &visual_rows[target_idx];
        let mut next_local = hit_test_styled_col(
            &self.dwrite,
            &self.fonts.body,
            &target.text,
            &target.bold_spans,
            (cur_x - target.text_left).max(0.0),
        );
        let is_last_wrap = visual_rows
            .get(target_idx + 1)
            .map(|r| r.line_idx != target.line_idx)
            .unwrap_or(true);
        let target_len = target.text.chars().count();
        if !is_last_wrap && next_local >= target_len && target_len > 0 {
            next_local = target_len - 1;
        }
        self.notes_cursor_line = target.line_idx;
        self.notes_cursor_col = target.char_start + next_local;
        self.sync_typing_bold_to_cursor();
        self.caret_epoch = Instant::now();
        self.ensure_cursor_visible();
    }

    fn handle_notes_body_click(&mut self, x: f32, y: f32) {
        if self.notes_lines.is_empty() {
            self.notes_lines.push(NoteLine::from_raw(""));
        }
        let visual_rows = self.visual_note_rows();
        let rel_row = ((y - 43.0) / 21.0).floor().max(0.0) as usize;
        let v_idx = (self.notes_scroll + rel_row).min(visual_rows.len().saturating_sub(1));
        let vrow = visual_rows[v_idx].clone();
        let idx = vrow.line_idx;
        let kind = self.notes_lines[idx].kind;

        // 1. Clicking directly on a checkbox square toggles [ ] <-> [x] immediately
        if vrow.is_first_wrap && kind != LineKind::Note && (18.0..=40.0).contains(&x) {
            self.notes_lines[idx].kind = if kind == LineKind::Checked {
                LineKind::Unchecked
            } else {
                LineKind::Checked
            };
            self.save_notes_file();
            return;
        }

        // 2. Clicking the right-side toggle icon converts line between Checkbox <-> Plain Note
        let w = self.notes_card.width;
        let toggle_left = w - 40.0;
        let toggle_right = w - 16.0;
        if vrow.is_first_wrap && (toggle_left..=toggle_right).contains(&x) {
            self.notes_lines[idx].kind = if kind == LineKind::Note {
                LineKind::Unchecked
            } else {
                LineKind::Note
            };
            self.notes_cursor_line = idx;
            self.notes_sel_anchor = None;
            self.clamp_notes_cursor();
            self.save_notes_file();
            return;
        }

        // 3. Clicking the text area enters direct inline editing mode at the clicked wrapped position
        let (hit_line, hit_col) = self.hit_test_notes_coord(x, y);
        self.notes_editing = true;
        self.notes_sel_anchor = None;
        self.notes_cursor_line = hit_line;
        self.notes_cursor_col = hit_col;
        self.sync_typing_bold_to_cursor();
        self.caret_epoch = Instant::now();
        self.ensure_cursor_visible();
        unsafe {
            let _ = SetForegroundWindow(self.notes_card.hwnd);
            let _ = SetFocus(Some(self.notes_card.hwnd));
        }
    }

    fn hit_test_notes_coord(&self, x: f32, y: f32) -> (usize, usize) {
        let visual_rows = self.visual_note_rows();
        if visual_rows.is_empty() {
            return (0, 0);
        }
        let rel_row = ((y - 43.0) / 21.0).floor().max(0.0) as usize;
        let v_idx = (self.notes_scroll + rel_row).min(visual_rows.len().saturating_sub(1));
        let vrow = &visual_rows[v_idx];
        let rel_x = (x - vrow.text_left).max(0.0);
        let mut local_col = hit_test_styled_col(
            &self.dwrite,
            &self.fonts.body,
            &vrow.text,
            &vrow.bold_spans,
            rel_x,
        );
        let is_last_wrap = visual_rows
            .get(v_idx + 1)
            .map(|r| r.line_idx != vrow.line_idx)
            .unwrap_or(true);
        let row_len = vrow.text.chars().count();
        if !is_last_wrap && local_col >= row_len && row_len > 0 {
            local_col = row_len - 1;
        }
        (vrow.line_idx, vrow.char_start + local_col)
    }

    fn handle_notes_drag_select(&mut self, x: f32, y: f32) {
        if self.notes_lines.is_empty() {
            return;
        }
        if !self.notes_editing {
            self.notes_editing = true;
        }
        if self.notes_sel_anchor.is_none() {
            self.notes_sel_anchor = Some((self.notes_cursor_line, self.notes_cursor_col));
        }
        let (line_idx, col) = self.hit_test_notes_coord(x, y);
        self.notes_cursor_line = line_idx;
        self.notes_cursor_col = col;
        self.sync_typing_bold_to_cursor();
        self.caret_epoch = Instant::now();
        self.ensure_cursor_visible();
    }

    fn handle_notes_double_click(&mut self, x: f32, y: f32) {
        if self.notes_lines.is_empty() {
            return;
        }
        let (line_idx, col) = self.hit_test_notes_coord(x, y);
        if let Some((ws, we)) = self.notes_lines[line_idx].word_bounds_at(col) {
            self.notes_editing = true;
            self.notes_sel_anchor = Some((line_idx, ws));
            self.notes_cursor_line = line_idx;
            self.notes_cursor_col = we;
            self.sync_typing_bold_to_cursor();
            self.caret_epoch = Instant::now();
            self.ensure_cursor_visible();
            unsafe {
                let _ = SetForegroundWindow(self.notes_card.hwnd);
                let _ = SetFocus(Some(self.notes_card.hwnd));
            }
        }
    }

    fn append_note_line(&mut self, as_checkbox: bool) {
        let kind = if as_checkbox {
            LineKind::Unchecked
        } else {
            LineKind::Note
        };
        let replace_empty_only =
            self.notes_lines.len() == 1 && self.notes_lines[0].text.trim().is_empty();
        if replace_empty_only {
            self.notes_lines[0] = NoteLine {
                kind,
                text: String::new(),
                bold_ranges: Vec::new(),
            };
        } else {
            self.notes_lines.push(NoteLine {
                kind,
                text: String::new(),
                bold_ranges: Vec::new(),
            });
        }
        self.notes_cursor_line = self.notes_lines.len().saturating_sub(1);
        self.notes_cursor_col = 0;
        self.notes_sel_anchor = None;
        self.notes_typing_bold = false;
        self.notes_editing = true;
        self.caret_epoch = Instant::now();
        self.ensure_cursor_visible();
        self.save_notes_file();
        unsafe {
            let _ = SetForegroundWindow(self.notes_card.hwnd);
            let _ = SetFocus(Some(self.notes_card.hwnd));
        }
    }

    fn notes_insert_char(&mut self, ch: char) {
        if !self.notes_editing {
            return;
        }
        if self.notes_lines.is_empty() {
            self.notes_lines.push(NoteLine::from_raw(""));
            self.notes_cursor_line = 0;
            self.notes_cursor_col = 0;
        }
        let _ = self.delete_active_selection();
        let typing_bold = self.notes_typing_bold;
        self.notes_lines[self.notes_cursor_line].insert_char(
            self.notes_cursor_col,
            ch,
            typing_bold,
        );
        self.notes_cursor_col += 1;
        self.caret_epoch = Instant::now();
        self.ensure_cursor_visible();
        self.save_notes_file();
    }

    fn notes_backspace(&mut self) {
        if !self.notes_editing || self.notes_lines.is_empty() {
            return;
        }
        if self.delete_active_selection() {
            self.sync_typing_bold_to_cursor();
            self.caret_epoch = Instant::now();
            self.ensure_cursor_visible();
            self.save_notes_file();
            return;
        }
        let kind = self.notes_lines[self.notes_cursor_line].kind;
        if self.notes_cursor_col > 0 {
            self.notes_lines[self.notes_cursor_line].remove_char_at(self.notes_cursor_col - 1);
            self.notes_cursor_col -= 1;
        } else if kind != LineKind::Note {
            self.notes_lines[self.notes_cursor_line].kind = LineKind::Note;
        } else if self.notes_cursor_line > 0 {
            let removed = self.notes_lines.remove(self.notes_cursor_line);
            self.notes_cursor_line -= 1;
            let prev_chars = self.notes_lines[self.notes_cursor_line]
                .text
                .chars()
                .count();
            self.notes_lines[self.notes_cursor_line].append_from(&removed);
            self.notes_cursor_col = prev_chars;
        }
        self.sync_typing_bold_to_cursor();
        self.caret_epoch = Instant::now();
        self.ensure_cursor_visible();
        self.save_notes_file();
    }

    fn notes_delete(&mut self) {
        if !self.notes_editing || self.notes_lines.is_empty() {
            return;
        }
        if self.delete_active_selection() {
            self.sync_typing_bold_to_cursor();
            self.caret_epoch = Instant::now();
            self.save_notes_file();
            return;
        }
        let len = self.notes_lines[self.notes_cursor_line]
            .text
            .chars()
            .count();
        if self.notes_cursor_col < len {
            self.notes_lines[self.notes_cursor_line].remove_char_at(self.notes_cursor_col);
        } else if self.notes_cursor_line + 1 < self.notes_lines.len() {
            let next_line = self.notes_lines.remove(self.notes_cursor_line + 1);
            self.notes_lines[self.notes_cursor_line].append_from(&next_line);
        }
        self.sync_typing_bold_to_cursor();
        self.caret_epoch = Instant::now();
        self.save_notes_file();
    }

    fn notes_enter(&mut self) {
        if !self.notes_editing {
            return;
        }
        let _ = self.delete_active_selection();
        if self.notes_lines.is_empty() {
            self.notes_lines.push(NoteLine::from_raw(""));
            self.notes_cursor_line = 0;
            self.notes_cursor_col = 0;
            return;
        }
        let is_empty_task = {
            let l = &self.notes_lines[self.notes_cursor_line];
            l.kind != LineKind::Note && l.text.trim().is_empty()
        };
        if is_empty_task {
            self.notes_lines[self.notes_cursor_line] = NoteLine::from_raw("");
            self.notes_cursor_col = 0;
            self.notes_typing_bold = false;
            self.caret_epoch = Instant::now();
            self.save_notes_file();
            return;
        }
        let next_line = self.notes_lines[self.notes_cursor_line].split_at(self.notes_cursor_col);
        self.notes_lines
            .insert(self.notes_cursor_line + 1, next_line);
        self.notes_cursor_line += 1;
        self.notes_cursor_col = 0;
        self.sync_typing_bold_to_cursor();
        self.caret_epoch = Instant::now();
        self.ensure_cursor_visible();
        self.save_notes_file();
    }

    fn clamp_notes_cursor(&mut self) {
        if self.notes_lines.is_empty() {
            self.notes_lines.push(NoteLine::from_raw(""));
        }
        self.notes_cursor_line = self.notes_cursor_line.min(self.notes_lines.len() - 1);
        let len = self.notes_lines[self.notes_cursor_line]
            .text
            .chars()
            .count();
        self.notes_cursor_col = self.notes_cursor_col.min(len);
        self.notes_sel_anchor = None;
        self.sync_typing_bold_to_cursor();
        self.ensure_cursor_visible();
    }

    fn ensure_cursor_visible(&mut self) {
        let visual_rows = self.visual_note_rows();
        let v_idx =
            cursor_visual_row_index(&visual_rows, self.notes_cursor_line, self.notes_cursor_col);
        let vis_rows = calc_notes_rows(visual_rows.len());
        if v_idx < self.notes_scroll {
            self.notes_scroll = v_idx;
        } else if v_idx >= self.notes_scroll + vis_rows {
            self.notes_scroll = v_idx + 1 - vis_rows;
        }
        let max_scroll = visual_rows.len().saturating_sub(vis_rows);
        if self.notes_scroll > max_scroll {
            self.notes_scroll = max_scroll;
        }
    }

    fn sync_notes_height_for(&mut self, visual_row_count: usize) {
        let desired_h = calc_notes_height(visual_row_count);
        let cur_w = self.notes_card.width as i32;
        if desired_h != self.notes_card.height as i32 {
            if self
                .notes_card
                .resize(&self.dcomp_device, cur_w, desired_h)
                .is_ok()
            {
                NOTES_WIDGET_H.store(desired_h, Ordering::SeqCst);
            }
        }
        let vis_rows = calc_notes_rows(visual_row_count);
        let max_scroll = visual_row_count.saturating_sub(vis_rows);
        if self.notes_scroll > max_scroll {
            self.notes_scroll = max_scroll;
        }
    }

    fn save_notes_file(&mut self) {
        let path = notes_file_path();
        let mut out = self
            .notes_lines
            .iter()
            .map(NoteLine::to_raw)
            .collect::<Vec<_>>()
            .join("\r\n");
        out.push_str("\r\n");
        let _ = fs::write(&path, out);
        self.notes_mtime = fs::metadata(&path).ok().and_then(|m| m.modified().ok());
    }

    fn refresh_notes_if_changed(&mut self) {
        let path = notes_file_path();
        let mtime = fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        if mtime != self.notes_mtime {
            let (lines, next_mtime) = read_notes_file();
            self.notes_lines = lines;
            self.notes_mtime = next_mtime;
            self.clamp_notes_cursor();
        }
    }
}

impl WidgetSurface {
    fn resize(
        &mut self,
        dcomp_device: &IDCompositionDevice,
        new_w: i32,
        new_h: i32,
    ) -> windows::core::Result<()> {
        let clamped_w = new_w.max(160);
        let clamped_h = new_h.max(120);
        if clamped_w == self.width as i32 && clamped_h == self.height as i32 {
            return Ok(());
        }
        unsafe {
            let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
            let screen_h = GetSystemMetrics(SM_CYSCREEN).max(600);
            let mut rect = RECT::default();
            if GetWindowRect(self.hwnd, &mut rect).is_ok()
                && (rect.top + clamped_h > screen_h - 20 || rect.left + clamped_w > screen_w - 8)
            {
                let new_x = rect.left.min((screen_w - 8 - clamped_w).max(8));
                let new_y = if rect.top + clamped_h > screen_h - 20 {
                    (screen_h - 20 - clamped_h).max(48)
                } else {
                    rect.top
                };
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
            // Release D2D target bitmap reference before DXGI ResizeBuffers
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
            dcomp_device.Commit()?;
            self.width = clamped_w as f32;
            self.height = clamped_h as f32;
        }
        Ok(())
    }

    fn set_visible(&mut self, show: bool, always_on_top: bool) {
        if self.visible == show {
            return;
        }
        self.visible = show;
        unsafe {
            let _ = ShowWindow(self.hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        if show {
            self.apply_z_order(always_on_top);
        }
    }

    fn apply_topmost_only(&self, always_on_top: bool) {
        unsafe {
            let z_order = if always_on_top {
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
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    fn apply_z_order(&self, always_on_top: bool) {
        unsafe {
            if always_on_top {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            } else {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_NOTOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }
}

unsafe fn create_surface(
    hinstance: HMODULE,
    class_name: PCWSTR,
    dxgi_device: &IDXGIDevice,
    dxgi_factory: &IDXGIFactory2,
    d2d_device: &ID2D1Device,
    dcomp_device: &IDCompositionDevice,
    title: PCWSTR,
    x: i32,
    y: i32,
    w_px: i32,
    h_px: i32,
    visible: bool,
    always_on_top: bool,
) -> windows::core::Result<WidgetSurface> {
    unsafe {
        let mut ex_style = WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP;
        if always_on_top {
            ex_style |= WS_EX_TOPMOST;
        }

        let hwnd = CreateWindowExW(
            ex_style,
            class_name,
            title,
            WS_POPUP,
            x,
            y,
            w_px,
            h_px,
            Some(HWND::default()),
            Some(HMENU::default()),
            Some(hinstance.into()),
            None,
        )?;

        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w_px as u32,
            Height: h_px as u32,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let swap_chain = dxgi_factory.CreateSwapChainForComposition(dxgi_device, &desc, None)?;
        let d2d_ctx = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;

        let surface: IDXGISurface = swap_chain.GetBuffer(0)?;
        let bmp_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let target_bmp = d2d_ctx.CreateBitmapFromDxgiSurface(&surface, Some(&bmp_props))?;
        d2d_ctx.SetTarget(&target_bmp);

        let palette = WidgetPalette {
            bg: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.047,
                    g: 0.059,
                    b: 0.090,
                    a: 0.90,
                },
                None,
            )?,
            rim: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.13,
                },
                None,
            )?,
            rim_active: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.376,
                    g: 0.804,
                    b: 1.0,
                    a: 0.58,
                },
                None,
            )?,
            subcard_bg: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.035,
                },
                None,
            )?,
            subcard_rim: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.075,
                },
                None,
            )?,
            divider: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.08,
                },
                None,
            )?,
            seg_active: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.14,
                },
                None,
            )?,
            accent: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.376,
                    g: 0.804,
                    b: 1.0,
                    a: 0.98,
                },
                None,
            )?,
            emerald: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.204,
                    g: 0.827,
                    b: 0.600,
                    a: 0.98,
                },
                None,
            )?,
            amber: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.984,
                    g: 0.749,
                    b: 0.141,
                    a: 0.98,
                },
                None,
            )?,
            rose: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.984,
                    g: 0.443,
                    b: 0.522,
                    a: 0.98,
                },
                None,
            )?,
            text_primary: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.957,
                    g: 0.965,
                    b: 0.980,
                    a: 1.0,
                },
                None,
            )?,
            text_secondary: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.796,
                    g: 0.835,
                    b: 0.882,
                    a: 0.95,
                },
                None,
            )?,
            text_muted: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.553,
                    g: 0.588,
                    b: 0.667,
                    a: 0.92,
                },
                None,
            )?,
            text_dim: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.392,
                    g: 0.427,
                    b: 0.510,
                    a: 0.90,
                },
                None,
            )?,
            track_bg: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.08,
                },
                None,
            )?,
            pill_bg: d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.376,
                    g: 0.804,
                    b: 1.0,
                    a: 0.18,
                },
                None,
            )?,
        };

        let dcomp_target = dcomp_device.CreateTargetForHwnd(hwnd, true)?;
        let dcomp_visual = dcomp_device.CreateVisual()?;
        dcomp_visual.SetContent(&swap_chain)?;
        dcomp_target.SetRoot(&dcomp_visual)?;

        let surf = WidgetSurface {
            hwnd,
            width: w_px as f32,
            height: h_px as f32,
            visible,
            swap_chain,
            d2d_ctx,
            palette,
            _dcomp_target: dcomp_target,
            dcomp_visual,
        };

        if visible {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            surf.apply_z_order(always_on_top);
        }

        Ok(surf)
    }
}

unsafe fn create_fonts(dwrite: &IDWriteFactory) -> windows::core::Result<WidgetFonts> {
    unsafe {
        let make = |family: PCWSTR,
                    weight,
                    size: f32,
                    align,
                    valign|
         -> windows::core::Result<IDWriteTextFormat> {
            let f = dwrite.CreateTextFormat(
                family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            f.SetTextAlignment(align)?;
            f.SetParagraphAlignment(valign)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            Ok(f)
        };

        Ok(WidgetFonts {
            kicker: make(
                w!("Segoe UI Variable Small"),
                DWRITE_FONT_WEIGHT_BOLD,
                10.5,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            kicker_right: make(
                w!("Segoe UI Variable Small"),
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                10.0,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            title: make(
                w!("Segoe UI Variable Text"),
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                12.5,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            hero: make(
                w!("Cascadia Mono"),
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                30.0,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            med_hero: make(
                w!("Cascadia Mono"),
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                20.0,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            body: make(
                w!("Segoe UI Variable Text"),
                DWRITE_FONT_WEIGHT_NORMAL,
                12.0,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            body_bold: make(
                w!("Segoe UI Variable Text"),
                DWRITE_FONT_WEIGHT_BOLD,
                12.0,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            small: make(
                w!("Segoe UI Variable Small"),
                DWRITE_FONT_WEIGHT_NORMAL,
                10.5,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            small_right: make(
                w!("Segoe UI Variable Small"),
                DWRITE_FONT_WEIGHT_NORMAL,
                10.5,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            small_center: make(
                w!("Segoe UI Variable Text"),
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                11.0,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            mono: make(
                w!("Cascadia Mono"),
                DWRITE_FONT_WEIGHT_NORMAL,
                10.8,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            mono_bold: make(
                w!("Cascadia Mono"),
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                11.8,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            mono_right: make(
                w!("Cascadia Mono"),
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                10.8,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            mono_center: make(
                w!("Cascadia Mono"),
                DWRITE_FONT_WEIGHT_NORMAL,
                10.5,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            cal_head: make(
                w!("Segoe UI Variable Small"),
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                10.0,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
            cal_cell: make(
                w!("Segoe UI Variable Text"),
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                11.5,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?,
        })
    }
}

fn char_range_to_u16(text: &str, c_start: usize, c_end: usize) -> Option<DWRITE_TEXT_RANGE> {
    if c_start >= c_end {
        return None;
    }
    let mut u16_pos = 0u32;
    let mut start_u16 = None;
    let mut end_u16 = None;
    for (idx, ch) in text.chars().enumerate() {
        if idx == c_start {
            start_u16 = Some(u16_pos);
        }
        u16_pos += ch.len_utf16() as u32;
        if idx + 1 == c_end {
            end_u16 = Some(u16_pos);
            break;
        }
    }
    let s = start_u16?;
    let e = end_u16.unwrap_or(u16_pos);
    if e > s {
        Some(DWRITE_TEXT_RANGE {
            startPosition: s,
            length: e - s,
        })
    } else {
        None
    }
}

fn create_styled_layout(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    text: &str,
    bold_spans: &[(usize, usize)],
    max_w: f32,
    max_h: f32,
) -> Option<IDWriteTextLayout> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let layout = dwrite.CreateTextLayout(&wide, fmt, max_w, max_h).ok()?;
        for &(bs, be) in bold_spans {
            if let Some(range) = char_range_to_u16(text, bs, be) {
                let _ = layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range);
            }
        }
        Some(layout)
    }
}

fn measure_text_width(dwrite: &IDWriteFactory, fmt: &IDWriteTextFormat, text: &str) -> f32 {
    measure_styled_width(dwrite, fmt, text, &[])
}

fn measure_styled_width(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    text: &str,
    bold_spans: &[(usize, usize)],
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    if let Some(layout) = create_styled_layout(dwrite, fmt, text, bold_spans, 2000.0, 24.0) {
        unsafe {
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                return metrics.widthIncludingTrailingWhitespace;
            }
        }
    }
    text.chars().count() as f32 * 6.5
}

fn hit_test_styled_col(
    dwrite: &IDWriteFactory,
    fmt: &IDWriteTextFormat,
    text: &str,
    bold_spans: &[(usize, usize)],
    rel_x: f32,
) -> usize {
    if rel_x <= 1.0 || text.is_empty() {
        return 0;
    }
    let total = text.chars().count();
    let mut prev_w = 0.0f32;
    for col in 1..=total {
        let byte_end = char_to_byte_idx(text, col);
        let sub_bold = slice_bold_spans(bold_spans, 0, col);
        let w = measure_styled_width(dwrite, fmt, &text[..byte_end], &sub_bold);
        if rel_x < (prev_w + w) * 0.5 {
            return col - 1;
        }
        prev_w = w;
    }
    total
}

unsafe fn draw_card_shell(surf: &WidgetSurface, dot_brush: &ID2D1SolidColorBrush) {
    unsafe {
        surf.d2d_ctx.BeginDraw();
        surf.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));

        let card = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 1.5,
                top: 1.5,
                right: surf.width - 1.5,
                bottom: surf.height - 1.5,
            },
            radiusX: 18.0,
            radiusY: 18.0,
        };
        surf.d2d_ctx.FillRoundedRectangle(&card, &surf.palette.bg);
        surf.d2d_ctx
            .DrawRoundedRectangle(&card, &surf.palette.rim, 1.0, None);

        // Subtle status dot in card header
        let dot = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 16.0,
                top: 15.0,
                right: 23.0,
                bottom: 22.0,
            },
            radiusX: 3.5,
            radiusY: 3.5,
        };
        surf.d2d_ctx.FillRoundedRectangle(&dot, dot_brush);
    }
}

unsafe fn finish_card(surf: &WidgetSurface) -> windows::core::Result<()> {
    unsafe {
        surf.d2d_ctx.EndDraw(None, None)?;
        surf.swap_chain.Present(0, DXGI_PRESENT(0)).ok()?;
        Ok(())
    }
}

unsafe fn draw_str(
    ctx: &ID2D1DeviceContext,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    brush: &ID2D1SolidColorBrush,
) {
    unsafe {
        let wide: Vec<u16> = text.encode_utf16().collect();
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

unsafe fn draw_bar(
    surf: &WidgetSurface,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    frac: f32,
    fill_brush: &ID2D1SolidColorBrush,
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
        surf.d2d_ctx
            .FillRoundedRectangle(&bg, &surf.palette.track_bg);

        let fill_w = (w * frac.clamp(0.0, 1.0)).max(h);
        let fg = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + fill_w,
                bottom: y + h,
            },
            radiusX: h * 0.5,
            radiusY: h * 0.5,
        };
        surf.d2d_ctx.FillRoundedRectangle(&fg, fill_brush);
    }
}

fn render_weather(
    surf: &WidgetSurface,
    fonts: &WidgetFonts,
    dwrite: &IDWriteFactory,
    data: &LiveWeatherData,
    search_open: bool,
    search_query: &str,
    caret_on: bool,
) -> windows::core::Result<()> {
    unsafe {
        draw_card_shell(surf, &surf.palette.accent);
        draw_str(
            &surf.d2d_ctx,
            "Weather",
            &fonts.title,
            D2D_RECT_F {
                left: 30.0,
                top: 8.0,
                right: 108.0,
                bottom: 28.0,
            },
            &surf.palette.text_primary,
        );
        let source_stamp = if data.loaded {
            format!("MET · {}", data.updated_at)
        } else {
            "MET MY".to_string()
        };
        draw_str(
            &surf.d2d_ctx,
            &source_stamp,
            &fonts.small_right,
            D2D_RECT_F {
                left: 104.0,
                top: 8.0,
                right: 238.0,
                bottom: 28.0,
            },
            &surf.palette.text_dim,
        );

        // Top-right Search City button (x: 244..268, y: 8..28)
        let search_btn = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 244.0,
                top: 8.0,
                right: 268.0,
                bottom: 28.0,
            },
            radiusX: 6.0,
            radiusY: 6.0,
        };
        surf.d2d_ctx.FillRoundedRectangle(
            &search_btn,
            if search_open {
                &surf.palette.pill_bg
            } else {
                &surf.palette.subcard_bg
            },
        );
        let icon_brush = if search_open {
            &surf.palette.accent
        } else {
            &surf.palette.text_muted
        };
        // Crisp vector magnifying glass
        let lens = D2D1_ELLIPSE {
            point: D2D_POINT_2F { X: 254.5, Y: 16.5 },
            radiusX: 4.0,
            radiusY: 4.0,
        };
        surf.d2d_ctx.DrawEllipse(&lens, icon_brush, 1.3, None);
        surf.d2d_ctx.DrawLine(
            D2D_POINT_2F { X: 257.5, Y: 19.5 },
            D2D_POINT_2F { X: 261.0, Y: 23.0 },
            icon_brush,
            1.4,
            None,
        );

        // Top-right Refresh button (x: 274..298, y: 8..28)
        let ref_btn = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 274.0,
                top: 8.0,
                right: 298.0,
                bottom: 28.0,
            },
            radiusX: 6.0,
            radiusY: 6.0,
        };
        surf.d2d_ctx
            .FillRoundedRectangle(&ref_btn, &surf.palette.subcard_bg);
        draw_str(
            &surf.d2d_ctx,
            "↻",
            &fonts.small_center,
            D2D_RECT_F {
                left: 274.0,
                top: 7.0,
                right: 298.0,
                bottom: 28.0,
            },
            &surf.palette.text_muted,
        );

        if search_open {
            // Inline city search bar right inside the Weather card
            let input_rect = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 16.0,
                    top: 44.0,
                    right: 234.0,
                    bottom: 72.0,
                },
                radiusX: 8.0,
                radiusY: 8.0,
            };
            surf.d2d_ctx
                .FillRoundedRectangle(&input_rect, &surf.palette.subcard_bg);
            surf.d2d_ctx
                .DrawRoundedRectangle(&input_rect, &surf.palette.rim_active, 1.0, None);

            let display = if search_query.is_empty() {
                "MY city/district (e.g. Putrajaya)..."
            } else {
                search_query
            };
            draw_str(
                &surf.d2d_ctx,
                display,
                &fonts.body,
                D2D_RECT_F {
                    left: 24.0,
                    top: 45.0,
                    right: 228.0,
                    bottom: 71.0,
                },
                if search_query.is_empty() {
                    &surf.palette.text_dim
                } else {
                    &surf.palette.text_primary
                },
            );
            if caret_on {
                let cw = measure_text_width(dwrite, &fonts.body, search_query);
                let cx = (24.0 + cw).min(226.0);
                surf.d2d_ctx.DrawLine(
                    D2D_POINT_2F { X: cx, Y: 50.0 },
                    D2D_POINT_2F { X: cx, Y: 66.0 },
                    &surf.palette.accent,
                    1.5,
                    None,
                );
            }

            let find_btn = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 240.0,
                    top: 44.0,
                    right: 296.0,
                    bottom: 72.0,
                },
                radiusX: 8.0,
                radiusY: 8.0,
            };
            surf.d2d_ctx
                .FillRoundedRectangle(&find_btn, &surf.palette.accent);
            draw_str(
                &surf.d2d_ctx,
                "Find",
                &fonts.small_center,
                D2D_RECT_F {
                    left: 240.0,
                    top: 44.0,
                    right: 296.0,
                    bottom: 72.0,
                },
                &surf.palette.bg,
            );

            draw_str(
                &surf.d2d_ctx,
                "MET Malaysia · Press Enter (Esc cancels)",
                &fonts.small,
                D2D_RECT_F {
                    left: 16.0,
                    top: 78.0,
                    right: 296.0,
                    bottom: 96.0,
                },
                &surf.palette.text_muted,
            );
        } else {
            let pin = D2D1_ELLIPSE {
                point: D2D_POINT_2F { X: 21.0, Y: 48.0 },
                radiusX: 3.5,
                radiusY: 3.5,
            };
            surf.d2d_ctx
                .DrawEllipse(&pin, &surf.palette.accent, 1.4, None);

            let location_label = if data.city.to_ascii_lowercase().contains("malaysia") {
                data.city.clone()
            } else {
                format!("{}, Malaysia", data.city)
            };
            draw_str(
                &surf.d2d_ctx,
                &location_label,
                &fonts.title,
                D2D_RECT_F {
                    left: 30.0,
                    top: 38.0,
                    right: 244.0,
                    bottom: 58.0,
                },
                &surf.palette.text_secondary,
            );

            let temp_txt = if data.loaded {
                if (data.min_temp_c - data.max_temp_c).abs() < 0.5 {
                    format!("{:.0}°C", data.max_temp_c)
                } else {
                    format!("{:.0}–{:.0}°C", data.min_temp_c, data.max_temp_c)
                }
            } else {
                "--°C".to_string()
            };
            draw_str(
                &surf.d2d_ctx,
                &temp_txt,
                &fonts.med_hero,
                D2D_RECT_F {
                    left: 16.0,
                    top: 62.0,
                    right: 110.0,
                    bottom: 94.0,
                },
                &surf.palette.text_primary,
            );

            let cond_line = if !data.status_hint.is_empty() {
                data.status_hint.as_str()
            } else {
                data.condition.as_str()
            };
            draw_str(
                &surf.d2d_ctx,
                cond_line,
                &fonts.body,
                D2D_RECT_F {
                    left: 112.0,
                    top: 60.0,
                    right: 244.0,
                    bottom: 80.0,
                },
                &surf.palette.text_muted,
            );
            if let Some(warn) = &data.active_warning {
                draw_str(
                    &surf.d2d_ctx,
                    &format!("! {}", warn),
                    &fonts.small,
                    D2D_RECT_F {
                        left: 112.0,
                        top: 80.0,
                        right: 244.0,
                        bottom: 98.0,
                    },
                    &surf.palette.amber,
                );
            } else if data.loaded {
                draw_str(
                    &surf.d2d_ctx,
                    &format!("{} · {}", data.active_period, data.date),
                    &fonts.small,
                    D2D_RECT_F {
                        left: 112.0,
                        top: 80.0,
                        right: 244.0,
                        bottom: 98.0,
                    },
                    &surf.palette.text_dim,
                );
            }

            // Crisp vector weather condition icon inside a glass badge on the right
            let icon_badge = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 250.0,
                    top: 48.0,
                    right: 296.0,
                    bottom: 94.0,
                },
                radiusX: 12.0,
                radiusY: 12.0,
            };
            surf.d2d_ctx
                .FillRoundedRectangle(&icon_badge, &surf.palette.subcard_bg);
            surf.d2d_ctx
                .DrawRoundedRectangle(&icon_badge, &surf.palette.subcard_rim, 1.0, None);
            draw_weather_icon(&surf.d2d_ctx, &surf.palette, 273.0, 71.0, &data.condition);
        }

        // Subtle horizontal divider (matches preview border-t border-white/[0.07])
        surf.d2d_ctx.DrawLine(
            D2D_POINT_2F { X: 16.0, Y: 109.0 },
            D2D_POINT_2F {
                X: surf.width - 16.0,
                Y: 109.0,
            },
            &surf.palette.divider,
            1.0,
            None,
        );

        // Footer row: AM | PM | Night MET Malaysia forecast slots
        let am_txt = if data.loaded {
            format!("AM: {}", met_slot_short(&data.morning_forecast))
        } else {
            "AM: --".to_string()
        };
        let pm_txt = if data.loaded {
            format!("PM: {}", met_slot_short(&data.afternoon_forecast))
        } else {
            "PM: --".to_string()
        };
        let ngt_txt = if data.loaded {
            format!("Ngt: {}", met_slot_short(&data.night_forecast))
        } else {
            "Ngt: --".to_string()
        };
        draw_str(
            &surf.d2d_ctx,
            &am_txt,
            &fonts.mono,
            D2D_RECT_F {
                left: 16.0,
                top: 116.0,
                right: 112.0,
                bottom: 138.0,
            },
            &surf.palette.text_muted,
        );
        draw_str(
            &surf.d2d_ctx,
            &pm_txt,
            &fonts.mono_center,
            D2D_RECT_F {
                left: 106.0,
                top: 116.0,
                right: 206.0,
                bottom: 138.0,
            },
            &surf.palette.text_muted,
        );
        draw_str(
            &surf.d2d_ctx,
            &ngt_txt,
            &fonts.mono_right,
            D2D_RECT_F {
                left: 198.0,
                top: 116.0,
                right: surf.width - 16.0,
                bottom: 138.0,
            },
            &surf.palette.text_muted,
        );

        finish_card(surf)
    }
}

unsafe fn draw_cloud_shape(
    ctx: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    scale: f32,
) {
    unsafe {
        let base = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - 11.5 * scale,
                top: cy - 1.5 * scale,
                right: cx + 11.5 * scale,
                bottom: cy + 5.8 * scale,
            },
            radiusX: 3.8 * scale,
            radiusY: 3.8 * scale,
        };
        ctx.FillRoundedRectangle(&base, brush);
        let left_puff = D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                X: cx - 5.2 * scale,
                Y: cy - 1.2 * scale,
            },
            radiusX: 5.5 * scale,
            radiusY: 5.2 * scale,
        };
        let top_puff = D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                X: cx + 0.8 * scale,
                Y: cy - 4.2 * scale,
            },
            radiusX: 6.4 * scale,
            radiusY: 6.2 * scale,
        };
        let right_puff = D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                X: cx + 7.0 * scale,
                Y: cy - 0.6 * scale,
            },
            radiusX: 4.8 * scale,
            radiusY: 4.6 * scale,
        };
        ctx.FillEllipse(&left_puff, brush);
        ctx.FillEllipse(&top_puff, brush);
        ctx.FillEllipse(&right_puff, brush);
    }
}

unsafe fn draw_sun_shape(
    ctx: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    r: f32,
    with_rays: bool,
) {
    unsafe {
        let disc = D2D1_ELLIPSE {
            point: D2D_POINT_2F { X: cx, Y: cy },
            radiusX: r,
            radiusY: r,
        };
        ctx.FillEllipse(&disc, brush);
        if with_rays {
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (s, c) = ang.sin_cos();
                let p0 = D2D_POINT_2F {
                    X: cx + c * (r + 2.6),
                    Y: cy + s * (r + 2.6),
                };
                let p1 = D2D_POINT_2F {
                    X: cx + c * (r + 5.6),
                    Y: cy + s * (r + 5.6),
                };
                ctx.DrawLine(p0, p1, brush, 1.6, None);
            }
        }
    }
}

/// Draws a crisp, DPI-sharp Direct2D vector weather condition icon (sun, partly cloudy,
/// overcast, drizzle, rain, thunderstorm, snow, or fog).
unsafe fn draw_weather_icon(
    ctx: &ID2D1DeviceContext,
    pal: &WidgetPalette,
    cx: f32,
    cy: f32,
    condition: &str,
) {
    unsafe {
        let lower = condition.to_ascii_lowercase();
        if lower.contains("tiada hujan")
            || lower.contains("no rain")
            || lower.contains("clear")
            || lower.contains("sunny")
        {
            draw_sun_shape(ctx, &pal.amber, cx, cy, 6.8, true);
        } else if lower.contains("thunder")
            || lower.contains("storm")
            || lower.contains("ribut")
            || lower.contains("petir")
        {
            draw_cloud_shape(ctx, &pal.text_secondary, cx, cy - 3.5, 0.95);
            // Bright amber lightning bolt beneath the storm cloud
            let p0 = D2D_POINT_2F {
                X: cx + 1.5,
                Y: cy + 2.5,
            };
            let p1 = D2D_POINT_2F {
                X: cx - 2.5,
                Y: cy + 8.5,
            };
            let p2 = D2D_POINT_2F {
                X: cx + 1.5,
                Y: cy + 8.5,
            };
            let p3 = D2D_POINT_2F {
                X: cx - 2.0,
                Y: cy + 15.0,
            };
            ctx.DrawLine(p0, p1, &pal.amber, 2.0, None);
            ctx.DrawLine(p1, p2, &pal.amber, 2.0, None);
            ctx.DrawLine(p2, p3, &pal.amber, 2.0, None);
            // Rain accent streaks
            ctx.DrawLine(
                D2D_POINT_2F {
                    X: cx - 6.5,
                    Y: cy + 5.5,
                },
                D2D_POINT_2F {
                    X: cx - 8.5,
                    Y: cy + 11.5,
                },
                &pal.accent,
                1.5,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F {
                    X: cx + 7.5,
                    Y: cy + 5.5,
                },
                D2D_POINT_2F {
                    X: cx + 5.5,
                    Y: cy + 11.5,
                },
                &pal.accent,
                1.5,
                None,
            );
        } else if lower.contains("snow") || lower.contains("sleet") || lower.contains("ice") {
            draw_cloud_shape(ctx, &pal.text_primary, cx, cy - 3.5, 0.95);
            for dx in [-6.5_f32, 0.0, 6.5] {
                let dot = D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        X: cx + dx,
                        Y: cy + 8.5 + if dx == 0.0 { 2.5 } else { 0.0 },
                    },
                    radiusX: 1.8,
                    radiusY: 1.8,
                };
                ctx.FillEllipse(&dot, &pal.accent);
            }
        } else if lower.contains("drizzle") || lower.contains("gerimis") || lower.contains("renyai")
        {
            draw_cloud_shape(ctx, &pal.text_secondary, cx, cy - 3.5, 0.95);
            for (idx, dx) in [-4.5_f32, 2.5, 8.0].iter().enumerate() {
                let y_off = if idx == 1 { 2.2 } else { 0.0 };
                ctx.DrawLine(
                    D2D_POINT_2F {
                        X: cx + dx,
                        Y: cy + 5.0 + y_off,
                    },
                    D2D_POINT_2F {
                        X: cx + dx - 1.8,
                        Y: cy + 9.5 + y_off,
                    },
                    &pal.accent,
                    1.5,
                    None,
                );
            }
        } else if lower.contains("rain") || lower.contains("shower") || lower.contains("hujan") {
            draw_cloud_shape(ctx, &pal.text_secondary, cx, cy - 4.0, 0.96);
            for (idx, dx) in [-6.0_f32, 0.5, 7.0].iter().enumerate() {
                let y_off = if idx == 1 { 2.0 } else { 0.0 };
                ctx.DrawLine(
                    D2D_POINT_2F {
                        X: cx + dx,
                        Y: cy + 4.5 + y_off,
                    },
                    D2D_POINT_2F {
                        X: cx + dx - 2.6,
                        Y: cy + 11.5 + y_off,
                    },
                    &pal.accent,
                    1.8,
                    None,
                );
            }
        } else if lower.contains("fog")
            || lower.contains("mist")
            || lower.contains("haze")
            || lower.contains("jerebu")
            || lower.contains("kabus")
        {
            draw_cloud_shape(ctx, &pal.text_muted, cx, cy - 4.5, 0.92);
            for (row, (x0, x1)) in [(-9.5_f32, 9.5_f32), (-7.0, 11.0), (-10.5, 6.5)]
                .iter()
                .enumerate()
            {
                let ly = cy + 5.0 + row as f32 * 4.0;
                ctx.DrawLine(
                    D2D_POINT_2F { X: cx + x0, Y: ly },
                    D2D_POINT_2F { X: cx + x1, Y: ly },
                    if row == 1 {
                        &pal.text_secondary
                    } else {
                        &pal.text_dim
                    },
                    1.6,
                    None,
                );
            }
        } else if lower.contains("partly") || lower.contains("mainly") || lower.contains("mostly") {
            // Warm sun peeking behind top-right of cloud
            draw_sun_shape(ctx, &pal.amber, cx + 6.5, cy - 6.0, 5.4, true);
            draw_cloud_shape(ctx, &pal.text_primary, cx - 2.0, cy + 3.0, 0.90);
        } else {
            // Overcast / Cloudy / Fair / Mendung / Berawan
            draw_cloud_shape(ctx, &pal.text_muted, cx + 3.5, cy - 3.5, 0.80);
            draw_cloud_shape(ctx, &pal.text_primary, cx - 1.5, cy + 2.5, 0.95);
        }
    }
}

fn render_vitals(
    surf: &WidgetSurface,
    fonts: &WidgetFonts,
    v: &HardwareVitals,
) -> windows::core::Result<()> {
    unsafe {
        let bat_brush = if v.battery_percent <= 20 {
            &surf.palette.rose
        } else if v.ac_connected {
            &surf.palette.emerald
        } else {
            &surf.palette.accent
        };
        draw_card_shell(surf, &surf.palette.accent);

        // Header
        draw_str(
            &surf.d2d_ctx,
            "Battery & System Vitals",
            &fonts.title,
            D2D_RECT_F {
                left: 30.0,
                top: 8.0,
                right: 230.0,
                bottom: 28.0,
            },
            &surf.palette.text_primary,
        );
        let argus_pill = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 236.0,
                top: 8.0,
                right: 298.0,
                bottom: 28.0,
            },
            radiusX: 6.0,
            radiusY: 6.0,
        };
        surf.d2d_ctx
            .FillRoundedRectangle(&argus_pill, &surf.palette.pill_bg);
        surf.d2d_ctx
            .DrawRoundedRectangle(&argus_pill, &surf.palette.rim_active, 1.0, None);
        draw_str(
            &surf.d2d_ctx,
            "Argus ↗",
            &fonts.small_center,
            argus_pill.rect,
            &surf.palette.accent,
        );

        // Row 1: Big Battery % + Power Status
        let bat_pct_str = format!("{}%", v.battery_percent);
        draw_str(
            &surf.d2d_ctx,
            &bat_pct_str,
            &fonts.med_hero,
            D2D_RECT_F {
                left: 16.0,
                top: 36.0,
                right: 86.0,
                bottom: 64.0,
            },
            &surf.palette.text_primary,
        );
        let power_eta = if v.ac_connected {
            "AC Power".to_string()
        } else if v.battery_remaining_secs > 60 {
            let h = v.battery_remaining_secs / 3600;
            let m = (v.battery_remaining_secs % 3600) / 60;
            format!("{}h {:02}m left", h, m)
        } else {
            "On Battery".to_string()
        };
        draw_str(
            &surf.d2d_ctx,
            &power_eta,
            &fonts.body,
            D2D_RECT_F {
                left: 82.0,
                top: 41.0,
                right: 218.0,
                bottom: 61.0,
            },
            &surf.palette.text_muted,
        );
        draw_str(
            &surf.d2d_ctx,
            if v.ac_connected {
                "AC Profile"
            } else {
                "DC Profile"
            },
            &fonts.mono_right,
            D2D_RECT_F {
                left: 210.0,
                top: 41.0,
                right: surf.width - 16.0,
                bottom: 61.0,
            },
            &surf.palette.text_dim,
        );

        // Battery level bar
        draw_bar(
            surf,
            16.0,
            68.0,
            surf.width - 32.0,
            6.0,
            v.battery_percent as f32 / 100.0,
            bat_brush,
        );

        // Clickable Power Mode Segmented Control: [ Eco | Balanced | Perf ]
        let seg_box = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 16.0,
                top: 82.0,
                right: surf.width - 16.0,
                bottom: 108.0,
            },
            radiusX: 8.0,
            radiusY: 8.0,
        };
        surf.d2d_ctx
            .FillRoundedRectangle(&seg_box, &surf.palette.subcard_bg);

        let modes = [
            (PowerMode::Efficiency, "Eco"),
            (PowerMode::Balanced, "Balanced"),
            (PowerMode::Performance, "Perf"),
        ];
        let seg_w = (surf.width - 36.0) / 3.0;
        for (idx, (mode, label)) in modes.iter().enumerate() {
            let sx = 18.0 + idx as f32 * seg_w;
            let active = v.power_mode == *mode;
            if active {
                let pill = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: sx,
                        top: 84.0,
                        right: sx + seg_w,
                        bottom: 106.0,
                    },
                    radiusX: 6.0,
                    radiusY: 6.0,
                };
                surf.d2d_ctx
                    .FillRoundedRectangle(&pill, &surf.palette.seg_active);
            }
            draw_str(
                &surf.d2d_ctx,
                label,
                &fonts.small_center,
                D2D_RECT_F {
                    left: sx,
                    top: 84.0,
                    right: sx + seg_w,
                    bottom: 106.0,
                },
                if active {
                    &surf.palette.text_primary
                } else {
                    &surf.palette.text_muted
                },
            );
        }

        // Section divider
        surf.d2d_ctx.DrawLine(
            D2D_POINT_2F { X: 16.0, Y: 118.0 },
            D2D_POINT_2F {
                X: surf.width - 16.0,
                Y: 118.0,
            },
            &surf.palette.divider,
            1.0,
            None,
        );

        // 2x2 Hardware Telemetry Grid matching SystemVitalsWidget.tsx
        let card_w = 135.0;
        let card_h = 66.0;
        let col1_x = 16.0;
        let col2_x = 161.0;
        let row1_y = 128.0;
        let row2_y = 204.0;

        let draw_subcard = |x: f32, y: f32| {
            let r = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + card_w,
                    bottom: y + card_h,
                },
                radiusX: 11.0,
                radiusY: 11.0,
            };
            surf.d2d_ctx
                .FillRoundedRectangle(&r, &surf.palette.subcard_bg);
            surf.d2d_ctx
                .DrawRoundedRectangle(&r, &surf.palette.subcard_rim, 1.0, None);
        };

        // 1. Top-Left: Thermals & CPU Load
        draw_subcard(col1_x, row1_y);
        draw_str(
            &surf.d2d_ctx,
            "Thermals",
            &fonts.small,
            D2D_RECT_F {
                left: col1_x + 9.0,
                top: row1_y + 6.0,
                right: col1_x + 70.0,
                bottom: row1_y + 22.0,
            },
            &surf.palette.text_muted,
        );
        draw_str(
            &surf.d2d_ctx,
            &format!("{:.0}% CPU", v.cpu_load_percent),
            &fonts.mono_right,
            D2D_RECT_F {
                left: col1_x + 64.0,
                top: row1_y + 6.0,
                right: col1_x + card_w - 9.0,
                bottom: row1_y + 22.0,
            },
            &surf.palette.accent,
        );
        draw_str(
            &surf.d2d_ctx,
            &format!("CPU {:.0}°  GPU {:.0}°", v.cpu_temp_c, v.gpu_temp_c),
            &fonts.mono_bold,
            D2D_RECT_F {
                left: col1_x + 9.0,
                top: row1_y + 25.0,
                right: col1_x + card_w - 8.0,
                bottom: row1_y + 44.0,
            },
            &surf.palette.text_primary,
        );
        draw_str(
            &surf.d2d_ctx,
            &format!(
                "{} threads · {}",
                v.cpu_cores,
                if v.thermal_live { "ACPI" } else { "Est." }
            ),
            &fonts.small,
            D2D_RECT_F {
                left: col1_x + 9.0,
                top: row1_y + 45.0,
                right: col1_x + card_w - 9.0,
                bottom: row1_y + 60.0,
            },
            &surf.palette.text_dim,
        );

        // 2. Top-Right: Memory Usage & Free GB
        draw_subcard(col2_x, row1_y);
        draw_str(
            &surf.d2d_ctx,
            "Memory",
            &fonts.small,
            D2D_RECT_F {
                left: col2_x + 9.0,
                top: row1_y + 6.0,
                right: col2_x + 76.0,
                bottom: row1_y + 22.0,
            },
            &surf.palette.text_muted,
        );
        draw_str(
            &surf.d2d_ctx,
            &format!("{}%", v.ram_load_percent),
            &fonts.mono_right,
            D2D_RECT_F {
                left: col2_x + 74.0,
                top: row1_y + 6.0,
                right: col2_x + card_w - 9.0,
                bottom: row1_y + 22.0,
            },
            &surf.palette.text_secondary,
        );
        draw_str(
            &surf.d2d_ctx,
            &format!("{:.1} / {:.0} GB", v.ram_used_gb, v.ram_total_gb),
            &fonts.mono_bold,
            D2D_RECT_F {
                left: col2_x + 9.0,
                top: row1_y + 25.0,
                right: col2_x + card_w - 8.0,
                bottom: row1_y + 44.0,
            },
            &surf.palette.text_primary,
        );
        draw_str(
            &surf.d2d_ctx,
            &format!("{:.1} GB free", v.ram_avail_gb),
            &fonts.small,
            D2D_RECT_F {
                left: col2_x + 9.0,
                top: row1_y + 45.0,
                right: col2_x + card_w - 9.0,
                bottom: row1_y + 60.0,
            },
            &surf.palette.text_dim,
        );

        // 3. Bottom-Left: Disk I/O (Real PDH NVMe/SSD Read/Write MB/s)
        draw_subcard(col1_x, row2_y);
        draw_str(
            &surf.d2d_ctx,
            "Disk I/O",
            &fonts.small,
            D2D_RECT_F {
                left: col1_x + 9.0,
                top: row2_y + 6.0,
                right: col1_x + card_w - 9.0,
                bottom: row2_y + 22.0,
            },
            &surf.palette.text_muted,
        );
        draw_str(
            &surf.d2d_ctx,
            &format!("R {:.1}", v.disk_read_mb_s),
            &fonts.mono_bold,
            D2D_RECT_F {
                left: col1_x + 9.0,
                top: row2_y + 25.0,
                right: col1_x + 70.0,
                bottom: row2_y + 44.0,
            },
            &surf.palette.text_primary,
        );
        draw_str(
            &surf.d2d_ctx,
            &format!("W {:.1}", v.disk_write_mb_s),
            &fonts.mono_right,
            D2D_RECT_F {
                left: col1_x + 68.0,
                top: row2_y + 25.0,
                right: col1_x + card_w - 9.0,
                bottom: row2_y + 44.0,
            },
            &surf.palette.text_secondary,
        );
        draw_str(
            &surf.d2d_ctx,
            "MB/s NVMe",
            &fonts.small,
            D2D_RECT_F {
                left: col1_x + 9.0,
                top: row2_y + 45.0,
                right: col1_x + card_w - 9.0,
                bottom: row2_y + 60.0,
            },
            &surf.palette.text_dim,
        );

        // 4. Bottom-Right: Network Up/Down (Real PDH NIC Mbps)
        draw_subcard(col2_x, row2_y);
        draw_str(
            &surf.d2d_ctx,
            "Network",
            &fonts.small,
            D2D_RECT_F {
                left: col2_x + 9.0,
                top: row2_y + 6.0,
                right: col2_x + card_w - 9.0,
                bottom: row2_y + 22.0,
            },
            &surf.palette.text_muted,
        );
        draw_str(
            &surf.d2d_ctx,
            &format!("↓ {:.1}", v.net_down_mbps),
            &fonts.mono_bold,
            D2D_RECT_F {
                left: col2_x + 9.0,
                top: row2_y + 25.0,
                right: col2_x + 74.0,
                bottom: row2_y + 44.0,
            },
            &surf.palette.accent,
        );
        draw_str(
            &surf.d2d_ctx,
            &format!("↑ {:.1}", v.net_up_mbps),
            &fonts.mono_right,
            D2D_RECT_F {
                left: col2_x + 68.0,
                top: row2_y + 25.0,
                right: col2_x + card_w - 9.0,
                bottom: row2_y + 44.0,
            },
            &surf.palette.emerald,
        );
        draw_str(
            &surf.d2d_ctx,
            "Mbps live",
            &fonts.small,
            D2D_RECT_F {
                left: col2_x + 9.0,
                top: row2_y + 45.0,
                right: col2_x + card_w - 9.0,
                bottom: row2_y + 60.0,
            },
            &surf.palette.text_dim,
        );

        finish_card(surf)
    }
}

fn hovered_calendar_date(surf: &WidgetSurface) -> Option<(i32, u32, u32)> {
    let mut cursor = POINT::default();
    let mut rect = RECT::default();
    unsafe {
        GetCursorPos(&mut cursor).ok()?;
        GetWindowRect(surf.hwnd, &mut rect).ok()?;
    }
    let x = (cursor.x - rect.left) as f32;
    let y = (cursor.y - rect.top) as f32;
    if x < 14.0 || x >= surf.width - 14.0 || !(60.0..231.0).contains(&y) {
        return None;
    }
    let col_width = (surf.width - 28.0) / 7.0;
    let col = ((x - 14.0) / col_width).floor() as i32;
    let row = ((y - 60.0) / 28.5).floor() as i32;
    let (year, month, _) = today_local();
    let date = row * 7 + col - day_of_week(year, month as i32, 1) + 1;
    (date > 0 && date <= days_in_month(year, month as i32)).then_some((year, month, date as u32))
}

fn render_calendar(
    surf: &WidgetSurface,
    fonts: &WidgetFonts,
    holidays: &[Holiday],
    hovered_date: Option<(i32, u32, u32)>,
    holiday_data_available: bool,
) -> windows::core::Result<()> {
    let mut st = LocalSystemTime::default();
    unsafe {
        GetLocalTime(&mut st);
    }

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
    let dow_names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let month_name = month_names
        .get((st.month as usize).saturating_sub(1))
        .copied()
        .unwrap_or("Month");
    let dow_name = dow_names
        .get(st.day_of_week as usize)
        .copied()
        .unwrap_or("Day");

    let hour12 = match st.hour % 12 {
        0 => 12,
        h => h,
    };
    let ampm = if st.hour >= 12 { "PM" } else { "AM" };
    let clock_str = format!("{:02}:{:02} {}", hour12, st.minute, ampm);
    let date_str = format!("{}, {} {} {}", dow_name, st.day, month_name, st.year);

    let first_dow = day_of_week(st.year as i32, st.month as i32, 1);
    let days_total = days_in_month(st.year as i32, st.month as i32);

    unsafe {
        draw_card_shell(surf, &surf.palette.accent);
        draw_str(
            &surf.d2d_ctx,
            &date_str.to_uppercase(),
            &fonts.kicker,
            D2D_RECT_F {
                left: 30.0,
                top: 8.0,
                right: 204.0,
                bottom: 28.0,
            },
            &surf.palette.text_muted,
        );
        draw_str(
            &surf.d2d_ctx,
            &clock_str,
            &fonts.mono_right,
            D2D_RECT_F {
                left: 204.0,
                top: 8.0,
                right: surf.width - 16.0,
                bottom: 28.0,
            },
            &surf.palette.accent,
        );

        let col_w = (surf.width - 28.0) / 7.0;
        let headers = ["S", "M", "T", "W", "T", "F", "S"];
        for (i, h) in headers.iter().enumerate() {
            let x = 14.0 + i as f32 * col_w;
            draw_str(
                &surf.d2d_ctx,
                h,
                &fonts.cal_head,
                D2D_RECT_F {
                    left: x,
                    top: 38.0,
                    right: x + col_w,
                    bottom: 56.0,
                },
                &surf.palette.text_muted,
            );
        }

        let start_y = 60.0;
        let row_h = 28.5;
        for d in 1..=days_total {
            let slot = (first_dow as usize) + (d as usize - 1);
            let col = slot % 7;
            let row = slot / 7;
            if row >= 6 {
                break;
            }
            let x = 14.0 + col as f32 * col_w;
            let y = start_y + row as f32 * row_h;

            let is_today = d as u16 == st.day;
            let date_key = format!("{:04}-{:02}-{:02}", st.year, st.month, d);
            let is_holiday = holidays.iter().any(|holiday| holiday.date == date_key);
            if is_today {
                let pill = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 6.0,
                        top: y + 2.0,
                        right: x + col_w - 6.0,
                        bottom: y + row_h - 3.0,
                    },
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                surf.d2d_ctx
                    .FillRoundedRectangle(&pill, &surf.palette.accent);
            } else if is_holiday {
                let pill = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 6.0,
                        top: y + 2.0,
                        right: x + col_w - 6.0,
                        bottom: y + row_h - 3.0,
                    },
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                surf.d2d_ctx
                    .FillRoundedRectangle(&pill, &surf.palette.amber);
            }

            let brush = if is_today {
                &surf.palette.bg
            } else if is_holiday {
                &surf.palette.bg
            } else {
                &surf.palette.text_primary
            };
            draw_str(
                &surf.d2d_ctx,
                &d.to_string(),
                &fonts.cal_cell,
                D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + col_w,
                    bottom: y + row_h,
                },
                brush,
            );
            if is_holiday {
                let dot = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: windows_numerics::Vector2 {
                        X: x + col_w * 0.5,
                        Y: y + row_h - 3.0,
                    },
                    radiusX: 1.5,
                    radiusY: 1.5,
                };
                surf.d2d_ctx.FillEllipse(&dot, &surf.palette.bg);
            }
        }

        if let Some((year, month, day)) = hovered_date {
            let date_key = format!("{year:04}-{month:02}-{day:02}");
            let matches: Vec<&Holiday> = holidays
                .iter()
                .filter(|holiday| holiday.date == date_key)
                .take(2)
                .collect();
            if !matches.is_empty() {
                let popup = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 12.0,
                        top: 232.0,
                        right: surf.width - 12.0,
                        bottom: surf.height - 6.0,
                    },
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                surf.d2d_ctx
                    .FillRoundedRectangle(&popup, &surf.palette.subcard_bg);
                surf.d2d_ctx
                    .DrawRoundedRectangle(&popup, &surf.palette.amber, 1.0, None);
                for (idx, holiday) in matches.iter().enumerate() {
                    let y = 234.0 + idx as f32 * 32.0;
                    draw_str(
                        &surf.d2d_ctx,
                        &holiday.name,
                        &fonts.small,
                        D2D_RECT_F {
                            left: 20.0,
                            top: y,
                            right: surf.width - 20.0,
                            bottom: y + 15.0,
                        },
                        &surf.palette.amber,
                    );
                    draw_str(
                        &surf.d2d_ctx,
                        &holiday.state_label(),
                        &fonts.small,
                        D2D_RECT_F {
                            left: 20.0,
                            top: y + 14.0,
                            right: surf.width - 20.0,
                            bottom: y + 30.0,
                        },
                        &surf.palette.text_secondary,
                    );
                }
            }
        }

        if holidays.is_empty() && !holiday_data_available {
            draw_str(
                &surf.d2d_ctx,
                "Holiday data unavailable - check your connection",
                &fonts.small_center,
                D2D_RECT_F {
                    left: 12.0,
                    top: 270.0,
                    right: surf.width - 12.0,
                    bottom: 298.0,
                },
                &surf.palette.text_muted,
            );
        }

        finish_card(surf)
    }
}

fn year_calendar_month_dimensions(width: f32, height: f32) -> (f32, f32) {
    let month_width = (width - YEAR_CALENDAR_MARGIN * 2.0 - YEAR_CALENDAR_GAP * 2.0) / 3.0;
    let month_height =
        (height - YEAR_CALENDAR_HEADER_H - YEAR_CALENDAR_MARGIN - YEAR_CALENDAR_GAP * 3.0) / 4.0;
    (month_width, month_height)
}

fn hovered_year_calendar_date(surf: &WidgetSurface, year: i32) -> Option<(i32, u32, u32)> {
    let mut cursor = POINT::default();
    let mut rect = RECT::default();
    unsafe {
        GetCursorPos(&mut cursor).ok()?;
        GetWindowRect(surf.hwnd, &mut rect).ok()?;
    }
    let x = (cursor.x - rect.left) as f32;
    let y = (cursor.y - rect.top) as f32;
    let (month_width, month_height) = year_calendar_month_dimensions(surf.width, surf.height);
    let col = ((x - YEAR_CALENDAR_MARGIN) / (month_width + YEAR_CALENDAR_GAP)).floor() as i32;
    let row = ((y - YEAR_CALENDAR_HEADER_H) / (month_height + YEAR_CALENDAR_GAP)).floor() as i32;
    if !(0..3).contains(&col) || !(0..4).contains(&row) {
        return None;
    }

    let month_left = YEAR_CALENDAR_MARGIN + col as f32 * (month_width + YEAR_CALENDAR_GAP);
    let month_top = YEAR_CALENDAR_HEADER_H + row as f32 * (month_height + YEAR_CALENDAR_GAP);
    let grid_left = month_left + 8.0;
    let grid_top = month_top + 37.0;
    let col_width = (month_width - 16.0) / 7.0;
    let row_height = (month_height - 41.0) / 6.0;
    if x < grid_left
        || x >= grid_left + col_width * 7.0
        || y < grid_top
        || y >= grid_top + row_height * 6.0
    {
        return None;
    }

    let month = (row * 3 + col + 1) as u32;
    let weekday = day_of_week(year, month as i32, 1) as i32;
    let calendar_col = ((x - grid_left) / col_width).floor() as i32;
    let calendar_row = ((y - grid_top) / row_height).floor() as i32;
    let day = calendar_row * 7 + calendar_col - weekday + 1;
    (day > 0 && day <= days_in_month(year, month as i32)).then_some((year, month, day as u32))
}

fn draw_year_calendar_nav_button(
    surf: &WidgetSurface,
    left: f32,
    right: f32,
    previous: bool,
    enabled: bool,
) {
    let rect = D2D_RECT_F {
        left,
        top: 7.0,
        right,
        bottom: 31.0,
    };
    let button = D2D1_ROUNDED_RECT {
        rect,
        radiusX: 7.0,
        radiusY: 7.0,
    };
    let stroke = if enabled {
        &surf.palette.subcard_rim
    } else {
        &surf.palette.rim
    };
    let arrow = if enabled {
        &surf.palette.text_muted
    } else {
        &surf.palette.text_dim
    };
    unsafe {
        surf.d2d_ctx
            .FillRoundedRectangle(&button, &surf.palette.subcard_bg);
        surf.d2d_ctx
            .DrawRoundedRectangle(&button, stroke, 1.0, None);
        let center_x = (left + right) / 2.0;
        let center_y = 19.0;
        let (outer_x, inner_x) = if previous {
            (center_x + 2.0, center_x - 2.0)
        } else {
            (center_x - 2.0, center_x + 2.0)
        };
        surf.d2d_ctx.DrawLine(
            D2D_POINT_2F {
                X: outer_x,
                Y: center_y - 4.0,
            },
            D2D_POINT_2F {
                X: inner_x,
                Y: center_y,
            },
            arrow,
            1.6,
            None,
        );
        surf.d2d_ctx.DrawLine(
            D2D_POINT_2F {
                X: inner_x,
                Y: center_y,
            },
            D2D_POINT_2F {
                X: outer_x,
                Y: center_y + 4.0,
            },
            arrow,
            1.6,
            None,
        );
    }
}

fn render_year_calendar(
    surf: &WidgetSurface,
    fonts: &WidgetFonts,
    holidays: &[Holiday],
    today: (i32, u32, u32),
    calendar_year: i32,
    hovered_date: Option<(i32, u32, u32)>,
    holiday_data_available: bool,
) -> windows::core::Result<()> {
    const MONTHS: [&str; 12] = [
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
    const WEEKDAYS: [&str; 7] = ["S", "M", "T", "W", "T", "F", "S"];
    let hovered_holidays: Vec<&Holiday> = hovered_date
        .map(|(year, month, day)| {
            let date_key = format!("{year:04}-{month:02}-{day:02}");
            holidays
                .iter()
                .filter(|holiday| holiday.date == date_key)
                .collect()
        })
        .unwrap_or_default();

    unsafe {
        draw_card_shell(surf, &surf.palette.accent);
        draw_str(
            &surf.d2d_ctx,
            &format!("{calendar_year} MALAYSIA HOLIDAYS"),
            &fonts.title,
            D2D_RECT_F {
                left: 46.0,
                top: 8.0,
                right: 270.0,
                bottom: 30.0,
            },
            &surf.palette.text_primary,
        );
        draw_year_calendar_nav_button(
            surf,
            YEAR_CALENDAR_PREV_LEFT,
            YEAR_CALENDAR_PREV_RIGHT,
            true,
            calendar_year > today.0,
        );
        draw_year_calendar_nav_button(
            surf,
            YEAR_CALENDAR_NEXT_LEFT,
            YEAR_CALENDAR_NEXT_RIGHT,
            false,
            calendar_year < today.0.saturating_add(1),
        );

        let close = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: surf.width - 40.0,
                top: 7.0,
                right: surf.width - 12.0,
                bottom: 31.0,
            },
            radiusX: 7.0,
            radiusY: 7.0,
        };
        surf.d2d_ctx
            .FillRoundedRectangle(&close, &surf.palette.subcard_bg);
        surf.d2d_ctx
            .DrawRoundedRectangle(&close, &surf.palette.subcard_rim, 1.0, None);
        draw_str(
            &surf.d2d_ctx,
            "×",
            &fonts.small_center,
            close.rect,
            &surf.palette.text_muted,
        );

        if !hovered_holidays.is_empty() {
            let (_, month, day) = hovered_date.unwrap_or((calendar_year, 1, 1));
            let month_name = MONTHS
                .get(month.saturating_sub(1) as usize)
                .copied()
                .unwrap_or("");
            let summary = hovered_holidays
                .iter()
                .map(|holiday| format!("{} ({})", holiday.name, holiday.state_label()))
                .collect::<Vec<_>>()
                .join("  ·  ");
            draw_str(
                &surf.d2d_ctx,
                &format!("{day:02} {month_name}  ·  {summary}"),
                &fonts.small,
                D2D_RECT_F {
                    left: 310.0,
                    top: 8.0,
                    right: surf.width - 48.0,
                    bottom: 30.0,
                },
                &surf.palette.amber,
            );
        } else if holiday_data_available {
            let legend_dot = D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    X: surf.width - 190.0,
                    Y: 19.0,
                },
                radiusX: 4.0,
                radiusY: 4.0,
            };
            surf.d2d_ctx.FillEllipse(&legend_dot, &surf.palette.amber);
            draw_str(
                &surf.d2d_ctx,
                "Public holiday",
                &fonts.small,
                D2D_RECT_F {
                    left: surf.width - 178.0,
                    top: 8.0,
                    right: surf.width - 48.0,
                    bottom: 30.0,
                },
                &surf.palette.text_muted,
            );
        } else {
            draw_str(
                &surf.d2d_ctx,
                "Holiday data unavailable",
                &fonts.small,
                D2D_RECT_F {
                    left: surf.width - 220.0,
                    top: 8.0,
                    right: surf.width - 48.0,
                    bottom: 30.0,
                },
                &surf.palette.text_muted,
            );
        }

        let month_gap_x = YEAR_CALENDAR_GAP;
        let month_gap_y = YEAR_CALENDAR_GAP;
        let (month_width, month_height) = year_calendar_month_dimensions(surf.width, surf.height);

        for month in 1..=12u32 {
            let month_index = (month - 1) as usize;
            let col = month_index % 3;
            let row = month_index / 3;
            let left = YEAR_CALENDAR_MARGIN + col as f32 * (month_width + month_gap_x);
            let top = YEAR_CALENDAR_HEADER_H + row as f32 * (month_height + month_gap_y);
            let panel = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left,
                    top,
                    right: left + month_width,
                    bottom: top + month_height,
                },
                radiusX: 10.0,
                radiusY: 10.0,
            };
            surf.d2d_ctx
                .FillRoundedRectangle(&panel, &surf.palette.subcard_bg);
            surf.d2d_ctx
                .DrawRoundedRectangle(&panel, &surf.palette.subcard_rim, 1.0, None);
            draw_str(
                &surf.d2d_ctx,
                MONTHS[month_index],
                &fonts.small,
                D2D_RECT_F {
                    left: left + 8.0,
                    top: top + 3.0,
                    right: left + month_width - 8.0,
                    bottom: top + 21.0,
                },
                &surf.palette.text_primary,
            );

            let first_weekday = day_of_week(calendar_year, month as i32, 1) as usize;
            let day_count = days_in_month(calendar_year, month as i32);
            let grid_left = left + 8.0;
            let col_width = (month_width - 16.0) / 7.0;
            let weekday_top = top + 22.0;
            let grid_top = top + 37.0;
            let row_height = (month_height - 41.0) / 6.0;

            for (weekday, label) in WEEKDAYS.iter().enumerate() {
                let x = grid_left + weekday as f32 * col_width;
                draw_str(
                    &surf.d2d_ctx,
                    label,
                    &fonts.cal_head,
                    D2D_RECT_F {
                        left: x,
                        top: weekday_top,
                        right: x + col_width,
                        bottom: weekday_top + 14.0,
                    },
                    &surf.palette.text_dim,
                );
            }

            for day in 1..=day_count {
                let slot = first_weekday + day as usize - 1;
                let x = grid_left + (slot % 7) as f32 * col_width;
                let y = grid_top + (slot / 7) as f32 * row_height;
                let date_key = format!("{calendar_year:04}-{month:02}-{day:02}");
                let is_holiday = holidays.iter().any(|holiday| holiday.date == date_key);
                let is_today =
                    today.0 == calendar_year && (today.1, today.2) == (month, day as u32);
                let cell = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + 2.0,
                        top: y + 1.0,
                        right: x + col_width - 2.0,
                        bottom: y + row_height - 1.0,
                    },
                    radiusX: 5.0,
                    radiusY: 5.0,
                };
                if is_today {
                    surf.d2d_ctx
                        .FillRoundedRectangle(&cell, &surf.palette.accent);
                } else if is_holiday {
                    surf.d2d_ctx
                        .FillRoundedRectangle(&cell, &surf.palette.amber);
                }
                draw_str(
                    &surf.d2d_ctx,
                    &day.to_string(),
                    &fonts.small_center,
                    D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + col_width,
                        bottom: y + row_height,
                    },
                    if is_today || is_holiday {
                        &surf.palette.bg
                    } else {
                        &surf.palette.text_primary
                    },
                );
            }
        }

        finish_card(surf)
    }
}

fn render_footprint(
    surf: &WidgetSurface,
    fonts: &WidgetFonts,
    v: &HardwareVitals,
) -> windows::core::Result<()> {
    unsafe {
        draw_card_shell(surf, &surf.palette.emerald);
        draw_str(
            &surf.d2d_ctx,
            "RESOURCE FOOTPRINT",
            &fonts.kicker,
            D2D_RECT_F {
                left: 30.0,
                top: 8.0,
                right: 196.0,
                bottom: 28.0,
            },
            &surf.palette.text_muted,
        );
        draw_str(
            &surf.d2d_ctx,
            "PURE RUST",
            &fonts.kicker_right,
            D2D_RECT_F {
                left: 196.0,
                top: 8.0,
                right: surf.width - 16.0,
                bottom: 28.0,
            },
            &surf.palette.emerald,
        );

        let ram_label = if v.process_ram_mb > 0.1 {
            format!("{:.1} MB", v.process_ram_mb)
        } else {
            "~18 MB".to_string()
        };
        draw_str(
            &surf.d2d_ctx,
            &ram_label,
            &fonts.hero,
            D2D_RECT_F {
                left: 16.0,
                top: 38.0,
                right: 194.0,
                bottom: 82.0,
            },
            &surf.palette.text_primary,
        );
        draw_str(
            &surf.d2d_ctx,
            "Working Set",
            &fonts.mono_right,
            D2D_RECT_F {
                left: 184.0,
                top: 52.0,
                right: surf.width - 16.0,
                bottom: 72.0,
            },
            &surf.palette.text_muted,
        );

        let pill = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 16.0,
                top: 90.0,
                right: surf.width - 16.0,
                bottom: 116.0,
            },
            radiusX: 9.0,
            radiusY: 9.0,
        };
        surf.d2d_ctx
            .FillRoundedRectangle(&pill, &surf.palette.pill_bg);
        draw_str(
            &surf.d2d_ctx,
            "Shared Direct2D + DComp • Zero WebView2",
            &fonts.mono,
            D2D_RECT_F {
                left: 24.0,
                top: 92.0,
                right: surf.width - 20.0,
                bottom: 114.0,
            },
            &surf.palette.accent,
        );

        finish_card(surf)
    }
}

#[allow(clippy::too_many_arguments)]
fn render_notes(
    surf: &WidgetSurface,
    fonts: &WidgetFonts,
    dwrite: &IDWriteFactory,
    visual_rows: &[VisualNoteRow],
    lines: &[NoteLine],
    scroll: usize,
    editing: bool,
    active_visual_idx: usize,
    cursor_col: usize,
    selection_bounds: Option<((usize, usize), (usize, usize))>,
    caret_on: bool,
    show_copied: bool,
    notes_on_top: bool,
) -> windows::core::Result<()> {
    unsafe {
        let pin_l = surf.width - 148.0;
        let pin_r = surf.width - 124.0;
        let task_l = surf.width - 119.0;
        let task_r = surf.width - 68.0;
        let copy_l = surf.width - 63.0;
        let copy_r = surf.width - 14.0;

        draw_card_shell(surf, &surf.palette.amber);
        draw_str(
            &surf.d2d_ctx,
            "Quick Scratchpad",
            &fonts.title,
            D2D_RECT_F {
                left: 28.0,
                top: 8.0,
                right: pin_l - 4.0,
                bottom: 28.0,
            },
            &surf.palette.text_primary,
        );

        // Header button 1: Pin icon for Always-on-Top
        let on_top_pill = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: pin_l,
                top: 8.0,
                right: pin_r,
                bottom: 28.0,
            },
            radiusX: 6.0,
            radiusY: 6.0,
        };
        surf.d2d_ctx.FillRoundedRectangle(
            &on_top_pill,
            if notes_on_top {
                &surf.palette.pill_bg
            } else {
                &surf.palette.subcard_bg
            },
        );
        surf.d2d_ctx.DrawRoundedRectangle(
            &on_top_pill,
            if notes_on_top {
                &surf.palette.rim_active
            } else {
                &surf.palette.subcard_rim
            },
            1.0,
            None,
        );
        draw_pin_icon(
            &surf.d2d_ctx,
            (pin_l + pin_r) * 0.5,
            18.0,
            notes_on_top,
            if notes_on_top {
                &surf.palette.accent
            } else {
                &surf.palette.text_muted
            },
        );

        // Header button 2: [+ Task]
        let add_task_pill = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: task_l,
                top: 8.0,
                right: task_r,
                bottom: 28.0,
            },
            radiusX: 6.0,
            radiusY: 6.0,
        };
        surf.d2d_ctx
            .FillRoundedRectangle(&add_task_pill, &surf.palette.subcard_bg);
        surf.d2d_ctx
            .DrawRoundedRectangle(&add_task_pill, &surf.palette.subcard_rim, 1.0, None);
        draw_str(
            &surf.d2d_ctx,
            "+ Task",
            &fonts.small_center,
            D2D_RECT_F {
                left: task_l,
                top: 8.0,
                right: task_r,
                bottom: 28.0,
            },
            &surf.palette.accent,
        );

        // Header button 3: [Copy] / [Saved]
        let copy_pill = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: copy_l,
                top: 8.0,
                right: copy_r,
                bottom: 28.0,
            },
            radiusX: 6.0,
            radiusY: 6.0,
        };
        surf.d2d_ctx
            .FillRoundedRectangle(&copy_pill, &surf.palette.subcard_bg);
        draw_str(
            &surf.d2d_ctx,
            if show_copied { "Saved" } else { "Copy" },
            &fonts.small_center,
            D2D_RECT_F {
                left: copy_l,
                top: 8.0,
                right: copy_r,
                bottom: 28.0,
            },
            if show_copied {
                &surf.palette.emerald
            } else {
                &surf.palette.text_muted
            },
        );

        // Inset editable hybrid Checklist + Note surface (grows dynamically with surf.height)
        let editor_bottom = (surf.height - 38.0).max(96.0);
        let editor_box = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 14.0,
                top: 38.0,
                right: surf.width - 14.0,
                bottom: editor_bottom,
            },
            radiusX: 11.0,
            radiusY: 11.0,
        };
        surf.d2d_ctx
            .FillRoundedRectangle(&editor_box, &surf.palette.subcard_bg);
        surf.d2d_ctx.DrawRoundedRectangle(
            &editor_box,
            if editing {
                &surf.palette.rim_active
            } else {
                &surf.palette.subcard_rim
            },
            1.0,
            None,
        );

        let mut total_tasks = 0usize;
        let mut done_tasks = 0usize;
        let mut total_chars = 0usize;
        for l in lines {
            total_chars += l.text.chars().count();
            if l.kind != LineKind::Note {
                total_tasks += 1;
                if l.kind == LineKind::Checked {
                    done_tasks += 1;
                }
            }
        }

        let visible_rows = (((editor_bottom - 48.0) / 21.0).floor().max(1.0)) as usize;
        let visible_slice = visual_rows
            .iter()
            .enumerate()
            .skip(scroll)
            .take(visible_rows);

        for (slot, (v_idx, vrow)) in visible_slice.enumerate() {
            let row_y = 43.0 + slot as f32 * 21.0;
            let kind = vrow.kind;
            let txt = vrow.text.as_str();
            let text_left = vrow.text_left;
            let is_active_row = editing && v_idx == active_visual_idx;

            if is_active_row {
                let hi = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 18.0,
                        top: row_y,
                        right: surf.width - 18.0,
                        bottom: row_y + 20.0,
                    },
                    radiusX: 5.0,
                    radiusY: 5.0,
                };
                surf.d2d_ctx
                    .FillRoundedRectangle(&hi, &surf.palette.track_bg);
            }

            if vrow.is_first_wrap && kind != LineKind::Note {
                // Draw interactive checkbox square (x: 22..35)
                let cb = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 22.0,
                        top: row_y + 3.5,
                        right: 35.0,
                        bottom: row_y + 16.5,
                    },
                    radiusX: 3.5,
                    radiusY: 3.5,
                };
                if kind == LineKind::Checked {
                    surf.d2d_ctx
                        .FillRoundedRectangle(&cb, &surf.palette.emerald);
                    // Crisp 2-segment checkmark
                    surf.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            X: 25.0,
                            Y: row_y + 10.0,
                        },
                        D2D_POINT_2F {
                            X: 27.6,
                            Y: row_y + 12.8,
                        },
                        &surf.palette.bg,
                        1.7,
                        None,
                    );
                    surf.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            X: 27.6,
                            Y: row_y + 12.8,
                        },
                        D2D_POINT_2F {
                            X: 32.2,
                            Y: row_y + 7.2,
                        },
                        &surf.palette.bg,
                        1.7,
                        None,
                    );
                } else {
                    surf.d2d_ctx
                        .DrawRoundedRectangle(&cb, &surf.palette.accent, 1.3, None);
                }
            }

            let text_brush = if kind == LineKind::Checked {
                &surf.palette.text_dim
            } else {
                &surf.palette.text_primary
            };

            let text_right = surf.width - 40.0;

            // Optional single-line or multi-line selection highlight
            if editing {
                if let Some(((sl, sc), (el, ec))) = selection_bounds {
                    if vrow.line_idx >= sl && vrow.line_idx <= el {
                        let line_sel_s = if vrow.line_idx == sl { sc } else { 0 };
                        let line_sel_e = if vrow.line_idx == el {
                            ec
                        } else {
                            vrow.char_end
                        };
                        let lo = line_sel_s.max(vrow.char_start);
                        let hi = line_sel_e.min(vrow.char_end);
                        if lo < hi {
                            let b0 = char_to_byte_idx(txt, lo - vrow.char_start);
                            let b1 = char_to_byte_idx(txt, hi - vrow.char_start);
                            let x0 = text_left
                                + measure_styled_width(
                                    dwrite,
                                    &fonts.body,
                                    &txt[..b0],
                                    &slice_bold_spans(&vrow.bold_spans, 0, lo - vrow.char_start),
                                );
                            let x1 = (text_left
                                + measure_styled_width(
                                    dwrite,
                                    &fonts.body,
                                    &txt[..b1],
                                    &slice_bold_spans(&vrow.bold_spans, 0, hi - vrow.char_start),
                                ))
                            .min(text_right);
                            if x1 > x0 + 1.0 {
                                let sel_box = D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: x0,
                                        top: row_y + 1.0,
                                        right: x1,
                                        bottom: row_y + 19.0,
                                    },
                                    radiusX: 3.0,
                                    radiusY: 3.0,
                                };
                                surf.d2d_ctx
                                    .FillRoundedRectangle(&sel_box, &surf.palette.pill_bg);
                            }
                        } else if vrow.line_idx < el && txt.is_empty() {
                            let sel_box = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: text_left,
                                    top: row_y + 1.0,
                                    right: text_left + 10.0,
                                    bottom: row_y + 19.0,
                                },
                                radiusX: 3.0,
                                radiusY: 3.0,
                            };
                            surf.d2d_ctx
                                .FillRoundedRectangle(&sel_box, &surf.palette.pill_bg);
                        }
                    }
                }
            }

            if txt.is_empty() && !is_active_row && vrow.is_first_wrap {
                let placeholder = if kind != LineKind::Note {
                    "Checklist item..."
                } else if vrow.line_idx == 0 {
                    "Click here to type notes..."
                } else {
                    ""
                };
                if !placeholder.is_empty() {
                    draw_str(
                        &surf.d2d_ctx,
                        placeholder,
                        &fonts.body,
                        D2D_RECT_F {
                            left: text_left,
                            top: row_y,
                            right: text_right,
                            bottom: row_y + 20.0,
                        },
                        &surf.palette.text_dim,
                    );
                }
            } else if !txt.is_empty() {
                if let Some(layout) = create_styled_layout(
                    dwrite,
                    &fonts.body,
                    txt,
                    &vrow.bold_spans,
                    (text_right - text_left).max(20.0),
                    20.0,
                ) {
                    surf.d2d_ctx.DrawTextLayout(
                        D2D_POINT_2F {
                            X: text_left,
                            Y: row_y,
                        },
                        &layout,
                        text_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                } else {
                    draw_str(
                        &surf.d2d_ctx,
                        txt,
                        &fonts.body,
                        D2D_RECT_F {
                            left: text_left,
                            top: row_y,
                            right: text_right,
                            bottom: row_y + 20.0,
                        },
                        text_brush,
                    );
                }
                if kind == LineKind::Checked {
                    let strike_w = measure_styled_width(dwrite, &fonts.body, txt, &vrow.bold_spans)
                        .min(text_right - text_left);
                    if strike_w > 2.0 {
                        surf.d2d_ctx.DrawLine(
                            D2D_POINT_2F {
                                X: text_left,
                                Y: row_y + 10.5,
                            },
                            D2D_POINT_2F {
                                X: text_left + strike_w,
                                Y: row_y + 10.5,
                            },
                            &surf.palette.text_dim,
                            1.0,
                            None,
                        );
                    }
                }
            }

            // Right-side subtle line-type toggle icon (click to switch Note <-> Checkbox)
            if vrow.is_first_wrap {
                let toggle_glyph = if kind == LineKind::Note { "☐" } else { "≡" };
                draw_str(
                    &surf.d2d_ctx,
                    toggle_glyph,
                    &fonts.small_center,
                    D2D_RECT_F {
                        left: surf.width - 38.0,
                        top: row_y,
                        right: surf.width - 18.0,
                        bottom: row_y + 20.0,
                    },
                    if is_active_row {
                        &surf.palette.accent
                    } else {
                        &surf.palette.text_dim
                    },
                );
            }

            // Pixel-exact blinking text caret when editing this wrapped row
            if is_active_row && caret_on {
                let local_col = cursor_col
                    .saturating_sub(vrow.char_start)
                    .min(txt.chars().count());
                let prefix_end = char_to_byte_idx(txt, local_col);
                let prefix_bold = slice_bold_spans(&vrow.bold_spans, 0, local_col);
                let prefix_w =
                    measure_styled_width(dwrite, &fonts.body, &txt[..prefix_end], &prefix_bold);
                let cx = (text_left + prefix_w).min(text_right - 1.0);
                surf.d2d_ctx.DrawLine(
                    D2D_POINT_2F {
                        X: cx,
                        Y: row_y + 3.0,
                    },
                    D2D_POINT_2F {
                        X: cx,
                        Y: row_y + 17.5,
                    },
                    &surf.palette.accent,
                    1.5,
                    None,
                );
            }
        }

        // Subtle vertical scrollbar thumb if total wrapped rows exceed max screen height
        if visual_rows.len() > visible_rows {
            let track_top = 44.0;
            let track_bot = editor_bottom - 6.0;
            let track_h = (track_bot - track_top).max(20.0);
            let frac = (visible_rows as f32 / visual_rows.len() as f32).clamp(0.10, 1.0);
            let thumb_h = (track_h * frac).max(16.0);
            let max_scroll = visual_rows.len().saturating_sub(visible_rows).max(1) as f32;
            let scroll_frac = (scroll as f32 / max_scroll).clamp(0.0, 1.0);
            let thumb_y = track_top + (track_h - thumb_h) * scroll_frac;
            let thumb = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: surf.width - 19.0,
                    top: thumb_y,
                    right: surf.width - 16.0,
                    bottom: thumb_y + thumb_h,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            };
            surf.d2d_ctx
                .FillRoundedRectangle(&thumb, &surf.palette.text_dim);
        }

        // Footer quick controls pinned cleanly to the bottom of the dynamically sized card
        let footer_top = (surf.height - 32.0).max(100.0);
        let footer_bot = (surf.height - 10.0).max(122.0);
        draw_str(
            &surf.d2d_ctx,
            "+ Check",
            &fonts.small,
            D2D_RECT_F {
                left: 16.0,
                top: footer_top,
                right: 72.0,
                bottom: footer_bot,
            },
            &surf.palette.accent,
        );
        draw_str(
            &surf.d2d_ctx,
            "+ Note",
            &fonts.small,
            D2D_RECT_F {
                left: 76.0,
                top: footer_top,
                right: 126.0,
                bottom: footer_bot,
            },
            &surf.palette.text_muted,
        );

        let footer_right = if editing {
            "Ctrl+B task · Esc".to_string()
        } else if total_tasks > 0 {
            format!("{}/{} done · {}c", done_tasks, total_tasks, total_chars)
        } else {
            format!("Saved · {} chars", total_chars)
        };
        draw_str(
            &surf.d2d_ctx,
            &footer_right,
            &fonts.small_right,
            D2D_RECT_F {
                left: 128.0,
                top: footer_top,
                right: surf.width - 16.0,
                bottom: footer_bot,
            },
            &surf.palette.text_dim,
        );

        // Subtle vertical resize grip on the right edge so extendable width is discoverable
        let mid_y = surf.height * 0.5;
        let gx = surf.width - 5.5;
        for dy in [-6.0_f32, 0.0, 6.0] {
            let dot = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: gx - 1.0,
                    top: mid_y + dy - 1.5,
                    right: gx + 1.0,
                    bottom: mid_y + dy + 1.5,
                },
                radiusX: 1.0,
                radiusY: 1.0,
            };
            surf.d2d_ctx
                .FillRoundedRectangle(&dot, &surf.palette.text_dim);
        }

        finish_card(surf)
    }
}

fn current_hhmm_string() -> String {
    let mut st = LocalSystemTime::default();
    unsafe {
        GetLocalTime(&mut st);
    }
    format!("{:02}:{:02}", st.hour, st.minute)
}

fn current_local_date_and_hour() -> (String, u16) {
    let mut st = LocalSystemTime::default();
    unsafe {
        GetLocalTime(&mut st);
    }
    (
        format!("{:04}-{:02}-{:02}", st.year, st.month, st.day),
        st.hour,
    )
}

fn malaysia_location_fallbacks(query: &str) -> Vec<&'static str> {
    match query.trim().to_ascii_lowercase().as_str() {
        "cyberjaya" => vec!["Putrajaya", "Sepang"],
        "kl" | "klcc" | "cheras" | "ampang" => vec!["Kuala Lumpur"],
        "pj" | "subang" | "subang jaya" | "puchong" | "damansara" | "shah alam" => {
            vec!["Petaling Jaya", "Petaling"]
        }
        "bangi" | "kajang" | "serdang" | "seri kembangan" => vec!["Hulu Langat", "Putrajaya"],
        "jb" => vec!["Johor Bahru"],
        "kk" => vec!["Kota Kinabalu"],
        "penang" => vec!["George Town", "Pulau Pinang"],
        "malacca" => vec!["Melaka"],
        _ => Vec::new(),
    }
}

fn query_met_forecast_by_id(location_id: &str) -> Option<Vec<MetForecastRecord>> {
    let path = format!(
        "/weather/forecast?contains={}@location__location_id&limit=14",
        url_encode_query(location_id)
    );
    let body = crate::lyrics::winhttp_https_get("api.data.gov.my", &path)?;
    serde_json::from_str::<Vec<MetForecastRecord>>(&body).ok()
}

fn query_met_forecast_by_name(query: &str) -> Option<Vec<MetForecastRecord>> {
    let path = format!(
        "/weather/forecast?icontains={}@location__location_name&limit=35",
        url_encode_query(query)
    );
    let body = crate::lyrics::winhttp_https_get("api.data.gov.my", &path)?;
    serde_json::from_str::<Vec<MetForecastRecord>>(&body).ok()
}

fn pick_best_met_record(
    records: Vec<MetForecastRecord>,
    query_hint: &str,
    today: &str,
) -> Option<MetForecastRecord> {
    if records.is_empty() {
        return None;
    }
    let hint_lower = query_hint.trim().to_ascii_lowercase();

    // First select the highest-scoring location_id so multi-day records aren't mixed across locations.
    let mut best_loc: Option<(i32, String)> = None;
    for r in &records {
        let loc_id = r
            .location
            .as_ref()
            .and_then(|l| l.location_id.as_deref())
            .unwrap_or("")
            .trim()
            .to_string();
        let loc_name = r
            .location
            .as_ref()
            .and_then(|l| l.location_name.as_deref())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let name_tier = if !hint_lower.is_empty() && loc_name == hint_lower {
            30
        } else if !hint_lower.is_empty() && loc_name.starts_with(&hint_lower) {
            20
        } else if !hint_lower.is_empty() && loc_name.contains(&hint_lower) {
            10
        } else {
            0
        };
        let gran_tier = if loc_id.starts_with("Tn") {
            3
        } else if loc_id.starts_with("Ds") {
            2
        } else if loc_id.starts_with("St") {
            1
        } else {
            0
        };
        let score = name_tier + gran_tier;
        if best_loc.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best_loc = Some((score, loc_id));
        }
    }

    let target_loc_id = best_loc.map(|(_, id)| id).unwrap_or_default();
    let matching: Vec<MetForecastRecord> = records
        .into_iter()
        .filter(|r| {
            let id = r
                .location
                .as_ref()
                .and_then(|l| l.location_id.as_deref())
                .unwrap_or("")
                .trim();
            target_loc_id.is_empty() || id == target_loc_id
        })
        .collect();

    let mut exact_today: Option<MetForecastRecord> = None;
    let mut earliest_future: Option<MetForecastRecord> = None;
    let mut latest_past: Option<MetForecastRecord> = None;

    for r in matching {
        let d = r.date.as_deref().unwrap_or("");
        if d == today {
            exact_today = Some(r);
            break;
        } else if d > today {
            let replace = earliest_future
                .as_ref()
                .and_then(|cur| cur.date.as_deref())
                .map(|cur_d| d < cur_d)
                .unwrap_or(true);
            if replace {
                earliest_future = Some(r);
            }
        } else {
            let replace = latest_past
                .as_ref()
                .and_then(|cur| cur.date.as_deref())
                .map(|cur_d| d > cur_d)
                .unwrap_or(true);
            if replace {
                latest_past = Some(r);
            }
        }
    }

    exact_today.or(earliest_future).or(latest_past)
}

fn met_forecast_to_english(bm: &str) -> String {
    let trimmed = bm.trim();
    if trimmed.is_empty() {
        return "Fair".to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("tiada hujan") {
        "Clear · No Rain".to_string()
    } else if lower.contains("ribut petir") || lower.contains("ribut") || lower.contains("petir") {
        if lower.contains("satu dua tempat") {
            "Isolated T-Storms".to_string()
        } else if lower.contains("beberapa tempat") {
            "Scattered T-Storms".to_string()
        } else {
            "Thunderstorms".to_string()
        }
    } else if lower.contains("hujan lebat") {
        "Heavy Rain".to_string()
    } else if lower.contains("gerimis") || lower.contains("renyai") {
        "Light Drizzle".to_string()
    } else if lower.contains("hujan") {
        if lower.contains("satu dua tempat") {
            "Isolated Rain".to_string()
        } else if lower.contains("beberapa tempat") {
            "Scattered Rain".to_string()
        } else {
            "Rain".to_string()
        }
    } else if lower.contains("jerebu") {
        "Hazy".to_string()
    } else if lower.contains("kabus") {
        "Foggy".to_string()
    } else if lower.contains("mendung") {
        "Overcast".to_string()
    } else if lower.contains("berawan") {
        "Cloudy".to_string()
    } else if lower.contains("berangin") {
        "Windy".to_string()
    } else {
        trimmed.to_string()
    }
}

fn met_slot_short(bm: &str) -> &'static str {
    let lower = bm.trim().to_ascii_lowercase();
    if lower.is_empty() {
        "--"
    } else if lower.contains("tiada hujan") || lower.contains("no rain") {
        "Clear"
    } else if lower.contains("ribut") || lower.contains("petir") || lower.contains("thunder") {
        "Storm"
    } else if lower.contains("hujan lebat") || lower.contains("heavy") {
        "Heavy"
    } else if lower.contains("gerimis") || lower.contains("renyai") || lower.contains("drizzle") {
        "Drizzle"
    } else if lower.contains("hujan") || lower.contains("rain") || lower.contains("shower") {
        "Rain"
    } else if lower.contains("jerebu")
        || lower.contains("kabus")
        || lower.contains("haze")
        || lower.contains("fog")
    {
        "Haze"
    } else if lower.contains("mendung") || lower.contains("berawan") || lower.contains("cloud") {
        "Cloudy"
    } else if lower.contains("berangin") || lower.contains("wind") {
        "Windy"
    } else {
        "Fair"
    }
}

fn fetch_met_warning_for(location_name: &str) -> Option<String> {
    let body = crate::lyrics::winhttp_https_get("api.data.gov.my", "/weather/warning?limit=5")?;
    let records = serde_json::from_str::<Vec<MetWarningRecord>>(&body).ok()?;
    let loc_lower = location_name.trim().to_ascii_lowercase();
    if loc_lower.len() < 3 {
        return None;
    }
    for w in records {
        let text_en = w.text_en.as_deref().unwrap_or("");
        let text_bm = w.text_bm.as_deref().unwrap_or("");
        let matches_loc = text_en.to_ascii_lowercase().contains(&loc_lower)
            || text_bm.to_ascii_lowercase().contains(&loc_lower);
        if !matches_loc {
            continue;
        }
        let raw_title = w
            .heading_en
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                w.warning_issue
                    .as_ref()
                    .and_then(|wi| wi.title_en.as_deref())
                    .filter(|s| !s.trim().is_empty())
            })
            .or_else(|| w.heading_bm.as_deref().filter(|s| !s.trim().is_empty()))
            .or_else(|| {
                w.warning_issue
                    .as_ref()
                    .and_then(|wi| wi.title_bm.as_deref())
                    .filter(|s| !s.trim().is_empty())
            })?;
        let trimmed = raw_title.trim();
        let short: String = if trimmed.chars().count() > 24 {
            let mut s: String = trimmed.chars().take(21).collect();
            s.push_str("...");
            s
        } else {
            trimmed.to_string()
        };
        return Some(short);
    }
    None
}

fn apply_met_record(
    state: &Arc<Mutex<LiveWeatherData>>,
    rec: MetForecastRecord,
    warning: Option<String>,
) {
    let (_, hour) = current_local_date_and_hour();
    let (period_label, raw_period_cond) = if (6..12).contains(&hour) {
        ("Morning", rec.morning_forecast.as_deref())
    } else if (12..19).contains(&hour) {
        ("Afternoon", rec.afternoon_forecast.as_deref())
    } else {
        ("Night", rec.night_forecast.as_deref())
    };
    let raw_cond = raw_period_cond
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            rec.summary_forecast
                .as_deref()
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("Tiada hujan");
    let cond = met_forecast_to_english(raw_cond);
    let resolved_name = rec
        .location
        .as_ref()
        .and_then(|l| l.location_name.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Malaysia".to_string());
    let resolved_id = rec
        .location
        .as_ref()
        .and_then(|l| l.location_id.clone())
        .unwrap_or_default();

    if let Ok(mut guard) = state.lock() {
        guard.city = resolved_name;
        guard.location_id = resolved_id;
        guard.date = rec.date.unwrap_or_default();
        guard.min_temp_c = rec.min_temp.unwrap_or(24.0);
        guard.max_temp_c = rec.max_temp.unwrap_or(guard.min_temp_c);
        guard.morning_forecast = rec.morning_forecast.unwrap_or_default();
        guard.afternoon_forecast = rec.afternoon_forecast.unwrap_or_default();
        guard.night_forecast = rec.night_forecast.unwrap_or_default();
        guard.active_period = period_label.to_string();
        guard.condition = cond.clone();
        guard.active_warning = warning;
        guard.updated_at = current_hhmm_string();
        guard.loaded = true;
        guard.status_hint.clear();
    }
    crate::wallpaper::set_live_weather_condition(&cond);
}

fn search_met_record(query: &str, location_id: &str) -> Option<MetForecastRecord> {
    let (today, _) = current_local_date_and_hour();
    if !location_id.trim().is_empty() {
        if let Some(records) = query_met_forecast_by_id(location_id) {
            if let Some(best) = pick_best_met_record(records, query, &today) {
                return Some(best);
            }
        }
    }
    if !query.trim().is_empty() {
        if let Some(records) = query_met_forecast_by_name(query) {
            if let Some(best) = pick_best_met_record(records, query, &today) {
                return Some(best);
            }
        }
        for alias in malaysia_location_fallbacks(query) {
            if let Some(records) = query_met_forecast_by_name(alias) {
                if let Some(best) = pick_best_met_record(records, alias, &today) {
                    return Some(best);
                }
            }
        }
    }
    None
}

fn fetch_weather_once(state: &Arc<Mutex<LiveWeatherData>>) {
    let (city, location_id) = match state.lock() {
        Ok(g) => (g.city.clone(), g.location_id.clone()),
        Err(_) => return,
    };

    let record = search_met_record(&city, &location_id).or_else(|| {
        let (today, _) = current_local_date_and_hour();
        query_met_forecast_by_name("Kuala Lumpur")
            .and_then(|recs| pick_best_met_record(recs, "Kuala Lumpur", &today))
    });

    if let Some(rec) = record {
        let loc_name = rec
            .location
            .as_ref()
            .and_then(|l| l.location_name.as_deref())
            .unwrap_or(&city);
        let warning = fetch_met_warning_for(loc_name);
        apply_met_record(state, rec, warning);
    } else if let Ok(mut guard) = state.lock() {
        guard.status_hint = "MET API offline".to_string();
    }
}

fn spawn_weather_worker(state: Arc<Mutex<LiveWeatherData>>) {
    std::thread::spawn(move || {
        loop {
            fetch_weather_once(&state);
            std::thread::sleep(Duration::from_secs(900));
        }
    });
}

fn trigger_weather_refresh(state: Arc<Mutex<LiveWeatherData>>) {
    if let Ok(mut g) = state.lock() {
        g.status_hint = "Refreshing...".to_string();
    }
    std::thread::spawn(move || {
        fetch_weather_once(&state);
    });
}

fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn spawn_city_search_and_fetch(state: Arc<Mutex<LiveWeatherData>>, query_city: String) {
    if let Ok(mut g) = state.lock() {
        g.status_hint = format!("Searching {}...", query_city);
    }
    std::thread::spawn(move || {
        if let Some(rec) = search_met_record(&query_city, "") {
            let resolved_name = rec
                .location
                .as_ref()
                .and_then(|l| l.location_name.clone())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| query_city.clone());
            let resolved_id = rec
                .location
                .as_ref()
                .and_then(|l| l.location_id.clone())
                .unwrap_or_default();
            VeloConfig::save_weather_location(&resolved_name, &resolved_id);
            let warning = fetch_met_warning_for(&resolved_name);
            apply_met_record(&state, rec, warning);
            return;
        }
        if let Ok(mut g) = state.lock() {
            g.status_hint = "MY location not found".to_string();
        }
    });
}

unsafe fn draw_pin_icon(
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
        // Top cap bar
        ctx.DrawLine(p(-3.2, -4.6), p(3.2, -4.6), brush, 1.6, None);
        // Pin body stem
        ctx.DrawLine(p(-1.5, -4.4), p(-1.5, 0.2), brush, 1.4, None);
        ctx.DrawLine(p(1.5, -4.4), p(1.5, 0.2), brush, 1.4, None);
        if pinned {
            ctx.DrawLine(p(0.0, -4.4), p(0.0, 0.2), brush, 1.8, None);
        }
        // Collar flare
        ctx.DrawLine(p(-4.0, 0.6), p(4.0, 0.6), brush, 1.6, None);
        // Needle tip
        ctx.DrawLine(p(0.0, 0.8), p(0.0, 5.4), brush, 1.4, None);
    }
}

fn clamp_pos(
    configured: [i32; 2],
    fallback_x: i32,
    fallback_y: i32,
    w: i32,
    h: i32,
    screen_w: i32,
    screen_h: i32,
) -> (i32, i32) {
    let is_unset = configured[0] == 0 && configured[1] == 0;
    let raw_x = if is_unset { fallback_x } else { configured[0] };
    let raw_y = if is_unset { fallback_y } else { configured[1] };

    let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(screen_w);
    let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(screen_h);

    let min_x = vx;
    let max_x = (vx + vw - w).max(min_x);
    let min_y = vy + 40;
    let max_y = (vy + vh - h - 8).max(min_y);
    (raw_x.clamp(min_x, max_x), raw_y.clamp(min_y, max_y))
}

fn days_in_month(year: i32, month: i32) -> i32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
            if leap { 29 } else { 28 }
        }
        _ => 30,
    }
}

/// Sakamoto's algorithm: returns 0 = Sunday .. 6 = Saturday.
fn day_of_week(mut y: i32, m: i32, d: i32) -> i32 {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    if m < 3 {
        y -= 1;
    }
    let idx = (m - 1).clamp(0, 11) as usize;
    (y + y / 4 - y / 100 + y / 400 + t[idx] + d).rem_euclid(7)
}

pub fn notes_file_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("velonotch-notes.txt")))
        .unwrap_or_else(|| PathBuf::from("velonotch-notes.txt"))
}

fn read_notes_file() -> (Vec<NoteLine>, Option<SystemTime>) {
    let path = notes_file_path();
    if !path.exists() {
        let starter = "[ ] Click a box to check off tasks\r\n[x] Select or place cursor & press **Ctrl+B** to bold\r\nClick anywhere here to type notes\r\n";
        let _ = fs::write(&path, starter);
    }
    let mtime = fs::metadata(&path).ok().and_then(|m| m.modified().ok());
    let raw = fs::read_to_string(&path).unwrap_or_default();
    let lines: Vec<NoteLine> = raw
        .lines()
        .map(|l| NoteLine::from_raw(l.trim_end_matches('\r')))
        .collect();
    if lines.is_empty() {
        (vec![NoteLine::from_raw("")], mtime)
    } else {
        (lines, mtime)
    }
}

pub fn open_notes_file() {
    let path = notes_file_path();
    if !path.exists() {
        let _ = read_notes_file();
    }
    let h = HSTRING::from(path.as_os_str());
    unsafe {
        let _ = ShellExecuteW(
            Some(HWND::default()),
            w!("open"),
            PCWSTR(h.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

unsafe fn persist_widget_position(hwnd: HWND) {
    unsafe {
        let raw = hwnd.0 as isize;
        let key = if raw == WEATHER_WIDGET_HWND.load(Ordering::SeqCst) {
            Some("weather")
        } else if raw == VITALS_WIDGET_HWND.load(Ordering::SeqCst) {
            Some("system_vitals")
        } else if raw == CALENDAR_WIDGET_HWND.load(Ordering::SeqCst) {
            Some("calendar_agenda")
        } else if raw == FOOTPRINT_WIDGET_HWND.load(Ordering::SeqCst) {
            Some("resource_footprint")
        } else if raw == NOTES_WIDGET_HWND.load(Ordering::SeqCst) {
            Some("scratchpad_notes")
        } else {
            None
        };
        if let Some(k) = key {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_ok() {
                VeloConfig::save_widget_position(k, rect.left, rect.top);
            }
        }
    }
}

unsafe extern "system" fn widget_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let raw = hwnd.0 as isize;
        match msg {
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;

                if raw == YEAR_CALENDAR_HWND.load(Ordering::SeqCst) {
                    let mut rect = RECT::default();
                    if GetWindowRect(hwnd, &mut rect).is_ok()
                        && (6.0..=34.0).contains(&y)
                        && x >= (rect.right - rect.left - 42) as f32
                    {
                        push_widget_event(WidgetEvent::YearCalendarClose);
                        return LRESULT(0);
                    }
                    if (6.0..=34.0).contains(&y)
                        && (YEAR_CALENDAR_PREV_LEFT..=YEAR_CALENDAR_PREV_RIGHT).contains(&x)
                    {
                        push_widget_event(WidgetEvent::YearCalendarPreviousYear);
                        return LRESULT(0);
                    }
                    if (6.0..=34.0).contains(&y)
                        && (YEAR_CALENDAR_NEXT_LEFT..=YEAR_CALENDAR_NEXT_RIGHT).contains(&x)
                    {
                        push_widget_event(WidgetEvent::YearCalendarNextYear);
                        return LRESULT(0);
                    }
                }

                // 0. Battery & System Vitals: Top-right "Argus ↗" button
                if raw == VITALS_WIDGET_HWND.load(Ordering::SeqCst)
                    && (6.0..=30.0).contains(&y)
                    && (234.0..=300.0).contains(&x)
                {
                    crate::argus_window::ArgusWindow::request_toggle();
                    return LRESULT(0);
                }

                // 1. Battery & System Vitals: Power Mode segmented buttons
                if raw == VITALS_WIDGET_HWND.load(Ordering::SeqCst)
                    && (80.0..=112.0).contains(&y)
                    && (16.0..=296.0).contains(&x)
                {
                    let mode = if x < 109.0 {
                        PowerMode::Efficiency
                    } else if x < 203.0 {
                        PowerMode::Balanced
                    } else {
                        PowerMode::Performance
                    };
                    push_widget_event(WidgetEvent::VitalsSetPower(mode));
                    return LRESULT(0);
                }

                // 2. Weather widget: Search button, Refresh button, City click, or Find button
                if raw == WEATHER_WIDGET_HWND.load(Ordering::SeqCst) {
                    if (6.0..=32.0).contains(&y) && (240.0..=270.0).contains(&x) {
                        if !WEATHER_SEARCH_ACTIVE.load(Ordering::SeqCst) {
                            let _ = SetForegroundWindow(hwnd);
                            let _ = SetFocus(Some(hwnd));
                        }
                        push_widget_event(WidgetEvent::WeatherToggleSearch);
                        return LRESULT(0);
                    }
                    if (6.0..=32.0).contains(&y) && (272.0..=302.0).contains(&x) {
                        push_widget_event(WidgetEvent::WeatherRefresh);
                        return LRESULT(0);
                    }
                    if WEATHER_SEARCH_ACTIVE.load(Ordering::SeqCst) && (40.0..=76.0).contains(&y) {
                        if x >= 238.0 {
                            push_widget_event(WidgetEvent::WeatherSubmit);
                        } else {
                            let _ = SetForegroundWindow(hwnd);
                            let _ = SetFocus(Some(hwnd));
                        }
                        return LRESULT(0);
                    }
                }

                // 3. Quick Scratchpad: right-edge resize grip, [Pin], [+ Task], [Copy], dynamic-height inline editor & checkboxes, [+ Check], [+ Note]
                if raw == NOTES_WIDGET_HWND.load(Ordering::SeqCst) {
                    let w = NOTES_WIDGET_W.load(Ordering::SeqCst) as f32;
                    let cur_h = NOTES_WIDGET_H.load(Ordering::SeqCst) as f32;
                    let editor_bottom = (cur_h - 38.0).max(96.0);
                    if x >= (w - 10.0) && y >= 10.0 && y <= cur_h - 6.0 {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        NOTES_RESIZE_START_X.store(pt.x, Ordering::SeqCst);
                        NOTES_RESIZE_START_W.store(w as i32, Ordering::SeqCst);
                        NOTES_RESIZING_W.store(true, Ordering::SeqCst);
                        SetCapture(hwnd);
                        return LRESULT(0);
                    }
                    if (6.0..=32.0).contains(&y) && ((w - 150.0)..=(w - 122.0)).contains(&x) {
                        push_widget_event(WidgetEvent::NotesToggleOnTop);
                        return LRESULT(0);
                    }
                    if (6.0..=32.0).contains(&y) && ((w - 121.0)..=(w - 66.0)).contains(&x) {
                        let _ = SetForegroundWindow(hwnd);
                        let _ = SetFocus(Some(hwnd));
                        push_widget_event(WidgetEvent::NotesAddTask);
                        return LRESULT(0);
                    }
                    if (6.0..=32.0).contains(&y) && ((w - 65.0)..=(w - 12.0)).contains(&x) {
                        push_widget_event(WidgetEvent::NotesCopy {
                            prefer_selection: false,
                        });
                        return LRESULT(0);
                    }
                    if (38.0..=editor_bottom).contains(&y) && (14.0..=(w - 14.0)).contains(&x) {
                        let _ = SetForegroundWindow(hwnd);
                        let _ = SetFocus(Some(hwnd));
                        push_widget_event(WidgetEvent::NotesClickBody(x, y));
                        if x > 40.0 && x < (w - 40.0) {
                            NOTES_DRAG_SELECTING.store(true, Ordering::SeqCst);
                            SetCapture(hwnd);
                        }
                        return LRESULT(0);
                    }
                    if ((editor_bottom + 2.0)..=(cur_h - 4.0)).contains(&y)
                        && (14.0..=74.0).contains(&x)
                    {
                        let _ = SetForegroundWindow(hwnd);
                        let _ = SetFocus(Some(hwnd));
                        push_widget_event(WidgetEvent::NotesAddTask);
                        return LRESULT(0);
                    }
                    if ((editor_bottom + 2.0)..=(cur_h - 4.0)).contains(&y)
                        && (75.0..=130.0).contains(&x)
                    {
                        let _ = SetForegroundWindow(hwnd);
                        let _ = SetFocus(Some(hwnd));
                        push_widget_event(WidgetEvent::NotesAddNote);
                        return LRESULT(0);
                    }
                }

                // Drag anywhere else (or header title bar) to reposition and auto-save to velonotch.toml
                let _ = ReleaseCapture();
                let _ = SendMessageW(
                    hwnd,
                    WM_NCLBUTTONDOWN,
                    Some(WPARAM(HTCAPTION as usize)),
                    Some(LPARAM(0)),
                );
                persist_widget_position(hwnd);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if raw == NOTES_WIDGET_HWND.load(Ordering::SeqCst) {
                    if NOTES_RESIZING_W.load(Ordering::SeqCst) {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let dx = pt.x - NOTES_RESIZE_START_X.load(Ordering::SeqCst);
                        let mut rect = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut rect);
                        let screen_w = GetSystemMetrics(SM_CXSCREEN).max(800);
                        let max_screen_w =
                            (screen_w - 8 - rect.left).max(NOTES_MIN_W).min(NOTES_MAX_W);
                        let new_w = (NOTES_RESIZE_START_W.load(Ordering::SeqCst) + dx)
                            .clamp(NOTES_MIN_W, max_screen_w);
                        push_widget_event(WidgetEvent::NotesResizeWidth(new_w));
                        return LRESULT(0);
                    }
                    if NOTES_DRAG_SELECTING.load(Ordering::SeqCst) {
                        let x = (lparam.0 & 0xFFFF) as i16 as f32;
                        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                        push_widget_event(WidgetEvent::NotesDragSelect(x, y));
                        return LRESULT(0);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONUP => {
                if NOTES_RESIZING_W.swap(false, Ordering::SeqCst) {
                    let _ = ReleaseCapture();
                    push_widget_event(WidgetEvent::NotesPersistWidth);
                    return LRESULT(0);
                }
                if NOTES_DRAG_SELECTING.swap(false, Ordering::SeqCst) {
                    let _ = ReleaseCapture();
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CAPTURECHANGED => {
                if NOTES_RESIZING_W.swap(false, Ordering::SeqCst) {
                    push_widget_event(WidgetEvent::NotesPersistWidth);
                }
                NOTES_DRAG_SELECTING.store(false, Ordering::SeqCst);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_SETCURSOR => {
                if raw == NOTES_WIDGET_HWND.load(Ordering::SeqCst)
                    && (lparam.0 & 0xFFFF) as u32 == HTCLIENT
                {
                    let mut pt = POINT::default();
                    let mut rect = RECT::default();
                    if GetCursorPos(&mut pt).is_ok() && GetWindowRect(hwnd, &mut rect).is_ok() {
                        let x = (pt.x - rect.left) as f32;
                        let y = (pt.y - rect.top) as f32;
                        let w = NOTES_WIDGET_W.load(Ordering::SeqCst) as f32;
                        let cur_h = NOTES_WIDGET_H.load(Ordering::SeqCst) as f32;
                        if NOTES_RESIZING_W.load(Ordering::SeqCst)
                            || (x >= (w - 10.0) && y >= 10.0 && y <= cur_h - 6.0)
                        {
                            if let Ok(cur) = LoadCursorW(None, IDC_SIZEWE) {
                                SetCursor(Some(cur));
                                return LRESULT(1);
                            }
                        }
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_EXITSIZEMOVE => {
                persist_widget_position(hwnd);
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                // Double-click title area opens raw .txt file; double-click text body selects word
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                if raw == NOTES_WIDGET_HWND.load(Ordering::SeqCst) {
                    let w = NOTES_WIDGET_W.load(Ordering::SeqCst) as f32;
                    let cur_h = NOTES_WIDGET_H.load(Ordering::SeqCst) as f32;
                    let editor_bottom = (cur_h - 38.0).max(96.0);
                    if y <= 34.0 && x < (w - 154.0).max(120.0) {
                        open_notes_file();
                    } else if (38.0..=editor_bottom).contains(&y) && x > 40.0 && x < (w - 40.0) {
                        let _ = SetForegroundWindow(hwnd);
                        let _ = SetFocus(Some(hwnd));
                        push_widget_event(WidgetEvent::NotesDoubleClickBody(x, y));
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                if raw == NOTES_WIDGET_HWND.load(Ordering::SeqCst) {
                    let delta = ((wparam.0 >> 16) as u16) as i16 as i32;
                    push_widget_event(WidgetEvent::NotesScroll(delta));
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    if !ch.is_control() {
                        if raw == NOTES_WIDGET_HWND.load(Ordering::SeqCst) {
                            push_widget_event(WidgetEvent::NotesChar(ch));
                            return LRESULT(0);
                        }
                        if raw == WEATHER_WIDGET_HWND.load(Ordering::SeqCst) {
                            push_widget_event(WidgetEvent::WeatherChar(ch));
                            return LRESULT(0);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                if raw == NOTES_WIDGET_HWND.load(Ordering::SeqCst) {
                    if ctrl && shift && vk == b'B' as u16 {
                        push_widget_event(WidgetEvent::NotesToggleCheckbox);
                    } else if ctrl && vk == b'A' as u16 {
                        push_widget_event(WidgetEvent::NotesSelectAll);
                    } else if ctrl && vk == b'B' as u16 {
                        push_widget_event(WidgetEvent::NotesToggleBold);
                    } else if ctrl && vk == b'V' as u16 {
                        push_widget_event(WidgetEvent::NotesPaste);
                    } else if ctrl && vk == b'C' as u16 {
                        push_widget_event(WidgetEvent::NotesCopy {
                            prefer_selection: true,
                        });
                    } else if ctrl && vk == b'X' as u16 {
                        push_widget_event(WidgetEvent::NotesCut);
                    } else if vk == VK_BACK.0 {
                        push_widget_event(WidgetEvent::NotesBackspace);
                    } else if vk == VK_DELETE.0 {
                        push_widget_event(WidgetEvent::NotesDelete);
                    } else if vk == VK_RETURN.0 {
                        push_widget_event(WidgetEvent::NotesEnter);
                    } else if vk == VK_UP.0 {
                        push_widget_event(WidgetEvent::NotesArrowUp { select: shift });
                    } else if vk == VK_DOWN.0 {
                        push_widget_event(WidgetEvent::NotesArrowDown { select: shift });
                    } else if vk == VK_LEFT.0 {
                        push_widget_event(WidgetEvent::NotesArrowLeft { select: shift });
                    } else if vk == VK_RIGHT.0 {
                        push_widget_event(WidgetEvent::NotesArrowRight { select: shift });
                    } else if vk == VK_HOME.0 {
                        push_widget_event(WidgetEvent::NotesHome { select: shift });
                    } else if vk == VK_END.0 {
                        push_widget_event(WidgetEvent::NotesEnd { select: shift });
                    } else if vk == VK_ESCAPE.0 {
                        push_widget_event(WidgetEvent::NotesBlur);
                    }
                    return LRESULT(0);
                }
                if raw == WEATHER_WIDGET_HWND.load(Ordering::SeqCst) {
                    if vk == VK_BACK.0 {
                        push_widget_event(WidgetEvent::WeatherBackspace);
                    } else if vk == VK_RETURN.0 {
                        push_widget_event(WidgetEvent::WeatherSubmit);
                    } else if vk == VK_ESCAPE.0 {
                        push_widget_event(WidgetEvent::WeatherCancel);
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) == 0 {
                    push_widget_event(WidgetEvent::NotesBlur);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
