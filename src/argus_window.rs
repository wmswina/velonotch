use crate::argus_backend::{
    AppGroupRow, ArgusSampler, DriveInfo, FileLockEntry, HistorySnapshot, NetConnEntry,
    ProcessEntry, ProcessPriority, ServiceEntry, ServiceState, StartupEntry, StartupScope,
    build_app_groups, build_process_tree, control_service_action, current_hhmmss,
    inspect_file_locks, kill_process_tree, sample_drives, sample_network_connections,
    sample_services, sample_startup_entries, set_process_eco_mode, set_process_priority,
    terminate_pid, toggle_startup_entry,
};
use crate::config::{PinnedAppEntry, VeloConfig};
use crate::dock_window;
use crate::gpu::GpuContext;
use crate::telemetry::{HardwareVitals, PowerMode, TelemetryReader};
use std::collections::{HashMap, HashSet, VecDeque};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::{DXGI_PRESENT, IDXGISwapChain1};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetFocus, VK_BACK, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_RETURN,
    VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetSystemMetrics, GetWindowRect, HMENU, HTCAPTION,
    RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOW, SendMessageW,
    SetForegroundWindow, ShowWindow, WM_CHAR, WM_DROPFILES, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_MOUSEWHEEL, WM_NCLBUTTONDOWN, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;
use windows_numerics::Vector2 as D2D_POINT_2F;

const HISTORY_LEN: usize = 300;
const ROW_H: f32 = 28.0;

static ARGUS_TOGGLE_REQ: AtomicBool = AtomicBool::new(false);
static ARGUS_CLICK_PENDING: AtomicBool = AtomicBool::new(false);
static ARGUS_CLICK_X: AtomicI32 = AtomicI32::new(0);
static ARGUS_CLICK_Y: AtomicI32 = AtomicI32::new(0);
static ARGUS_CLICK_CTRL: AtomicBool = AtomicBool::new(false);
static ARGUS_WHEEL_DELTA: AtomicI32 = AtomicI32::new(0);
static ARGUS_KEYS: OnceLock<Mutex<Vec<ArgusKey>>> = OnceLock::new();
static ARGUS_DROPPED_PATH: OnceLock<Mutex<Option<String>>> = OnceLock::new();

#[derive(Clone, Copy)]
enum ArgusKey {
    Char(char),
    Backspace,
    Paste,
    Escape,
    Up,
    Down,
    Enter,
}

fn push_argus_key(k: ArgusKey) {
    let q = ARGUS_KEYS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut g) = q.lock() {
        g.push(k);
    }
}

fn drain_argus_keys() -> Vec<ArgusKey> {
    let q = ARGUS_KEYS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut g) = q.lock() {
        std::mem::take(&mut *g)
    } else {
        Vec::new()
    }
}

fn take_dropped_path() -> Option<String> {
    let cell = ARGUS_DROPPED_PATH.get_or_init(|| Mutex::new(None));
    cell.lock().ok().and_then(|mut g| g.take())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArgusTab {
    Overview,
    Processes,
    Network,
    Services,
    Startup,
    FileLocks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProcViewMode {
    Flat,
    Tree,
    Apps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProcSort {
    Cpu,
    Ram,
    Handles,
    Name,
}

#[derive(Clone)]
enum ArgusHit {
    Close,
    Tab(ArgusTab),
    ProcView(ProcViewMode),
    SortBy(ProcSort),
    ToggleLeaksOnly,
    ClearSearch,
    SelectPid(u32),
    SelectAppGroup(u32, String),
    EndSelected,
    KillTreeSelected,
    CyclePrioritySelected,
    ToggleEcoSelected,
    PinSelected,
    OpenLocationSelected,
    ClearMultiSelect,
    ScrubHistory(f32),
    ResetScrubLive,
    SelectNetRow(usize),
    EndNetOwner,
    SelectService(usize),
    ServiceAction(&'static str),
    SelectStartup(usize),
    ToggleStartupItem,
    PasteLockPath,
    InspectLocks,
    KillLockPid(u32),
    KillAllLocks,
}

/// Ray-lea/Argus inspired native Windows system & process monitor rendered on Direct2D + DirectComposition.
pub struct ArgusWindow {
    hwnd: HWND,
    win_w: i32,
    win_h: i32,
    visible: bool,
    active_tab: ArgusTab,
    proc_view: ProcViewMode,
    sort_by: ProcSort,
    leaks_only: bool,
    search_query: String,
    scroll_offset: usize,
    selected_pid: Option<u32>,
    selected_pids: HashSet<u32>,
    selected_app_key: Option<String>,
    selected_net_idx: Option<usize>,
    selected_service_idx: Option<usize>,
    selected_startup_idx: Option<usize>,
    confirm_end_armed_at: Option<Instant>,
    status_banner: Option<(String, Instant)>,
    telemetry: TelemetryReader,
    sampler: ArgusSampler,
    vitals: HardwareVitals,
    gpu_pct: f32,
    core_loads: Vec<f32>,
    drives: Vec<DriveInfo>,
    history: VecDeque<HistorySnapshot>,
    scrub_idx: Option<usize>,
    processes: Vec<ProcessEntry>,
    app_groups: Vec<AppGroupRow>,
    net_conns: Vec<NetConnEntry>,
    services: Vec<ServiceEntry>,
    startup_items: Vec<StartupEntry>,
    lock_path: String,
    lock_results: Vec<FileLockEntry>,
    lock_last_status: String,
    last_sample_at: Instant,
    last_heavy_refresh: Instant,
    dirty: bool,
    last_hover_idx: Option<usize>,
    hits: Vec<(D2D_RECT_F, ArgusHit)>,
    d2d_ctx: ID2D1DeviceContext,
    swap_chain: IDXGISwapChain1,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    bg_brush: ID2D1SolidColorBrush,
    card_brush: ID2D1SolidColorBrush,
    row_alt_brush: ID2D1SolidColorBrush,
    row_sel_brush: ID2D1SolidColorBrush,
    rim_brush: ID2D1SolidColorBrush,
    accent_brush: ID2D1SolidColorBrush,
    accent_dim_brush: ID2D1SolidColorBrush,
    green_brush: ID2D1SolidColorBrush,
    amber_brush: ID2D1SolidColorBrush,
    danger_brush: ID2D1SolidColorBrush,
    text_brush: ID2D1SolidColorBrush,
    muted_brush: ID2D1SolidColorBrush,
    title_fmt: IDWriteTextFormat,
    header_fmt: IDWriteTextFormat,
    body_fmt: IDWriteTextFormat,
    right_fmt: IDWriteTextFormat,
    center_fmt: IDWriteTextFormat,
    big_num_fmt: IDWriteTextFormat,
}

impl ArgusWindow {
    pub fn request_toggle() {
        ARGUS_TOGGLE_REQ.store(true, Ordering::SeqCst);
    }

    pub fn take_toggle_request() -> bool {
        ARGUS_TOGGLE_REQ.swap(false, Ordering::SeqCst)
    }

    pub fn new(gpu: &GpuContext) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("VeloNotchArgusClass");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(argus_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN).max(900);
            let screen_h = GetSystemMetrics(SM_CYSCREEN).max(620);
            let win_w = 980.min(screen_w - 40);
            let win_h = 640.min(screen_h - 60);
            let win_x = (screen_w - win_w) / 2;
            let win_y = (screen_h - win_h) / 2;

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
                class_name,
                w!("Argus · VeloNotch System Monitor"),
                WS_POPUP,
                win_x,
                win_y,
                win_w,
                win_h,
                Some(HWND::default()),
                Some(HMENU::default()),
                Some(hinstance.into()),
                None,
            )?;

            DragAcceptFiles(hwnd, true);
            crate::argus_backend::allow_uipi_drag_drop(hwnd);

            let (swap_chain, d2d_ctx, dcomp_target, dcomp_visual) =
                gpu.create_composition_surface(hwnd, win_w as u32, win_h as u32)?;

            let bg_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.055,
                    g: 0.067,
                    b: 0.094,
                    a: 0.96,
                },
                None,
            )?;
            let card_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.086,
                    g: 0.102,
                    b: 0.141,
                    a: 0.95,
                },
                None,
            )?;
            let row_alt_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.03,
                },
                None,
            )?;
            let row_sel_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.376,
                    g: 0.804,
                    b: 1.0,
                    a: 0.18,
                },
                None,
            )?;
            let rim_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.12,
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
            let accent_dim_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.376,
                    g: 0.804,
                    b: 1.0,
                    a: 0.22,
                },
                None,
            )?;
            let green_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.28,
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
            let text_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.96,
                    g: 0.97,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )?;
            let muted_brush = d2d_ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.62,
                    g: 0.68,
                    b: 0.78,
                    a: 1.0,
                },
                None,
            )?;

            let title_fmt = make_text_fmt(
                gpu,
                16.0,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let header_fmt = make_text_fmt(
                gpu,
                11.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let body_fmt = make_text_fmt(
                gpu,
                12.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let right_fmt = make_text_fmt(
                gpu,
                12.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            )?;
            let center_fmt = make_text_fmt(
                gpu,
                11.5,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let big_num_fmt = make_text_fmt(
                gpu,
                22.0,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;

            let mut telemetry = TelemetryReader::new();
            let vitals = telemetry.sample();
            let mut win = Self {
                hwnd,
                win_w,
                win_h,
                visible: false,
                active_tab: ArgusTab::Overview,
                proc_view: ProcViewMode::Flat,
                sort_by: ProcSort::Cpu,
                leaks_only: false,
                search_query: String::new(),
                scroll_offset: 0,
                selected_pid: None,
                selected_pids: HashSet::new(),
                selected_app_key: None,
                selected_net_idx: None,
                selected_service_idx: None,
                selected_startup_idx: None,
                confirm_end_armed_at: None,
                status_banner: None,
                telemetry,
                sampler: ArgusSampler::new(),
                vitals,
                gpu_pct: 0.0,
                core_loads: Vec::new(),
                drives: Vec::new(),
                history: VecDeque::with_capacity(HISTORY_LEN + 4),
                scrub_idx: None,
                processes: Vec::new(),
                app_groups: Vec::new(),
                net_conns: Vec::new(),
                services: Vec::new(),
                startup_items: Vec::new(),
                lock_path: String::new(),
                lock_results: Vec::new(),
                lock_last_status:
                    "Drop any file here or paste a path to check Windows Restart Manager locks."
                        .to_string(),
                last_sample_at: Instant::now() - Duration::from_secs(2),
                last_heavy_refresh: Instant::now() - Duration::from_secs(10),
                dirty: true,
                last_hover_idx: None,
                hits: Vec::with_capacity(192),
                d2d_ctx,
                swap_chain,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                bg_brush,
                card_brush,
                row_alt_brush,
                row_sel_brush,
                rim_brush,
                accent_brush,
                accent_dim_brush,
                green_brush,
                amber_brush,
                danger_brush,
                text_brush,
                muted_brush,
                title_fmt,
                header_fmt,
                body_fmt,
                right_fmt,
                center_fmt,
                big_num_fmt,
            };
            win.sample_now();
            Ok(win)
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn show(&mut self) {
        if !self.visible {
            self.visible = true;
            self.dirty = true;
            self.confirm_end_armed_at = None;
            self.last_heavy_refresh = Instant::now() - Duration::from_secs(10);
            self.sample_now();
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOW);
                let _ = SetForegroundWindow(self.hwnd);
                let _ = SetFocus(Some(self.hwnd));
            }
        } else {
            unsafe {
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            self.confirm_end_armed_at = None;
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    pub fn toggle(&mut self) {
        if self.visible {
            self.hide();
        } else {
            self.show();
        }
    }

    fn set_banner(&mut self, msg: String) {
        self.status_banner = Some((msg, Instant::now() + Duration::from_secs(3)));
    }

    fn text_field_active(&self) -> bool {
        matches!(
            self.active_tab,
            ArgusTab::Processes
                | ArgusTab::Network
                | ArgusTab::Services
                | ArgusTab::Startup
                | ArgusTab::FileLocks
        )
    }

    fn active_input_mut(&mut self) -> &mut String {
        if self.active_tab == ArgusTab::FileLocks {
            &mut self.lock_path
        } else {
            &mut self.search_query
        }
    }

    fn refresh_file_locks(&mut self) {
        let p = self.lock_path.trim().trim_matches('"').to_string();
        if p.is_empty() {
            self.lock_results.clear();
            self.lock_last_status =
                "Enter or drop a file path to scan Windows Restart Manager locks.".to_string();
            return;
        }
        match inspect_file_locks(&p) {
            Ok(list) => {
                self.lock_last_status = if list.is_empty() {
                    format!("No active Windows Restart Manager locks detected for {}", p)
                } else {
                    format!("{} active lock(s) holding {}", list.len(), p)
                };
                self.lock_results = list;
            }
            Err(err) => {
                self.lock_results.clear();
                self.lock_last_status = err;
            }
        }
    }

    fn refresh_secondary_tab(&mut self, force: bool) {
        if !force && self.last_heavy_refresh.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_heavy_refresh = Instant::now();
        match self.active_tab {
            ArgusTab::Network => {
                let mut pid_map = HashMap::with_capacity(self.processes.len());
                for p in &self.processes {
                    pid_map.insert(p.pid, p.name.clone());
                }
                self.net_conns = sample_network_connections(&pid_map);
                self.dirty = true;
            }
            ArgusTab::Services => {
                self.services = sample_services();
                self.dirty = true;
            }
            ArgusTab::Startup => {
                self.startup_items = sample_startup_entries();
                self.dirty = true;
            }
            _ => {}
        }
    }

    pub fn poll_input(&mut self) {
        if let Some(dropped) = take_dropped_path() {
            if !self.visible {
                self.show();
            }
            self.active_tab = ArgusTab::FileLocks;
            self.lock_path = dropped;
            self.scroll_offset = 0;
            self.refresh_file_locks();
            self.dirty = true;
        }

        if !self.visible {
            ARGUS_CLICK_PENDING.store(false, Ordering::SeqCst);
            ARGUS_WHEEL_DELTA.store(0, Ordering::SeqCst);
            let _ = drain_argus_keys();
            return;
        }

        for key in drain_argus_keys() {
            self.dirty = true;
            match key {
                ArgusKey::Escape => {
                    if self.active_tab == ArgusTab::FileLocks && !self.lock_path.is_empty() {
                        self.lock_path.clear();
                        self.lock_results.clear();
                    } else if !self.search_query.is_empty() {
                        self.search_query.clear();
                        self.scroll_offset = 0;
                    } else if self.confirm_end_armed_at.is_some() {
                        self.confirm_end_armed_at = None;
                    } else if self.scrub_idx.is_some() {
                        self.scrub_idx = None;
                    } else {
                        self.hide();
                        return;
                    }
                }
                ArgusKey::Backspace => {
                    if self.text_field_active() {
                        self.active_input_mut().pop();
                        self.scroll_offset = 0;
                    }
                }
                ArgusKey::Char(ch) => {
                    if self.text_field_active() {
                        let max_len = if self.active_tab == ArgusTab::FileLocks {
                            240
                        } else {
                            40
                        };
                        let buf = self.active_input_mut();
                        if buf.chars().count() < max_len {
                            buf.push(ch);
                        }
                        self.scroll_offset = 0;
                    }
                }
                ArgusKey::Paste => {
                    if self.text_field_active() {
                        if let Some(clip) = crate::shelf::read_clipboard_text_preview() {
                            let clean: String = clip
                                .trim()
                                .trim_matches('"')
                                .chars()
                                .filter(|c| !c.is_control())
                                .take(240)
                                .collect();
                            if !clean.is_empty() {
                                if self.active_tab == ArgusTab::FileLocks {
                                    self.lock_path = clean;
                                    self.refresh_file_locks();
                                } else {
                                    self.search_query = clean.chars().take(40).collect();
                                    self.scroll_offset = 0;
                                }
                            }
                        }
                    }
                }
                ArgusKey::Up => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(1);
                }
                ArgusKey::Down => {
                    self.scroll_offset = self.scroll_offset.saturating_add(1);
                }
                ArgusKey::Enter => {
                    if self.active_tab == ArgusTab::FileLocks {
                        self.refresh_file_locks();
                    }
                }
            }
        }

        let wheel = ARGUS_WHEEL_DELTA.swap(0, Ordering::SeqCst);
        if wheel != 0 && self.active_tab != ArgusTab::Overview {
            if wheel < 0 {
                self.scroll_offset = self.scroll_offset.saturating_add(3);
            } else {
                self.scroll_offset = self.scroll_offset.saturating_sub(3);
            }
            self.dirty = true;
        }

        if ARGUS_CLICK_PENDING.swap(false, Ordering::SeqCst) {
            let x = ARGUS_CLICK_X.load(Ordering::SeqCst) as f32;
            let y = ARGUS_CLICK_Y.load(Ordering::SeqCst) as f32;
            let ctrl = ARGUS_CLICK_CTRL.swap(false, Ordering::SeqCst);

            let hit = self
                .hits
                .iter()
                .rev()
                .find(|(r, _)| point_in(x, y, *r))
                .map(|(r, action)| (*r, action.clone()));

            if let Some((rect, action)) = hit {
                if !matches!(action, ArgusHit::EndSelected) {
                    self.confirm_end_armed_at = None;
                }
                self.handle_hit(action, x, rect, ctrl);
                self.dirty = true;
            }
        }
    }

    fn handle_hit(&mut self, action: ArgusHit, click_x: f32, rect: D2D_RECT_F, ctrl: bool) {
        match action {
            ArgusHit::Close => self.hide(),
            ArgusHit::Tab(tab) => {
                self.active_tab = tab;
                self.scroll_offset = 0;
                self.refresh_secondary_tab(true);
            }
            ArgusHit::ProcView(mode) => {
                self.proc_view = mode;
                self.scroll_offset = 0;
                self.selected_app_key = None;
            }
            ArgusHit::SortBy(sort) => {
                self.sort_by = sort;
                self.sort_processes();
            }
            ArgusHit::ToggleLeaksOnly => {
                self.leaks_only = !self.leaks_only;
                self.scroll_offset = 0;
            }
            ArgusHit::ClearSearch => {
                self.search_query.clear();
                self.scroll_offset = 0;
            }
            ArgusHit::SelectPid(pid) => {
                self.selected_app_key = None;
                if ctrl {
                    if self.selected_pids.contains(&pid) {
                        self.selected_pids.remove(&pid);
                    } else {
                        self.selected_pids.insert(pid);
                    }
                    self.selected_pid = Some(pid);
                } else {
                    self.selected_pids.clear();
                    self.selected_pids.insert(pid);
                    self.selected_pid = Some(pid);
                }
            }
            ArgusHit::SelectAppGroup(primary_pid, key) => {
                self.selected_pids.clear();
                if let Some(grp) = self.app_groups.iter().find(|g| g.key == key) {
                    for &p in &grp.pids {
                        self.selected_pids.insert(p);
                    }
                }
                self.selected_pid = Some(primary_pid);
                self.selected_app_key = Some(key);
            }
            ArgusHit::ClearMultiSelect => {
                self.selected_pids.clear();
                self.selected_pid = None;
                self.selected_app_key = None;
            }
            ArgusHit::EndSelected => {
                let targets = self.active_target_pids();
                if targets.is_empty() {
                    return;
                }
                let armed = self
                    .confirm_end_armed_at
                    .map(|t| t.elapsed() < Duration::from_secs(4))
                    .unwrap_or(false);
                if armed {
                    let mut killed = 0usize;
                    for &pid in &targets {
                        if terminate_pid(pid) {
                            killed += 1;
                        }
                    }
                    self.confirm_end_armed_at = None;
                    if killed > 0 {
                        self.set_banner(format!("Ended {} process(es)", killed));
                        self.selected_pids.clear();
                        self.selected_pid = None;
                        self.selected_app_key = None;
                        self.sample_now();
                    } else {
                        self.set_banner("Access denied ending selected process(es)".to_string());
                    }
                } else {
                    self.confirm_end_armed_at = Some(Instant::now());
                }
            }
            ArgusHit::KillTreeSelected => {
                let Some(pid) = self.selected_pid else {
                    return;
                };
                let killed = kill_process_tree(pid, &self.processes);
                if killed > 0 {
                    self.set_banner(format!("Killed tree ({} process(es))", killed));
                    self.selected_pids.clear();
                    self.selected_pid = None;
                    self.sample_now();
                } else {
                    self.set_banner("Unable to kill process tree (access denied)".to_string());
                }
            }
            ArgusHit::CyclePrioritySelected => {
                let targets = self.active_target_pids();
                let Some(&first) = targets.first() else {
                    return;
                };
                let current = self
                    .processes
                    .iter()
                    .find(|p| p.pid == first)
                    .map(|p| p.priority)
                    .unwrap_or(ProcessPriority::Normal);
                let next = current.next_cycle();
                let mut changed = 0usize;
                for pid in targets {
                    if set_process_priority(pid, next) {
                        changed += 1;
                    }
                }
                if changed > 0 {
                    self.set_banner(format!("Priority -> {} ({} proc)", next.label(), changed));
                    self.sample_now();
                } else {
                    self.set_banner("Cannot change priority (protected or elevated)".to_string());
                }
            }
            ArgusHit::ToggleEcoSelected => {
                let targets = self.active_target_pids();
                let Some(&first) = targets.first() else {
                    return;
                };
                let currently_eco = self.sampler.eco_pids.contains(&first);
                let enable = !currently_eco;
                let mut changed = 0usize;
                for pid in targets {
                    if set_process_eco_mode(pid, enable) {
                        if enable {
                            self.sampler.eco_pids.insert(pid);
                        } else {
                            self.sampler.eco_pids.remove(&pid);
                        }
                        changed += 1;
                    }
                }
                if changed > 0 {
                    self.set_banner(format!(
                        "Eco Mode {} ({} proc)",
                        if enable { "ON" } else { "OFF" },
                        changed
                    ));
                    self.sample_now();
                } else {
                    self.set_banner("Unable to toggle Eco Mode (access denied)".to_string());
                }
            }
            ArgusHit::PinSelected => {
                let Some(pid) = self.selected_pid else {
                    return;
                };
                if let Some(p) = self.processes.iter().find(|p| p.pid == pid) {
                    if p.exe_path.is_empty() {
                        self.set_banner("Protected system process cannot be pinned".to_string());
                    } else {
                        let id = p.exe_path.to_ascii_lowercase();
                        let display = p.name.strip_suffix(".exe").unwrap_or(&p.name).to_string();
                        let mut pinned = VeloConfig::load_pinned_apps();
                        if pinned.iter().any(|x| x.id == id) {
                            self.set_banner(format!("{} is already pinned", display));
                        } else {
                            pinned.push(PinnedAppEntry {
                                id,
                                name: display.clone(),
                                target: p.exe_path.clone(),
                            });
                            VeloConfig::save_pinned_apps(&pinned);
                            dock_window::request_reload_pinned();
                            self.set_banner(format!("Pinned {} to Dock", display));
                        }
                    }
                }
            }
            ArgusHit::OpenLocationSelected => {
                let Some(pid) = self.selected_pid else {
                    return;
                };
                if let Some(p) = self.processes.iter().find(|p| p.pid == pid) {
                    if !p.exe_path.is_empty() {
                        let arg = format!("/select,\"{}\"", p.exe_path);
                        let _ = Command::new("explorer.exe").raw_arg(&arg).spawn();
                    }
                }
            }
            ArgusHit::ScrubHistory(_pct_unused) => {
                if !self.history.is_empty() {
                    let frac =
                        ((click_x - rect.left) / (rect.right - rect.left).max(1.0)).clamp(0.0, 1.0);
                    let idx = ((frac * (self.history.len().saturating_sub(1)) as f32).round()
                        as usize)
                        .min(self.history.len() - 1);
                    self.scrub_idx = Some(idx);
                }
            }
            ArgusHit::ResetScrubLive => {
                self.scrub_idx = None;
            }
            ArgusHit::SelectNetRow(idx) => {
                self.selected_net_idx = Some(idx);
            }
            ArgusHit::EndNetOwner => {
                if let Some(idx) = self.selected_net_idx {
                    let filtered = self.filtered_net_indices();
                    if let Some(&real_idx) = filtered.get(idx) {
                        let pid = self.net_conns[real_idx].pid;
                        let pname = self.net_conns[real_idx].proc_name.clone();
                        if pid > 4 && terminate_pid(pid) {
                            self.set_banner(format!("Ended {} (PID {})", pname, pid));
                            self.refresh_secondary_tab(true);
                        } else {
                            self.set_banner(format!("Cannot end PID {} (protected)", pid));
                        }
                    }
                }
            }
            ArgusHit::SelectService(idx) => {
                self.selected_service_idx = Some(idx);
            }
            ArgusHit::ServiceAction(act) => {
                if let Some(idx) = self.selected_service_idx {
                    let filtered = self.filtered_service_indices();
                    if let Some(&real_idx) = filtered.get(idx) {
                        let name = self.services[real_idx].name.clone();
                        let (_ok, msg) = control_service_action(&name, act);
                        self.set_banner(msg);
                        self.refresh_secondary_tab(true);
                    }
                }
            }
            ArgusHit::SelectStartup(idx) => {
                self.selected_startup_idx = Some(idx);
            }
            ArgusHit::ToggleStartupItem => {
                if let Some(idx) = self.selected_startup_idx {
                    let filtered = self.filtered_startup_indices();
                    if let Some(&real_idx) = filtered.get(idx) {
                        let entry = self.startup_items[real_idx].clone();
                        let (_ok, msg) = toggle_startup_entry(&entry);
                        self.set_banner(msg);
                        self.refresh_secondary_tab(true);
                    }
                }
            }
            ArgusHit::PasteLockPath => {
                if let Some(clip) = crate::shelf::read_clipboard_text_preview() {
                    let clean: String = clip
                        .trim()
                        .trim_matches('"')
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(240)
                        .collect();
                    if !clean.is_empty() {
                        self.lock_path = clean;
                        self.refresh_file_locks();
                    }
                }
            }
            ArgusHit::InspectLocks => {
                self.refresh_file_locks();
            }
            ArgusHit::KillLockPid(pid) => {
                if terminate_pid(pid) {
                    self.set_banner(format!("Released lock by terminating PID {}", pid));
                    self.refresh_file_locks();
                } else {
                    self.set_banner(format!("Failed to terminate PID {} (access denied)", pid));
                }
            }
            ArgusHit::KillAllLocks => {
                let pids: Vec<u32> = self.lock_results.iter().map(|l| l.pid).collect();
                let mut killed = 0usize;
                for pid in pids {
                    if terminate_pid(pid) {
                        killed += 1;
                    }
                }
                self.set_banner(format!("Terminated {} locking process(es)", killed));
                self.refresh_file_locks();
            }
        }
    }

    fn active_target_pids(&self) -> Vec<u32> {
        if !self.selected_pids.is_empty() {
            let mut v: Vec<u32> = self.selected_pids.iter().copied().collect();
            v.sort_unstable();
            v
        } else if let Some(p) = self.selected_pid {
            vec![p]
        } else {
            Vec::new()
        }
    }

    pub fn tick_and_render(&mut self, cursor: POINT) -> windows::core::Result<()> {
        if !self.visible {
            return Ok(());
        }

        if self.last_sample_at.elapsed() >= Duration::from_secs(1) {
            self.sample_now();
        }
        self.refresh_secondary_tab(false);

        if let Some((_, expires)) = &self.status_banner {
            if Instant::now() >= *expires {
                self.status_banner = None;
                self.dirty = true;
            }
        }
        if let Some(armed) = self.confirm_end_armed_at {
            if armed.elapsed() >= Duration::from_secs(4) {
                self.confirm_end_armed_at = None;
                self.dirty = true;
            }
        }

        let mut win_rect = RECT::default();
        let (local_x, local_y) = if unsafe { GetWindowRect(self.hwnd, &mut win_rect).is_ok() } {
            (
                (cursor.x - win_rect.left) as f32,
                (cursor.y - win_rect.top) as f32,
            )
        } else {
            (-1.0, -1.0)
        };

        let hover_idx = self
            .hits
            .iter()
            .rposition(|(r, _)| point_in(local_x, local_y, *r));
        if !self.dirty && hover_idx == self.last_hover_idx {
            return Ok(());
        }
        self.dirty = false;
        self.last_hover_idx = hover_idx;

        self.hits.clear();
        let w = self.win_w as f32;
        let h = self.win_h as f32;

        unsafe {
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            let frame = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 1.0,
                    top: 1.0,
                    right: w - 1.0,
                    bottom: h - 1.0,
                },
                radiusX: 18.0,
                radiusY: 18.0,
            };
            self.d2d_ctx.FillRoundedRectangle(&frame, &self.bg_brush);
            self.d2d_ctx
                .DrawRoundedRectangle(&frame, &self.rim_brush, 1.0, None);

            // Header strip
            self.draw_text(
                "ARGUS · WINDOWS SYSTEM MONITOR",
                &self.title_fmt,
                D2D_RECT_F {
                    left: 22.0,
                    top: 12.0,
                    right: 440.0,
                    bottom: 38.0,
                },
                &self.text_brush,
            );
            let sub = format!(
                "CPU {:.1}% ({}c)  ·  GPU {:.1}%  ·  RAM {:.1}/{:.1} GB  ·  {} Procs  ·  Ctrl+Shift+A",
                self.vitals.cpu_load_percent,
                self.vitals.cpu_cores,
                self.gpu_pct,
                self.vitals.ram_used_gb,
                self.vitals.ram_total_gb,
                self.processes.len(),
            );
            self.draw_text(
                &sub,
                &self.header_fmt,
                D2D_RECT_F {
                    left: 22.0,
                    top: 36.0,
                    right: w - 90.0,
                    bottom: 54.0,
                },
                &self.muted_brush,
            );

            // Close button
            let close_r = D2D_RECT_F {
                left: w - 46.0,
                top: 14.0,
                right: w - 18.0,
                bottom: 40.0,
            };
            let close_hover = point_in(local_x, local_y, close_r);
            self.draw_pill(
                close_r,
                8.0,
                if close_hover {
                    &self.danger_brush
                } else {
                    &self.card_brush
                },
                true,
            );
            self.draw_text("✕", &self.center_fmt, close_r, &self.text_brush);
            self.hits.push((close_r, ArgusHit::Close));

            // 6 Navigation Tab Pills
            let tabs = [
                (ArgusTab::Overview, "Overview"),
                (ArgusTab::Processes, "Processes"),
                (ArgusTab::Network, "Network"),
                (ArgusTab::Services, "Services"),
                (ArgusTab::Startup, "Startup"),
                (ArgusTab::FileLocks, "File Locks"),
            ];
            let mut tx = 22.0;
            for (tab, label) in tabs {
                let tw = if label.len() > 8 { 98.0 } else { 88.0 };
                let r = D2D_RECT_F {
                    left: tx,
                    top: 60.0,
                    right: tx + tw,
                    bottom: 88.0,
                };
                let active = self.active_tab == tab;
                let hovered = point_in(local_x, local_y, r);
                let bg = if active {
                    &self.accent_dim_brush
                } else if hovered {
                    &self.row_alt_brush
                } else {
                    &self.card_brush
                };
                self.draw_pill(r, 9.0, bg, true);
                if active {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: r,
                        radiusX: 9.0,
                        radiusY: 9.0,
                    };
                    self.d2d_ctx
                        .DrawRoundedRectangle(&rr, &self.accent_brush, 1.1, None);
                }
                self.draw_text(
                    label,
                    &self.center_fmt,
                    r,
                    if active {
                        &self.accent_brush
                    } else {
                        &self.text_brush
                    },
                );
                self.hits.push((r, ArgusHit::Tab(tab)));
                tx += tw + 8.0;
            }

            if let Some((msg, _)) = &self.status_banner {
                self.draw_text(
                    msg,
                    &self.right_fmt,
                    D2D_RECT_F {
                        left: tx + 6.0,
                        top: 60.0,
                        right: w - 22.0,
                        bottom: 88.0,
                    },
                    &self.green_brush,
                );
            }

            match self.active_tab {
                ArgusTab::Overview => self.render_overview(local_x, local_y),
                ArgusTab::Processes => self.render_processes(local_x, local_y),
                ArgusTab::Network => self.render_network(local_x, local_y),
                ArgusTab::Services => self.render_services(local_x, local_y),
                ArgusTab::Startup => self.render_startup(local_x, local_y),
                ArgusTab::FileLocks => self.render_file_locks(local_x, local_y),
            }

            self.d2d_ctx.EndDraw(None, None)?;
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        Ok(())
    }

    unsafe fn render_overview(&mut self, local_x: f32, local_y: f32) {
        unsafe {
            let w = self.win_w as f32;
            let h = self.win_h as f32;
            let gap = 12.0;
            let card_w3 = (w - 44.0 - gap * 2.0) / 3.0;
            let top1 = 98.0;
            let card_h1 = 148.0;

            let snap = self.scrub_idx.and_then(|i| self.history.get(i)).cloned();
            let cpu_pct = snap
                .as_ref()
                .map(|s| s.cpu_pct)
                .unwrap_or(self.vitals.cpu_load_percent);
            let ram_pct = snap
                .as_ref()
                .map(|s| s.ram_pct)
                .unwrap_or(self.vitals.ram_load_percent as f32);
            let gpu_pct = snap.as_ref().map(|s| s.gpu_pct).unwrap_or(self.gpu_pct);
            let disk_r = snap
                .as_ref()
                .map(|s| s.disk_read_mbs)
                .unwrap_or(self.vitals.disk_read_mb_s);
            let disk_w = snap
                .as_ref()
                .map(|s| s.disk_write_mbs)
                .unwrap_or(self.vitals.disk_write_mb_s);
            let net_d = snap
                .as_ref()
                .map(|s| s.net_down_mbps)
                .unwrap_or(self.vitals.net_down_mbps);
            let net_u = snap
                .as_ref()
                .map(|s| s.net_up_mbps)
                .unwrap_or(self.vitals.net_up_mbps);

            // 1. CPU Sparkline Card
            let c1 = D2D_RECT_F {
                left: 22.0,
                top: top1,
                right: 22.0 + card_w3,
                bottom: top1 + card_h1,
            };
            self.draw_pill(c1, 12.0, &self.card_brush, true);
            self.draw_text(
                "CPU LOAD",
                &self.header_fmt,
                D2D_RECT_F {
                    left: c1.left + 12.0,
                    top: c1.top + 8.0,
                    right: c1.right - 12.0,
                    bottom: c1.top + 26.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                &format!("{:.1}%", cpu_pct),
                &self.big_num_fmt,
                D2D_RECT_F {
                    left: c1.left + 12.0,
                    top: c1.top + 26.0,
                    right: c1.left + 130.0,
                    bottom: c1.top + 56.0,
                },
                &self.accent_brush,
            );
            self.draw_text(
                &format!("{} Threads", self.vitals.cpu_cores),
                &self.right_fmt,
                D2D_RECT_F {
                    left: c1.left + 120.0,
                    top: c1.top + 8.0,
                    right: c1.right - 12.0,
                    bottom: c1.top + 26.0,
                },
                &self.muted_brush,
            );
            let cpu_vals: Vec<f32> = self.history.iter().map(|s| s.cpu_pct).collect();
            let cpu_spark = D2D_RECT_F {
                left: c1.left + 12.0,
                top: c1.top + 62.0,
                right: c1.right - 12.0,
                bottom: c1.bottom - 10.0,
            };
            self.draw_sparkline(
                cpu_spark,
                &cpu_vals,
                100.0,
                &self.accent_brush,
                self.scrub_idx,
            );
            self.hits.push((cpu_spark, ArgusHit::ScrubHistory(0.0)));

            // 2. GPU & Thermal Card
            let c2 = D2D_RECT_F {
                left: c1.right + gap,
                top: top1,
                right: c1.right + gap + card_w3,
                bottom: top1 + card_h1,
            };
            self.draw_pill(c2, 12.0, &self.card_brush, true);
            self.draw_text(
                "GPU UTILIZATION",
                &self.header_fmt,
                D2D_RECT_F {
                    left: c2.left + 12.0,
                    top: c2.top + 8.0,
                    right: c2.right - 12.0,
                    bottom: c2.top + 26.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                &format!("{:.1}%", gpu_pct),
                &self.big_num_fmt,
                D2D_RECT_F {
                    left: c2.left + 12.0,
                    top: c2.top + 26.0,
                    right: c2.left + 140.0,
                    bottom: c2.top + 56.0,
                },
                &self.amber_brush,
            );
            let pmode = match self.vitals.power_mode {
                PowerMode::Efficiency => "Eco",
                PowerMode::Balanced => "Balanced",
                PowerMode::Performance => "Perf",
            };
            self.draw_text(
                &format!("Power: {}", pmode),
                &self.right_fmt,
                D2D_RECT_F {
                    left: c2.left + 120.0,
                    top: c2.top + 8.0,
                    right: c2.right - 12.0,
                    bottom: c2.top + 26.0,
                },
                &self.muted_brush,
            );
            let gpu_vals: Vec<f32> = self.history.iter().map(|s| s.gpu_pct).collect();
            let gpu_spark = D2D_RECT_F {
                left: c2.left + 12.0,
                top: c2.top + 62.0,
                right: c2.right - 12.0,
                bottom: c2.bottom - 10.0,
            };
            self.draw_sparkline(
                gpu_spark,
                &gpu_vals,
                100.0,
                &self.amber_brush,
                self.scrub_idx,
            );
            self.hits.push((gpu_spark, ArgusHit::ScrubHistory(0.0)));

            // 3. Memory Sparkline Card
            let c3 = D2D_RECT_F {
                left: c2.right + gap,
                top: top1,
                right: w - 22.0,
                bottom: top1 + card_h1,
            };
            self.draw_pill(c3, 12.0, &self.card_brush, true);
            self.draw_text(
                "MEMORY USAGE",
                &self.header_fmt,
                D2D_RECT_F {
                    left: c3.left + 12.0,
                    top: c3.top + 8.0,
                    right: c3.right - 12.0,
                    bottom: c3.top + 26.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                &format!("{:.0}%", ram_pct),
                &self.big_num_fmt,
                D2D_RECT_F {
                    left: c3.left + 12.0,
                    top: c3.top + 26.0,
                    right: c3.left + 120.0,
                    bottom: c3.top + 56.0,
                },
                &self.green_brush,
            );
            self.draw_text(
                &format!(
                    "{:.1}/{:.1} GB",
                    self.vitals.ram_used_gb, self.vitals.ram_total_gb
                ),
                &self.right_fmt,
                D2D_RECT_F {
                    left: c3.left + 110.0,
                    top: c3.top + 8.0,
                    right: c3.right - 12.0,
                    bottom: c3.top + 26.0,
                },
                &self.muted_brush,
            );
            let ram_vals: Vec<f32> = self.history.iter().map(|s| s.ram_pct).collect();
            let ram_spark = D2D_RECT_F {
                left: c3.left + 12.0,
                top: c3.top + 62.0,
                right: c3.right - 12.0,
                bottom: c3.bottom - 10.0,
            };
            self.draw_sparkline(
                ram_spark,
                &ram_vals,
                100.0,
                &self.green_brush,
                self.scrub_idx,
            );
            self.hits.push((ram_spark, ArgusHit::ScrubHistory(0.0)));

            // Row 2: Per-Core CPU Grid | Drives & Disk/Net
            let top2 = top1 + card_h1 + gap;
            let card_h2 = 152.0;
            let half_w = (w - 44.0 - gap) * 0.5;

            // Per-Core CPU bars
            let core_card = D2D_RECT_F {
                left: 22.0,
                top: top2,
                right: 22.0 + half_w,
                bottom: top2 + card_h2,
            };
            self.draw_pill(core_card, 12.0, &self.card_brush, true);
            self.draw_text(
                "PER-CORE CPU",
                &self.header_fmt,
                D2D_RECT_F {
                    left: core_card.left + 12.0,
                    top: core_card.top + 8.0,
                    right: core_card.right - 12.0,
                    bottom: core_card.top + 26.0,
                },
                &self.muted_brush,
            );
            let cores = snap
                .as_ref()
                .filter(|s| !s.core_loads.is_empty())
                .map(|s| s.core_loads.clone())
                .unwrap_or_else(|| self.core_loads.clone());
            let cols = if cores.len() > 16 {
                8
            } else if cores.len() > 8 {
                6
            } else {
                4
            };
            let col_gap = 6.0;
            let inner_w = (core_card.right - core_card.left - 24.0) - (cols - 1) as f32 * col_gap;
            let cell_w = (inner_w / cols as f32).max(20.0);
            let rows_needed = (cores.len().max(1)).div_ceil(cols);
            let row_h =
                ((core_card.bottom - core_card.top - 36.0) / rows_needed.max(1) as f32).min(24.0);
            for (i, &val) in cores.iter().take(cols * 5).enumerate() {
                let r = i / cols;
                let c = i % cols;
                let bx = core_card.left + 12.0 + c as f32 * (cell_w + col_gap);
                let by = core_card.top + 30.0 + r as f32 * row_h;
                let track = D2D_RECT_F {
                    left: bx,
                    top: by + 2.0,
                    right: bx + cell_w,
                    bottom: by + row_h - 4.0,
                };
                self.draw_pill(track, 4.0, &self.row_alt_brush, false);
                let fill_w = (cell_w * (val / 100.0).clamp(0.02, 1.0)).max(3.0);
                let fill = D2D_RECT_F {
                    left: track.left,
                    top: track.top,
                    right: track.left + fill_w,
                    bottom: track.bottom,
                };
                let brush = if val > 80.0 {
                    &self.danger_brush
                } else if val > 50.0 {
                    &self.amber_brush
                } else {
                    &self.accent_brush
                };
                self.draw_pill(fill, 4.0, brush, false);
                self.draw_text(
                    &format!("C{} {:.0}%", i, val),
                    &self.header_fmt,
                    D2D_RECT_F {
                        left: track.left + 4.0,
                        top: track.top,
                        right: track.right - 2.0,
                        bottom: track.bottom,
                    },
                    &self.text_brush,
                );
            }

            // Logical Drives + Disk/Net Throughput
            let drive_card = D2D_RECT_F {
                left: core_card.right + gap,
                top: top2,
                right: w - 22.0,
                bottom: top2 + card_h2,
            };
            self.draw_pill(drive_card, 12.0, &self.card_brush, true);
            self.draw_text(
                "DRIVES & I/O",
                &self.header_fmt,
                D2D_RECT_F {
                    left: drive_card.left + 12.0,
                    top: drive_card.top + 8.0,
                    right: drive_card.left + 140.0,
                    bottom: drive_card.top + 26.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                &format!(
                    "Disk R {:.1} / W {:.1} MB/s  ·  Net ↓{:.1} / ↑{:.1} Mbps",
                    disk_r, disk_w, net_d, net_u
                ),
                &self.right_fmt,
                D2D_RECT_F {
                    left: drive_card.left + 120.0,
                    top: drive_card.top + 8.0,
                    right: drive_card.right - 12.0,
                    bottom: drive_card.top + 26.0,
                },
                &self.accent_brush,
            );
            let mut dy = drive_card.top + 32.0;
            for d in self.drives.iter().take(4) {
                let label_r = D2D_RECT_F {
                    left: drive_card.left + 12.0,
                    top: dy,
                    right: drive_card.left + 165.0,
                    bottom: dy + 22.0,
                };
                self.draw_text(
                    &format!("{} ({})", d.letter, d.label),
                    &self.body_fmt,
                    label_r,
                    &self.text_brush,
                );
                let bar_r = D2D_RECT_F {
                    left: drive_card.left + 170.0,
                    top: dy + 4.0,
                    right: drive_card.right - 115.0,
                    bottom: dy + 18.0,
                };
                self.draw_pill(bar_r, 5.0, &self.row_alt_brush, false);
                let fw =
                    ((bar_r.right - bar_r.left) * (d.used_pct / 100.0).clamp(0.02, 1.0)).max(4.0);
                let fill = D2D_RECT_F {
                    left: bar_r.left,
                    top: bar_r.top,
                    right: bar_r.left + fw,
                    bottom: bar_r.bottom,
                };
                let b = if d.used_pct > 88.0 {
                    &self.danger_brush
                } else if d.used_pct > 70.0 {
                    &self.amber_brush
                } else {
                    &self.green_brush
                };
                self.draw_pill(fill, 5.0, b, false);
                self.draw_text(
                    &format!("{:.0}/{:.0} GB", d.used_gb, d.total_gb),
                    &self.right_fmt,
                    D2D_RECT_F {
                        left: bar_r.right + 4.0,
                        top: dy,
                        right: drive_card.right - 12.0,
                        bottom: dy + 22.0,
                    },
                    &self.muted_brush,
                );
                dy += 28.0;
            }

            // Row 3: Interactive Time-Travel Scrubber + Top Consumers
            let top3 = top2 + card_h2 + gap;
            let bot_card = D2D_RECT_F {
                left: 22.0,
                top: top3,
                right: w - 22.0,
                bottom: h - 20.0,
            };
            self.draw_pill(bot_card, 12.0, &self.card_brush, true);

            let timeline_label = if let Some(idx) = self.scrub_idx {
                let ago = self.history.len().saturating_sub(idx + 1);
                let ts = snap
                    .as_ref()
                    .map(|s| s.timestamp.as_str())
                    .unwrap_or("--:--:--");
                format!("TIME-TRAVEL SNAPSHOT  ·  {} ({}s ago)", ts, ago)
            } else {
                format!(
                    "TIME-TRAVEL HISTORY ({} / {}s buffer · click bar or sparkline to inspect)",
                    self.history.len(),
                    HISTORY_LEN
                )
            };
            self.draw_text(
                &timeline_label,
                &self.header_fmt,
                D2D_RECT_F {
                    left: bot_card.left + 12.0,
                    top: bot_card.top + 8.0,
                    right: bot_card.right - 96.0,
                    bottom: bot_card.top + 26.0,
                },
                if self.scrub_idx.is_some() {
                    &self.amber_brush
                } else {
                    &self.muted_brush
                },
            );

            let live_r = D2D_RECT_F {
                left: bot_card.right - 78.0,
                top: bot_card.top + 7.0,
                right: bot_card.right - 12.0,
                bottom: bot_card.top + 27.0,
            };
            self.draw_pill(
                live_r,
                6.0,
                if self.scrub_idx.is_none() {
                    &self.green_brush
                } else if point_in(local_x, local_y, live_r) {
                    &self.accent_dim_brush
                } else {
                    &self.row_alt_brush
                },
                true,
            );
            self.draw_text(
                if self.scrub_idx.is_none() {
                    "● LIVE"
                } else {
                    "Go LIVE"
                },
                &self.center_fmt,
                live_r,
                if self.scrub_idx.is_none() {
                    &self.bg_brush
                } else {
                    &self.text_brush
                },
            );
            self.hits.push((live_r, ArgusHit::ResetScrubLive));

            // Scrubber slider track
            let scrub_r = D2D_RECT_F {
                left: bot_card.left + 12.0,
                top: bot_card.top + 32.0,
                right: bot_card.right - 12.0,
                bottom: bot_card.top + 48.0,
            };
            self.draw_pill(scrub_r, 5.0, &self.row_alt_brush, true);
            if self.history.len() > 1 {
                let n = self.history.len();
                let sw = scrub_r.right - scrub_r.left;
                let bar_w = (sw / n as f32).max(2.0);
                for (i, item) in self.history.iter().enumerate() {
                    let bx = scrub_r.left + (i as f32 / (n - 1) as f32) * (sw - bar_w);
                    let bh = ((item.cpu_pct / 100.0) * 14.0).clamp(2.0, 14.0);
                    let br = D2D_RECT_F {
                        left: bx,
                        top: scrub_r.bottom - 1.0 - bh,
                        right: bx + bar_w,
                        bottom: scrub_r.bottom - 1.0,
                    };
                    let is_sel = self.scrub_idx == Some(i);
                    let brush = if is_sel {
                        &self.amber_brush
                    } else {
                        &self.accent_dim_brush
                    };
                    self.d2d_ctx.FillRectangle(&br, brush);
                }
            }
            self.hits.push((scrub_r, ArgusHit::ScrubHistory(0.0)));

            // Top 4 consumers (either from scrubbed snapshot or live sorted processes)
            let consumers: Vec<(u32, String, f32, f32)> = if let Some(s) = snap {
                s.top_consumers
            } else {
                let mut top = self.processes.clone();
                top.sort_by(|a, b| {
                    b.cpu_pct
                        .partial_cmp(&a.cpu_pct)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| {
                            b.ram_mb
                                .partial_cmp(&a.ram_mb)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        })
                });
                top.into_iter()
                    .take(5)
                    .map(|p| (p.pid, p.name, p.cpu_pct, p.ram_mb))
                    .collect()
            };

            let mut ry = bot_card.top + 56.0;
            for (pid, name, c_cpu, c_ram) in consumers.into_iter().take(5) {
                if ry + 22.0 > bot_card.bottom - 4.0 {
                    break;
                }
                let r = D2D_RECT_F {
                    left: bot_card.left + 12.0,
                    top: ry,
                    right: bot_card.right - 12.0,
                    bottom: ry + 22.0,
                };
                self.draw_text(
                    &format!("{}  (PID {})", name, pid),
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: r.left,
                        top: r.top,
                        right: r.right - 210.0,
                        bottom: r.bottom,
                    },
                    &self.text_brush,
                );
                self.draw_text(
                    &format!("CPU {:.1}%", c_cpu),
                    &self.right_fmt,
                    D2D_RECT_F {
                        left: r.right - 205.0,
                        top: r.top,
                        right: r.right - 105.0,
                        bottom: r.bottom,
                    },
                    &self.accent_brush,
                );
                self.draw_text(
                    &format!("{:.0} MB", c_ram),
                    &self.right_fmt,
                    D2D_RECT_F {
                        left: r.right - 95.0,
                        top: r.top,
                        right: r.right,
                        bottom: r.bottom,
                    },
                    &self.green_brush,
                );
                ry += 22.0;
            }
        }
    }

    unsafe fn render_processes(&mut self, local_x: f32, local_y: f32) {
        unsafe {
            let w = self.win_w as f32;
            let h = self.win_h as f32;

            // Row 1 toolbar: View mode (Flat/Tree/Apps) + Sort + Leaks filter + Search
            let mut vx = 22.0;
            for (mode, label) in [
                (ProcViewMode::Flat, "Flat"),
                (ProcViewMode::Tree, "Tree"),
                (ProcViewMode::Apps, "Apps"),
            ] {
                let r = D2D_RECT_F {
                    left: vx,
                    top: 96.0,
                    right: vx + 54.0,
                    bottom: 124.0,
                };
                let active = self.proc_view == mode;
                self.draw_pill(
                    r,
                    7.0,
                    if active {
                        &self.accent_dim_brush
                    } else {
                        &self.card_brush
                    },
                    true,
                );
                self.draw_text(
                    label,
                    &self.center_fmt,
                    r,
                    if active {
                        &self.accent_brush
                    } else {
                        &self.muted_brush
                    },
                );
                self.hits.push((r, ArgusHit::ProcView(mode)));
                vx += 58.0;
            }

            vx += 6.0;
            for (sort, label) in [
                (ProcSort::Cpu, "CPU"),
                (ProcSort::Ram, "RAM"),
                (ProcSort::Handles, "Hdl"),
                (ProcSort::Name, "Name"),
            ] {
                let r = D2D_RECT_F {
                    left: vx,
                    top: 96.0,
                    right: vx + 48.0,
                    bottom: 124.0,
                };
                let active = self.sort_by == sort;
                self.draw_pill(
                    r,
                    7.0,
                    if active {
                        &self.accent_dim_brush
                    } else {
                        &self.card_brush
                    },
                    true,
                );
                self.draw_text(
                    label,
                    &self.center_fmt,
                    r,
                    if active {
                        &self.accent_brush
                    } else {
                        &self.muted_brush
                    },
                );
                self.hits.push((r, ArgusHit::SortBy(sort)));
                vx += 52.0;
            }

            let leak_r = D2D_RECT_F {
                left: vx + 4.0,
                top: 96.0,
                right: vx + 62.0,
                bottom: 124.0,
            };
            self.draw_pill(
                leak_r,
                7.0,
                if self.leaks_only {
                    &self.amber_brush
                } else {
                    &self.card_brush
                },
                true,
            );
            self.draw_text(
                "Leaks",
                &self.center_fmt,
                leak_r,
                if self.leaks_only {
                    &self.bg_brush
                } else {
                    &self.muted_brush
                },
            );
            self.hits.push((leak_r, ArgusHit::ToggleLeaksOnly));

            let search_r = D2D_RECT_F {
                left: leak_r.right + 10.0,
                top: 96.0,
                right: w - 22.0,
                bottom: 124.0,
            };
            self.draw_pill(search_r, 8.0, &self.card_brush, true);
            let search_txt = if self.search_query.is_empty() {
                "Type to filter name or PID  (Ctrl+Click multi-select)".to_string()
            } else {
                format!("Filter: {}", self.search_query)
            };
            self.draw_text(
                &search_txt,
                &self.body_fmt,
                D2D_RECT_F {
                    left: search_r.left + 10.0,
                    top: search_r.top,
                    right: search_r.right - 28.0,
                    bottom: search_r.bottom,
                },
                if self.search_query.is_empty() {
                    &self.muted_brush
                } else {
                    &self.text_brush
                },
            );
            if !self.search_query.is_empty() {
                let clr = D2D_RECT_F {
                    left: search_r.right - 26.0,
                    top: search_r.top + 3.0,
                    right: search_r.right - 4.0,
                    bottom: search_r.bottom - 3.0,
                };
                self.draw_text("×", &self.center_fmt, clr, &self.muted_brush);
                self.hits.push((clr, ArgusHit::ClearSearch));
            }

            // Row 2 action bar (always visible for selected PID(s))
            let act_y1 = 132.0;
            let act_y2 = 160.0;
            let targets = self.active_target_pids();
            let has_sel = !targets.is_empty();
            let armed = self
                .confirm_end_armed_at
                .map(|t| t.elapsed() < Duration::from_secs(4))
                .unwrap_or(false);

            let sel_label = if has_sel {
                if let Some(ref ak) = self.selected_app_key {
                    format!(
                        "Group ({} procs) · {}",
                        targets.len(),
                        ak.rsplit('\\').next().unwrap_or(ak)
                    )
                } else {
                    format!("{} process(es) selected", targets.len())
                }
            } else {
                "Select a process row (Ctrl+Click to multi-select)".to_string()
            };
            self.draw_text(
                &sel_label,
                &self.header_fmt,
                D2D_RECT_F {
                    left: 24.0,
                    top: act_y1,
                    right: 340.0,
                    bottom: act_y2,
                },
                if has_sel {
                    &self.accent_brush
                } else {
                    &self.muted_brush
                },
            );

            if has_sel {
                let buttons: [(&str, ArgusHit, bool, f32); 6] = [
                    (
                        if armed { "Confirm End" } else { "End Task" },
                        ArgusHit::EndSelected,
                        true,
                        88.0,
                    ),
                    ("Kill Tree", ArgusHit::KillTreeSelected, false, 72.0),
                    ("Priority", ArgusHit::CyclePrioritySelected, false, 68.0),
                    ("Eco Mode", ArgusHit::ToggleEcoSelected, false, 74.0),
                    ("Pin Dock", ArgusHit::PinSelected, false, 72.0),
                    ("Folder", ArgusHit::OpenLocationSelected, false, 62.0),
                ];
                let mut bx = w - 22.0;
                for (lbl, hit, danger, bw) in buttons.into_iter().rev() {
                    let r = D2D_RECT_F {
                        left: bx - bw,
                        top: act_y1,
                        right: bx,
                        bottom: act_y2,
                    };
                    let hover = point_in(local_x, local_y, r);
                    let bg = if danger && armed {
                        &self.danger_brush
                    } else if hover {
                        &self.accent_dim_brush
                    } else {
                        &self.card_brush
                    };
                    self.draw_pill(r, 7.0, bg, true);
                    self.draw_text(
                        lbl,
                        &self.center_fmt,
                        r,
                        if danger && !armed {
                            &self.danger_brush
                        } else {
                            &self.text_brush
                        },
                    );
                    self.hits.push((r, hit));
                    bx -= bw + 6.0;
                }
                if targets.len() > 1 {
                    let clr_r = D2D_RECT_F {
                        left: bx - 54.0,
                        top: act_y1,
                        right: bx,
                        bottom: act_y2,
                    };
                    self.draw_pill(clr_r, 7.0, &self.card_brush, true);
                    self.draw_text("Clear", &self.center_fmt, clr_r, &self.muted_brush);
                    self.hits.push((clr_r, ArgusHit::ClearMultiSelect));
                }
            }

            // Table Header
            let hdr_y = 166.0;
            self.draw_text(
                "NAME",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 26.0,
                    top: hdr_y,
                    right: 320.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "PID",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 325.0,
                    top: hdr_y,
                    right: 390.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "CPU%",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 400.0,
                    top: hdr_y,
                    right: 470.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "RAM",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 480.0,
                    top: hdr_y,
                    right: 575.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "HANDLES",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 585.0,
                    top: hdr_y,
                    right: 660.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "PRIO / MODE",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 670.0,
                    top: hdr_y,
                    right: 800.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "THREADS",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 810.0,
                    top: hdr_y,
                    right: w - 26.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );

            let list_top = 190.0;
            let list_bot = h - 22.0;
            let vis_rows = ((list_bot - list_top) / ROW_H).floor().max(1.0) as usize;
            let q = self.search_query.trim().to_ascii_lowercase();

            if self.proc_view == ProcViewMode::Apps {
                let filtered: Vec<AppGroupRow> = self
                    .app_groups
                    .iter()
                    .filter(|g| {
                        (!self.leaks_only || g.has_leak)
                            && (q.is_empty()
                                || g.name.to_ascii_lowercase().contains(&q)
                                || g.primary_pid.to_string().contains(&q))
                    })
                    .cloned()
                    .collect();
                let max_scroll = filtered.len().saturating_sub(vis_rows);
                self.scroll_offset = self.scroll_offset.min(max_scroll);

                for (slot, grp) in filtered
                    .iter()
                    .skip(self.scroll_offset)
                    .take(vis_rows)
                    .enumerate()
                {
                    let ry = list_top + slot as f32 * ROW_H;
                    let row_r = D2D_RECT_F {
                        left: 22.0,
                        top: ry,
                        right: w - 22.0,
                        bottom: ry + ROW_H - 2.0,
                    };
                    let selected = self.selected_app_key.as_ref() == Some(&grp.key);
                    if selected {
                        self.draw_pill(row_r, 6.0, &self.row_sel_brush, false);
                    } else if slot % 2 == 1 {
                        self.draw_pill(row_r, 6.0, &self.row_alt_brush, false);
                    }
                    let title = if grp.process_count > 1 {
                        format!("{} ({} procs)", grp.name, grp.process_count)
                    } else {
                        grp.name.clone()
                    };
                    self.draw_text(
                        &title,
                        &self.body_fmt,
                        D2D_RECT_F {
                            left: 28.0,
                            top: ry,
                            right: 320.0,
                            bottom: ry + ROW_H,
                        },
                        &self.text_brush,
                    );
                    self.draw_text(
                        &grp.primary_pid.to_string(),
                        &self.body_fmt,
                        D2D_RECT_F {
                            left: 325.0,
                            top: ry,
                            right: 390.0,
                            bottom: ry + ROW_H,
                        },
                        &self.muted_brush,
                    );
                    self.draw_text(
                        &format!("{:.1}%", grp.total_cpu),
                        &self.body_fmt,
                        D2D_RECT_F {
                            left: 400.0,
                            top: ry,
                            right: 470.0,
                            bottom: ry + ROW_H,
                        },
                        if grp.total_cpu >= 15.0 {
                            &self.amber_brush
                        } else {
                            &self.text_brush
                        },
                    );
                    let ram_lbl = if grp.has_leak {
                        format!("{:.1} MB ⚠", grp.total_ram_mb)
                    } else {
                        format!("{:.1} MB", grp.total_ram_mb)
                    };
                    self.draw_text(
                        &ram_lbl,
                        &self.body_fmt,
                        D2D_RECT_F {
                            left: 480.0,
                            top: ry,
                            right: 575.0,
                            bottom: ry + ROW_H,
                        },
                        if grp.has_leak {
                            &self.amber_brush
                        } else {
                            &self.green_brush
                        },
                    );
                    self.draw_text(
                        &grp.total_handles.to_string(),
                        &self.body_fmt,
                        D2D_RECT_F {
                            left: 585.0,
                            top: ry,
                            right: 660.0,
                            bottom: ry + ROW_H,
                        },
                        &self.muted_brush,
                    );
                    self.draw_text(
                        "App Group",
                        &self.body_fmt,
                        D2D_RECT_F {
                            left: 670.0,
                            top: ry,
                            right: 800.0,
                            bottom: ry + ROW_H,
                        },
                        &self.muted_brush,
                    );
                    self.draw_text(
                        &grp.total_threads.to_string(),
                        &self.body_fmt,
                        D2D_RECT_F {
                            left: 810.0,
                            top: ry,
                            right: w - 26.0,
                            bottom: ry + ROW_H,
                        },
                        &self.muted_brush,
                    );
                    self.hits.push((
                        row_r,
                        ArgusHit::SelectAppGroup(grp.primary_pid, grp.key.clone()),
                    ));
                }
                return;
            }

            let ordered: Vec<ProcessEntry> = if self.proc_view == ProcViewMode::Tree && q.is_empty()
            {
                build_process_tree(&self.processes)
            } else {
                self.processes.clone()
            };
            let filtered: Vec<ProcessEntry> = ordered
                .into_iter()
                .filter(|p| {
                    (!self.leaks_only || p.leak_suspect)
                        && (q.is_empty()
                            || p.name.to_ascii_lowercase().contains(&q)
                            || p.pid.to_string().contains(&q))
                })
                .collect();

            let max_scroll = filtered.len().saturating_sub(vis_rows);
            self.scroll_offset = self.scroll_offset.min(max_scroll);

            for (slot, p) in filtered
                .iter()
                .skip(self.scroll_offset)
                .take(vis_rows)
                .enumerate()
            {
                let ry = list_top + slot as f32 * ROW_H;
                let row_r = D2D_RECT_F {
                    left: 22.0,
                    top: ry,
                    right: w - 22.0,
                    bottom: ry + ROW_H - 2.0,
                };
                let is_sel =
                    self.selected_pids.contains(&p.pid) || self.selected_pid == Some(p.pid);
                let hovered = point_in(local_x, local_y, row_r);
                if is_sel {
                    self.draw_pill(row_r, 6.0, &self.row_sel_brush, false);
                } else if hovered || slot % 2 == 1 {
                    self.draw_pill(row_r, 6.0, &self.row_alt_brush, false);
                }

                let indent = (p.depth.min(6) as f32) * 14.0;
                let display_name = if p.depth > 0 {
                    format!("└ {}", p.name)
                } else {
                    p.name.clone()
                };
                self.draw_text(
                    &display_name,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 28.0 + indent,
                        top: ry,
                        right: 320.0,
                        bottom: ry + ROW_H,
                    },
                    &self.text_brush,
                );
                self.draw_text(
                    &p.pid.to_string(),
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 325.0,
                        top: ry,
                        right: 390.0,
                        bottom: ry + ROW_H,
                    },
                    &self.muted_brush,
                );
                self.draw_text(
                    &format!("{:.1}%", p.cpu_pct),
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 400.0,
                        top: ry,
                        right: 470.0,
                        bottom: ry + ROW_H,
                    },
                    if p.cpu_pct >= 15.0 {
                        &self.amber_brush
                    } else {
                        &self.text_brush
                    },
                );
                let ram_txt = if p.leak_suspect {
                    format!("{:.1} MB LEAK", p.ram_mb)
                } else {
                    format!("{:.1} MB", p.ram_mb)
                };
                self.draw_text(
                    &ram_txt,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 480.0,
                        top: ry,
                        right: 575.0,
                        bottom: ry + ROW_H,
                    },
                    if p.leak_suspect {
                        &self.danger_brush
                    } else {
                        &self.green_brush
                    },
                );
                self.draw_text(
                    &p.handles.to_string(),
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 585.0,
                        top: ry,
                        right: 660.0,
                        bottom: ry + ROW_H,
                    },
                    &self.muted_brush,
                );
                let mode_txt = if p.eco_mode {
                    format!("{} · Eco", p.priority.label())
                } else {
                    p.priority.label().to_string()
                };
                self.draw_text(
                    &mode_txt,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 670.0,
                        top: ry,
                        right: 800.0,
                        bottom: ry + ROW_H,
                    },
                    if p.eco_mode {
                        &self.green_brush
                    } else {
                        &self.muted_brush
                    },
                );
                self.draw_text(
                    &p.threads.to_string(),
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 810.0,
                        top: ry,
                        right: w - 26.0,
                        bottom: ry + ROW_H,
                    },
                    &self.muted_brush,
                );
                self.hits.push((row_r, ArgusHit::SelectPid(p.pid)));
            }
        }
    }

    fn filtered_net_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.net_conns
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                q.is_empty()
                    || c.proc_name.to_ascii_lowercase().contains(&q)
                    || c.local_port.to_string().contains(&q)
                    || c.remote_addr.contains(&q)
                    || c.state.to_ascii_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    unsafe fn render_network(&mut self, local_x: f32, local_y: f32) {
        unsafe {
            let w = self.win_w as f32;
            let h = self.win_h as f32;
            self.render_simple_filter_and_action(
                "Filter connections by process, port, remote IP, or state...",
                if self.selected_net_idx.is_some() {
                    Some(("End Owner Process", ArgusHit::EndNetOwner, true))
                } else {
                    None
                },
                local_x,
                local_y,
            );

            let hdr_y = 136.0;
            self.draw_text(
                "PROTO",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 26.0,
                    top: hdr_y,
                    right: 82.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "PROCESS (PID)",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 86.0,
                    top: hdr_y,
                    right: 320.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "LOCAL ENDPOINT",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 325.0,
                    top: hdr_y,
                    right: 540.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "REMOTE ENDPOINT",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 545.0,
                    top: hdr_y,
                    right: 775.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "STATE",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 785.0,
                    top: hdr_y,
                    right: w - 26.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );

            let filtered = self.filtered_net_indices();
            let list_top = 160.0;
            let vis_rows = ((h - 22.0 - list_top) / ROW_H).floor().max(1.0) as usize;
            let max_scroll = filtered.len().saturating_sub(vis_rows);
            self.scroll_offset = self.scroll_offset.min(max_scroll);

            for (slot, &idx) in filtered
                .iter()
                .skip(self.scroll_offset)
                .take(vis_rows)
                .enumerate()
            {
                let c = &self.net_conns[idx];
                let view_idx = self.scroll_offset + slot;
                let ry = list_top + slot as f32 * ROW_H;
                let row_r = D2D_RECT_F {
                    left: 22.0,
                    top: ry,
                    right: w - 22.0,
                    bottom: ry + ROW_H - 2.0,
                };
                let is_sel = self.selected_net_idx == Some(view_idx);
                if is_sel {
                    self.draw_pill(row_r, 6.0, &self.row_sel_brush, false);
                } else if point_in(local_x, local_y, row_r) || slot % 2 == 1 {
                    self.draw_pill(row_r, 6.0, &self.row_alt_brush, false);
                }

                self.draw_text(
                    c.proto,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 26.0,
                        top: ry,
                        right: 82.0,
                        bottom: ry + ROW_H,
                    },
                    &self.accent_brush,
                );
                self.draw_text(
                    &format!("{} ({})", c.proc_name, c.pid),
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 86.0,
                        top: ry,
                        right: 320.0,
                        bottom: ry + ROW_H,
                    },
                    &self.text_brush,
                );
                self.draw_text(
                    &format!("{}:{}", c.local_addr, c.local_port),
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 325.0,
                        top: ry,
                        right: 540.0,
                        bottom: ry + ROW_H,
                    },
                    &self.muted_brush,
                );
                let remote = if c.remote_port == 0 {
                    c.remote_addr.clone()
                } else {
                    format!("{}:{}", c.remote_addr, c.remote_port)
                };
                self.draw_text(
                    &remote,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 545.0,
                        top: ry,
                        right: 775.0,
                        bottom: ry + ROW_H,
                    },
                    &self.text_brush,
                );
                let st_brush = match c.state {
                    "ESTABLISHED" => &self.green_brush,
                    "LISTEN" => &self.accent_brush,
                    "CLOSE_WAIT" => &self.amber_brush,
                    _ => &self.muted_brush,
                };
                self.draw_text(
                    c.state,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 785.0,
                        top: ry,
                        right: w - 26.0,
                        bottom: ry + ROW_H,
                    },
                    st_brush,
                );
                self.hits.push((row_r, ArgusHit::SelectNetRow(view_idx)));
            }
        }
    }

    fn filtered_service_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.services
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                q.is_empty()
                    || s.display_name.to_ascii_lowercase().contains(&q)
                    || s.name.to_ascii_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    unsafe fn render_services(&mut self, local_x: f32, local_y: f32) {
        unsafe {
            let w = self.win_w as f32;
            let h = self.win_h as f32;

            // Filter bar + Start / Stop / Restart buttons
            let act_w = 248.0;
            let search_r = D2D_RECT_F {
                left: 22.0,
                top: 96.0,
                right: w - 22.0 - act_w,
                bottom: 124.0,
            };
            self.draw_pill(search_r, 8.0, &self.card_brush, true);
            let hint = if self.search_query.is_empty() {
                "Filter Windows Services by display or service name..."
            } else {
                self.search_query.as_str()
            };
            self.draw_text(
                hint,
                &self.body_fmt,
                D2D_RECT_F {
                    left: 32.0,
                    top: 96.0,
                    right: search_r.right - 26.0,
                    bottom: 124.0,
                },
                if self.search_query.is_empty() {
                    &self.muted_brush
                } else {
                    &self.text_brush
                },
            );
            if !self.search_query.is_empty() {
                let clr = D2D_RECT_F {
                    left: search_r.right - 24.0,
                    top: 98.0,
                    right: search_r.right - 4.0,
                    bottom: 122.0,
                };
                self.draw_text("×", &self.center_fmt, clr, &self.muted_brush);
                self.hits.push((clr, ArgusHit::ClearSearch));
            }

            let mut bx = search_r.right + 10.0;
            for (lbl, act, is_danger) in [
                ("Start", "start", false),
                ("Stop", "stop", true),
                ("Restart", "restart", false),
            ] {
                let r = D2D_RECT_F {
                    left: bx,
                    top: 96.0,
                    right: bx + 74.0,
                    bottom: 124.0,
                };
                let enabled = self.selected_service_idx.is_some();
                self.draw_pill(
                    r,
                    7.0,
                    if enabled && point_in(local_x, local_y, r) {
                        &self.accent_dim_brush
                    } else {
                        &self.card_brush
                    },
                    true,
                );
                let br = if !enabled {
                    &self.muted_brush
                } else if is_danger {
                    &self.danger_brush
                } else {
                    &self.text_brush
                };
                self.draw_text(lbl, &self.center_fmt, r, br);
                if enabled {
                    self.hits.push((r, ArgusHit::ServiceAction(act)));
                }
                bx += 80.0;
            }

            let hdr_y = 136.0;
            self.draw_text(
                "DISPLAY NAME",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 26.0,
                    top: hdr_y,
                    right: 440.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "SERVICE NAME",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 445.0,
                    top: hdr_y,
                    right: 700.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "STATE",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 710.0,
                    top: hdr_y,
                    right: 820.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "PID",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 830.0,
                    top: hdr_y,
                    right: w - 26.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );

            let filtered = self.filtered_service_indices();
            let list_top = 160.0;
            let vis_rows = ((h - 22.0 - list_top) / ROW_H).floor().max(1.0) as usize;
            let max_scroll = filtered.len().saturating_sub(vis_rows);
            self.scroll_offset = self.scroll_offset.min(max_scroll);

            for (slot, &idx) in filtered
                .iter()
                .skip(self.scroll_offset)
                .take(vis_rows)
                .enumerate()
            {
                let s = &self.services[idx];
                let view_idx = self.scroll_offset + slot;
                let ry = list_top + slot as f32 * ROW_H;
                let row_r = D2D_RECT_F {
                    left: 22.0,
                    top: ry,
                    right: w - 22.0,
                    bottom: ry + ROW_H - 2.0,
                };
                if self.selected_service_idx == Some(view_idx) {
                    self.draw_pill(row_r, 6.0, &self.row_sel_brush, false);
                } else if point_in(local_x, local_y, row_r) || slot % 2 == 1 {
                    self.draw_pill(row_r, 6.0, &self.row_alt_brush, false);
                }
                self.draw_text(
                    &s.display_name,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 28.0,
                        top: ry,
                        right: 440.0,
                        bottom: ry + ROW_H,
                    },
                    &self.text_brush,
                );
                self.draw_text(
                    &s.name,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 445.0,
                        top: ry,
                        right: 700.0,
                        bottom: ry + ROW_H,
                    },
                    &self.muted_brush,
                );
                let sb = match s.state {
                    ServiceState::Running => &self.green_brush,
                    ServiceState::Pending => &self.amber_brush,
                    ServiceState::Paused | ServiceState::Stopped => &self.muted_brush,
                };
                self.draw_text(
                    s.state.label(),
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 710.0,
                        top: ry,
                        right: 820.0,
                        bottom: ry + ROW_H,
                    },
                    sb,
                );
                let pid_s = if s.pid > 0 {
                    s.pid.to_string()
                } else {
                    "-".to_string()
                };
                self.draw_text(
                    &pid_s,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 830.0,
                        top: ry,
                        right: w - 26.0,
                        bottom: ry + ROW_H,
                    },
                    &self.muted_brush,
                );
                self.hits.push((row_r, ArgusHit::SelectService(view_idx)));
            }
        }
    }

    fn filtered_startup_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.startup_items
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                q.is_empty()
                    || e.name.to_ascii_lowercase().contains(&q)
                    || e.command.to_ascii_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    unsafe fn render_startup(&mut self, local_x: f32, local_y: f32) {
        unsafe {
            let w = self.win_w as f32;
            let h = self.win_h as f32;
            let toggle_lbl = self
                .selected_startup_idx
                .and_then(|v| self.filtered_startup_indices().get(v).copied())
                .and_then(|i| self.startup_items.get(i))
                .map(|e| {
                    if e.enabled {
                        "Disable Selected"
                    } else {
                        "Enable Selected"
                    }
                });

            self.render_simple_filter_and_action(
                "Filter startup programs by name or executable path...",
                toggle_lbl.map(|lbl| (lbl, ArgusHit::ToggleStartupItem, false)),
                local_x,
                local_y,
            );

            let hdr_y = 136.0;
            self.draw_text(
                "NAME",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 26.0,
                    top: hdr_y,
                    right: 260.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "SCOPE",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 265.0,
                    top: hdr_y,
                    right: 340.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "STATUS",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 345.0,
                    top: hdr_y,
                    right: 430.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "COMMAND",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 435.0,
                    top: hdr_y,
                    right: w - 26.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );

            let filtered = self.filtered_startup_indices();
            let list_top = 160.0;
            let vis_rows = ((h - 22.0 - list_top) / ROW_H).floor().max(1.0) as usize;
            let max_scroll = filtered.len().saturating_sub(vis_rows);
            self.scroll_offset = self.scroll_offset.min(max_scroll);

            for (slot, &idx) in filtered
                .iter()
                .skip(self.scroll_offset)
                .take(vis_rows)
                .enumerate()
            {
                let e = &self.startup_items[idx];
                let view_idx = self.scroll_offset + slot;
                let ry = list_top + slot as f32 * ROW_H;
                let row_r = D2D_RECT_F {
                    left: 22.0,
                    top: ry,
                    right: w - 22.0,
                    bottom: ry + ROW_H - 2.0,
                };
                if self.selected_startup_idx == Some(view_idx) {
                    self.draw_pill(row_r, 6.0, &self.row_sel_brush, false);
                } else if point_in(local_x, local_y, row_r) || slot % 2 == 1 {
                    self.draw_pill(row_r, 6.0, &self.row_alt_brush, false);
                }
                self.draw_text(
                    &e.name,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 28.0,
                        top: ry,
                        right: 260.0,
                        bottom: ry + ROW_H,
                    },
                    &self.text_brush,
                );
                self.draw_text(
                    e.scope.label(),
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 265.0,
                        top: ry,
                        right: 340.0,
                        bottom: ry + ROW_H,
                    },
                    if e.scope == StartupScope::User {
                        &self.accent_brush
                    } else {
                        &self.amber_brush
                    },
                );
                self.draw_text(
                    if e.enabled { "Enabled" } else { "Disabled" },
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 345.0,
                        top: ry,
                        right: 430.0,
                        bottom: ry + ROW_H,
                    },
                    if e.enabled {
                        &self.green_brush
                    } else {
                        &self.muted_brush
                    },
                );
                self.draw_text(
                    &e.command,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 435.0,
                        top: ry,
                        right: w - 26.0,
                        bottom: ry + ROW_H,
                    },
                    &self.muted_brush,
                );
                self.hits.push((row_r, ArgusHit::SelectStartup(view_idx)));
            }
        }
    }

    unsafe fn render_file_locks(&mut self, local_x: f32, local_y: f32) {
        unsafe {
            let w = self.win_w as f32;
            let h = self.win_h as f32;

            // Path box + Paste + Scan + Kill All
            let path_r = D2D_RECT_F {
                left: 22.0,
                top: 96.0,
                right: w - 310.0,
                bottom: 126.0,
            };
            self.draw_pill(path_r, 8.0, &self.card_brush, true);
            let p_txt = if self.lock_path.is_empty() {
                "Drop a locked file here or type/paste its full path..."
            } else {
                self.lock_path.as_str()
            };
            self.draw_text(
                p_txt,
                &self.body_fmt,
                D2D_RECT_F {
                    left: path_r.left + 10.0,
                    top: path_r.top,
                    right: path_r.right - 10.0,
                    bottom: path_r.bottom,
                },
                if self.lock_path.is_empty() {
                    &self.muted_brush
                } else {
                    &self.text_brush
                },
            );

            let paste_r = D2D_RECT_F {
                left: path_r.right + 8.0,
                top: 96.0,
                right: path_r.right + 80.0,
                bottom: 126.0,
            };
            self.draw_pill(
                paste_r,
                8.0,
                if point_in(local_x, local_y, paste_r) {
                    &self.accent_dim_brush
                } else {
                    &self.card_brush
                },
                true,
            );
            self.draw_text("Paste", &self.center_fmt, paste_r, &self.text_brush);
            self.hits.push((paste_r, ArgusHit::PasteLockPath));

            let scan_r = D2D_RECT_F {
                left: paste_r.right + 8.0,
                top: 96.0,
                right: paste_r.right + 98.0,
                bottom: 126.0,
            };
            self.draw_pill(
                scan_r,
                8.0,
                if point_in(local_x, local_y, scan_r) {
                    &self.accent_dim_brush
                } else {
                    &self.card_brush
                },
                true,
            );
            self.draw_text("Check Locks", &self.center_fmt, scan_r, &self.accent_brush);
            self.hits.push((scan_r, ArgusHit::InspectLocks));

            let kill_all_r = D2D_RECT_F {
                left: scan_r.right + 8.0,
                top: 96.0,
                right: w - 22.0,
                bottom: 126.0,
            };
            self.draw_pill(kill_all_r, 8.0, &self.card_brush, true);
            self.draw_text(
                "Kill Blockers",
                &self.center_fmt,
                kill_all_r,
                if self.lock_results.is_empty() {
                    &self.muted_brush
                } else {
                    &self.danger_brush
                },
            );
            if !self.lock_results.is_empty() {
                self.hits.push((kill_all_r, ArgusHit::KillAllLocks));
            }

            // Dropzone status banner
            let info_r = D2D_RECT_F {
                left: 22.0,
                top: 134.0,
                right: w - 22.0,
                bottom: 164.0,
            };
            self.draw_pill(info_r, 8.0, &self.row_alt_brush, true);
            self.draw_text(
                &self.lock_last_status,
                &self.body_fmt,
                D2D_RECT_F {
                    left: 34.0,
                    top: 134.0,
                    right: w - 34.0,
                    bottom: 164.0,
                },
                if self.lock_results.is_empty() {
                    &self.muted_brush
                } else {
                    &self.amber_brush
                },
            );

            let hdr_y = 172.0;
            self.draw_text(
                "PID",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 26.0,
                    top: hdr_y,
                    right: 100.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "APPLICATION",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 105.0,
                    top: hdr_y,
                    right: 470.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "TYPE",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 480.0,
                    top: hdr_y,
                    right: 610.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "SERVICE",
                &self.header_fmt,
                D2D_RECT_F {
                    left: 620.0,
                    top: hdr_y,
                    right: w - 120.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );
            self.draw_text(
                "ACTION",
                &self.header_fmt,
                D2D_RECT_F {
                    left: w - 110.0,
                    top: hdr_y,
                    right: w - 26.0,
                    bottom: hdr_y + 20.0,
                },
                &self.muted_brush,
            );

            let list_top = 196.0;
            let vis_rows = ((h - 22.0 - list_top) / ROW_H).floor().max(1.0) as usize;
            for (slot, lock) in self
                .lock_results
                .iter()
                .skip(self.scroll_offset)
                .take(vis_rows)
                .enumerate()
            {
                let ry = list_top + slot as f32 * ROW_H;
                let row_r = D2D_RECT_F {
                    left: 22.0,
                    top: ry,
                    right: w - 22.0,
                    bottom: ry + ROW_H - 2.0,
                };
                if slot % 2 == 1 {
                    self.draw_pill(row_r, 6.0, &self.row_alt_brush, false);
                }
                self.draw_text(
                    &lock.pid.to_string(),
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 28.0,
                        top: ry,
                        right: 100.0,
                        bottom: ry + ROW_H,
                    },
                    &self.accent_brush,
                );
                self.draw_text(
                    &lock.app_name,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 105.0,
                        top: ry,
                        right: 470.0,
                        bottom: ry + ROW_H,
                    },
                    &self.text_brush,
                );
                self.draw_text(
                    lock.app_type,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 480.0,
                        top: ry,
                        right: 610.0,
                        bottom: ry + ROW_H,
                    },
                    &self.muted_brush,
                );
                let svc_s = if lock.service_name.is_empty() {
                    "-"
                } else {
                    lock.service_name.as_str()
                };
                self.draw_text(
                    svc_s,
                    &self.body_fmt,
                    D2D_RECT_F {
                        left: 620.0,
                        top: ry,
                        right: w - 120.0,
                        bottom: ry + ROW_H,
                    },
                    &self.muted_brush,
                );

                let kill_r = D2D_RECT_F {
                    left: w - 108.0,
                    top: ry + 2.0,
                    right: w - 26.0,
                    bottom: ry + ROW_H - 4.0,
                };
                self.draw_pill(kill_r, 6.0, &self.card_brush, true);
                self.draw_text("End Lock", &self.center_fmt, kill_r, &self.danger_brush);
                self.hits.push((kill_r, ArgusHit::KillLockPid(lock.pid)));
            }
        }
    }

    unsafe fn render_simple_filter_and_action(
        &mut self,
        placeholder: &str,
        action_btn: Option<(&str, ArgusHit, bool)>,
        local_x: f32,
        local_y: f32,
    ) {
        unsafe {
            let w = self.win_w as f32;
            let btn_w = if action_btn.is_some() { 164.0 } else { 0.0 };
            let search_r = D2D_RECT_F {
                left: 22.0,
                top: 96.0,
                right: w - 22.0 - btn_w,
                bottom: 124.0,
            };
            self.draw_pill(search_r, 8.0, &self.card_brush, true);
            let txt = if self.search_query.is_empty() {
                placeholder
            } else {
                self.search_query.as_str()
            };
            self.draw_text(
                txt,
                &self.body_fmt,
                D2D_RECT_F {
                    left: 32.0,
                    top: 96.0,
                    right: search_r.right - 26.0,
                    bottom: 124.0,
                },
                if self.search_query.is_empty() {
                    &self.muted_brush
                } else {
                    &self.text_brush
                },
            );
            if !self.search_query.is_empty() {
                let clr = D2D_RECT_F {
                    left: search_r.right - 24.0,
                    top: 98.0,
                    right: search_r.right - 4.0,
                    bottom: 122.0,
                };
                self.draw_text("×", &self.center_fmt, clr, &self.muted_brush);
                self.hits.push((clr, ArgusHit::ClearSearch));
            }
            if let Some((lbl, hit, danger)) = action_btn {
                let act_r = D2D_RECT_F {
                    left: search_r.right + 10.0,
                    top: 96.0,
                    right: w - 22.0,
                    bottom: 124.0,
                };
                let hovered = point_in(local_x, local_y, act_r);
                self.draw_pill(
                    act_r,
                    7.0,
                    if hovered {
                        &self.accent_dim_brush
                    } else {
                        &self.card_brush
                    },
                    true,
                );
                self.draw_text(
                    lbl,
                    &self.center_fmt,
                    act_r,
                    if danger {
                        &self.danger_brush
                    } else {
                        &self.accent_brush
                    },
                );
                self.hits.push((act_r, hit));
            }
        }
    }

    unsafe fn draw_pill(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        fill: &ID2D1SolidColorBrush,
        stroke: bool,
    ) {
        unsafe {
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            self.d2d_ctx.FillRoundedRectangle(&rr, fill);
            if stroke {
                self.d2d_ctx
                    .DrawRoundedRectangle(&rr, &self.rim_brush, 0.9, None);
            }
        }
    }

    unsafe fn draw_text(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        brush: &ID2D1SolidColorBrush,
    ) {
        unsafe {
            let wide: Vec<u16> = text.encode_utf16().collect();
            self.d2d_ctx.DrawText(
                &wide,
                fmt,
                &rect,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    unsafe fn draw_sparkline(
        &self,
        rect: D2D_RECT_F,
        vals: &[f32],
        max_val: f32,
        brush: &ID2D1SolidColorBrush,
        scrub_idx: Option<usize>,
    ) {
        unsafe {
            let w = (rect.right - rect.left).max(1.0);
            let h = (rect.bottom - rect.top).max(1.0);
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F {
                    X: rect.left,
                    Y: rect.bottom,
                },
                D2D_POINT_2F {
                    X: rect.right,
                    Y: rect.bottom,
                },
                &self.rim_brush,
                1.0,
                None,
            );
            if vals.len() < 2 {
                return;
            }
            let denom = max_val.max(0.01);
            let step_x = w / (vals.len() - 1) as f32;
            let mut prev = D2D_POINT_2F {
                X: rect.left,
                Y: rect.bottom - (vals[0] / denom).clamp(0.0, 1.0) * h,
            };
            for (i, &v) in vals.iter().enumerate().skip(1) {
                let cur = D2D_POINT_2F {
                    X: rect.left + i as f32 * step_x,
                    Y: rect.bottom - (v / denom).clamp(0.0, 1.0) * h,
                };
                self.d2d_ctx.DrawLine(prev, cur, brush, 1.8, None);
                prev = cur;
            }
            if let Some(si) = scrub_idx {
                let idx = si.min(vals.len() - 1);
                let sx = rect.left + idx as f32 * step_x;
                self.d2d_ctx.DrawLine(
                    D2D_POINT_2F { X: sx, Y: rect.top },
                    D2D_POINT_2F {
                        X: sx,
                        Y: rect.bottom,
                    },
                    &self.amber_brush,
                    1.5,
                    None,
                );
            }
        }
    }

    fn sort_processes(&mut self) {
        match self.sort_by {
            ProcSort::Cpu => self.processes.sort_by(|a, b| {
                b.cpu_pct
                    .partial_cmp(&a.cpu_pct)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| {
                        b.ram_mb
                            .partial_cmp(&a.ram_mb)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
            }),
            ProcSort::Ram => self.processes.sort_by(|a, b| {
                b.ram_mb
                    .partial_cmp(&a.ram_mb)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| {
                        b.cpu_pct
                            .partial_cmp(&a.cpu_pct)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
            }),
            ProcSort::Handles => self.processes.sort_by(|a, b| b.handles.cmp(&a.handles)),
            ProcSort::Name => self.processes.sort_by(|a, b| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            }),
        }
    }

    fn sample_now(&mut self) {
        self.dirty = true;
        let elapsed_secs = self
            .last_sample_at
            .elapsed()
            .as_secs_f64()
            .clamp(0.25, 10.0);
        self.last_sample_at = Instant::now();
        self.vitals = self.telemetry.sample();
        self.gpu_pct = self.sampler.sample_gpu_pct();
        let cores = self.sampler.sample_per_core_cpu(self.vitals.cpu_cores);
        if !cores.is_empty() {
            self.core_loads = cores;
        }
        if self.drives.is_empty() || self.history.len() % 5 == 0 {
            self.drives = sample_drives();
        }

        self.processes = self
            .sampler
            .collect_processes(elapsed_secs, self.vitals.cpu_cores);
        self.app_groups = build_app_groups(&self.processes);
        self.sort_processes();

        let mut top = self.processes.clone();
        top.sort_by(|a, b| {
            b.cpu_pct
                .partial_cmp(&a.cpu_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    b.ram_mb
                        .partial_cmp(&a.ram_mb)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });
        let top_consumers = top
            .into_iter()
            .take(5)
            .map(|p| (p.pid, p.name, p.cpu_pct, p.ram_mb))
            .collect();

        if self.history.len() >= HISTORY_LEN {
            self.history.pop_front();
            if let Some(si) = self.scrub_idx.as_mut() {
                *si = si.saturating_sub(1);
            }
        }
        self.history.push_back(HistorySnapshot {
            timestamp: current_hhmmss(),
            cpu_pct: self.vitals.cpu_load_percent,
            ram_pct: self.vitals.ram_load_percent as f32,
            gpu_pct: self.gpu_pct,
            disk_read_mbs: self.vitals.disk_read_mb_s,
            disk_write_mbs: self.vitals.disk_write_mb_s,
            net_down_mbps: self.vitals.net_down_mbps,
            net_up_mbps: self.vitals.net_up_mbps,
            core_loads: self.core_loads.clone(),
            top_consumers,
        });
    }
}

fn make_text_fmt(
    gpu: &GpuContext,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
) -> windows::core::Result<IDWriteTextFormat> {
    unsafe {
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
    }
}

#[inline]
fn point_in(x: f32, y: f32, r: D2D_RECT_F) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

unsafe extern "system" fn argus_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if y <= 54 && x <= 860 {
                    let _ = ReleaseCapture();
                    let _ = SendMessageW(
                        hwnd,
                        WM_NCLBUTTONDOWN,
                        Some(WPARAM(HTCAPTION as usize)),
                        Some(LPARAM(0)),
                    );
                    return LRESULT(0);
                }
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                ARGUS_CLICK_X.store(x, Ordering::SeqCst);
                ARGUS_CLICK_Y.store(y, Ordering::SeqCst);
                ARGUS_CLICK_CTRL.store(ctrl, Ordering::SeqCst);
                ARGUS_CLICK_PENDING.store(true, Ordering::SeqCst);
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
                ARGUS_WHEEL_DELTA.fetch_add(delta, Ordering::SeqCst);
                LRESULT(0)
            }
            WM_DROPFILES => {
                let hdrop = HDROP(wparam.0 as *mut _);
                let mut buf = [0u16; 520];
                let len = DragQueryFileW(hdrop, 0, Some(&mut buf));
                if len > 0 {
                    let path = String::from_utf16_lossy(&buf[..len as usize]);
                    let cell = ARGUS_DROPPED_PATH.get_or_init(|| Mutex::new(None));
                    if let Ok(mut g) = cell.lock() {
                        *g = Some(path);
                    }
                }
                DragFinish(hdrop);
                LRESULT(0)
            }
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    if !ch.is_control() {
                        push_argus_key(ArgusKey::Char(ch));
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                if ctrl && vk == b'V' as u16 {
                    push_argus_key(ArgusKey::Paste);
                } else if vk == VK_BACK.0 {
                    push_argus_key(ArgusKey::Backspace);
                } else if vk == VK_UP.0 {
                    push_argus_key(ArgusKey::Up);
                } else if vk == VK_DOWN.0 {
                    push_argus_key(ArgusKey::Down);
                } else if vk == VK_RETURN.0 {
                    push_argus_key(ArgusKey::Enter);
                } else if vk == VK_ESCAPE.0 {
                    push_argus_key(ArgusKey::Escape);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
