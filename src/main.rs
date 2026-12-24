#![windows_subsystem = "windows"]

mod argus_backend;
mod argus_window;
mod config;
mod dock;
mod dock_window;
mod exit_button;
mod gpu;
mod holiday;
mod launcher;
mod lyrics;
mod lyrics_window;
mod media;
mod physics;
mod renderer;
mod rustyfiles;
mod settings_window;
mod shelf;
mod startup;
mod systray_host;
mod taskbar;
mod telemetry;
mod toast;
mod tray;
mod wallpaper;
mod wallpaper_3d;
mod widget_windows;
mod widgets;

use argus_window::ArgusWindow;
use config::VeloConfig;
use dock_window::DockWindow;
use exit_button::ExitButtonWindow;
use gpu::GpuContext;
use holiday::HolidayCalendar;
use launcher::LauncherWindow;
use lyrics_window::LyricsWindow;
use media::{MediaCommand, SmtcController};
use physics::Spring2D;
use renderer::{DCompRenderer, NotchAction, NotchRenderState, NotchTab};
use settings_window::{SettingsAction, SettingsSnapshot, SettingsWindow};
use shelf::ShelfAndClipboard;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use systray_host::{SysTrayHost, TrayAppItem};
use taskbar::{TaskbarManager, TaskbarMode};
use toast::{ToastKind, ToastWindow};
use tray::TrayIcon;
use wallpaper::LiveWallpaperWindow;
use widget_windows::DesktopWidgetsManager;
use widgets::{CountdownTimer, DailyScheduler, SystemAudio};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::DataExchange::AddClipboardFormatListener;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_CONTROL, MOD_SHIFT, RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, VK_BACK,
    VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::Shell::DragAcceptFiles;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DispatchMessageW, GWL_EXSTYLE, GetCursorPos,
    GetMessageW, GetSystemMetrics, GetWindowLongW, HMENU, KillTimer, MSG, PM_REMOVE, PeekMessageW,
    PostQuitMessage, RegisterClassExW, SM_CXSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetTimer, SetWindowLongW, SetWindowPos,
    TranslateMessage, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR, WM_CLIPBOARDUPDATE, WM_COMMAND,
    WM_CONTEXTMENU, WM_DESTROY, WM_DROPFILES, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONUP, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP, WS_VISIBLE,
};
use windows::core::w;

const POLL_TIMER_ID: usize = 1;
const HOTKEY_ARGUS_ID: i32 = 9104;

static NOTCH_CLICK_PENDING: AtomicBool = AtomicBool::new(false);
static NOTCH_DBLCLICK_PENDING: AtomicBool = AtomicBool::new(false);
static NOTCH_CLICK_X: AtomicI32 = AtomicI32::new(0);
static NOTCH_CLICK_Y: AtomicI32 = AtomicI32::new(0);
static NOTCH_RCLICK_PENDING: AtomicBool = AtomicBool::new(false);
static NOTCH_RCLICK_X: AtomicI32 = AtomicI32::new(0);
static NOTCH_RCLICK_Y: AtomicI32 = AtomicI32::new(0);
static NOTCH_WHEEL_DELTA: AtomicI32 = AtomicI32::new(0);
static NOTCH_TRAY_OPEN: AtomicBool = AtomicBool::new(false);
static DAILY_SEARCH_ACTIVE: AtomicBool = AtomicBool::new(false);
static SCRATCHPAD_HOTKEY_REQ: AtomicBool = AtomicBool::new(false);
static NOTCH_VOL_DRAGGING: AtomicBool = AtomicBool::new(false);
static NOTCH_VOL_DRAG_X: AtomicI32 = AtomicI32::new(-1);
static NOTCH_VOL_LEFT: AtomicI32 = AtomicI32::new(0);
static NOTCH_VOL_RIGHT: AtomicI32 = AtomicI32::new(0);
static NOTCH_VOL_TOP: AtomicI32 = AtomicI32::new(0);
static NOTCH_VOL_BOTTOM: AtomicI32 = AtomicI32::new(0);

#[derive(Debug, Clone)]
enum NotchKeyEvent {
    Char(char),
    Backspace,
    Submit,
    Cancel,
    Deactivate,
}

static NOTCH_KEY_EVENTS: OnceLock<Mutex<Vec<NotchKeyEvent>>> = OnceLock::new();

fn push_notch_key(ev: NotchKeyEvent) {
    let q = NOTCH_KEY_EVENTS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = q.lock() {
        guard.push(ev);
    }
}

fn drain_notch_keys() -> Vec<NotchKeyEvent> {
    let q = NOTCH_KEY_EVENTS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = q.lock() {
        std::mem::take(&mut *guard)
    } else {
        Vec::new()
    }
}

struct AppRuntime {
    hwnd: HWND,
    notch_win_x: i32,
    config: VeloConfig,
    notch_spring: Spring2D,
    dock_window: DockWindow,
    exit_button: ExitButtonWindow,
    toast: ToastWindow,
    lyrics_window: LyricsWindow,
    wallpaper: LiveWallpaperWindow,
    desktop_widgets: DesktopWidgetsManager,
    launcher_window: LauncherWindow,
    settings_window: SettingsWindow,
    argus_window: ArgusWindow,
    taskbar: TaskbarManager,
    systray_host: SysTrayHost,
    media: SmtcController,
    audio: SystemAudio,
    shelf: ShelfAndClipboard,
    scheduler: DailyScheduler,
    timer: CountdownTimer,
    renderer: DCompRenderer,
    active_tab: NotchTab,
    hidden_tabs: [bool; 7],
    holidays: HolidayCalendar,
    expanded: bool,
    notch_click_through: bool,
    power_menu_open: bool,
    shutdown_confirm: bool,
    restart_confirm: bool,
    tray_panel_open: bool,
    tray_scroll_row: usize,
    tray_items_cache: Vec<TrayAppItem>,
    run_at_startup: bool,
    daily_search_open: bool,
    daily_search_query: String,
    daily_caret_epoch: Instant,
    last_frame: Instant,
    last_trim: Instant,
    poll_timer_ms: u32,
    // Keep GpuContext LAST so all child swapchains & DirectComposition targets drop first.
    gpu: GpuContext,
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    if !tray::is_process_elevated() && tray::relaunch_as_administrator(HWND::default()) {
        return Ok(());
    }
    let _ = argus_backend::enable_debug_privilege();

    let config = VeloConfig::load_or_default("velonotch.toml");
    let (hwnd, notch_win_x) = create_notch_window(&config)?;
    let holidays = HolidayCalendar::start();

    let _tray_icon = TrayIcon::add(hwnd);

    tray::set_dock_auto_hide_checked(config.dock.auto_hide);
    let _ = startup::set_run_at_startup(config.general.run_at_startup);
    let run_at_startup = if config.general.run_at_startup {
        startup::is_run_at_startup_enabled()
    } else {
        false
    };
    tray::set_run_at_startup_checked(run_at_startup);
    tray::set_running_as_admin(tray::is_process_elevated());
    tray::set_lyrics_visible_checked(config.lyrics.enabled);
    tray::set_lyrics_on_top_checked(config.lyrics.always_on_top);
    tray::set_lyrics_locked_checked(config.lyrics.click_through_locked);
    tray::set_widget_states(
        config.widgets.weather,
        config.widgets.system_vitals,
        config.widgets.calendar_agenda,
        config.widgets.resource_footprint,
        config.widgets.scratchpad_notes,
        config.widgets.always_on_top,
    );
    tray::set_scratchpad_on_top_checked(
        config.widgets.scratchpad_always_on_top || config.widgets.always_on_top,
    );
    unsafe {
        DragAcceptFiles(hwnd, true);
        argus_backend::allow_uipi_drag_drop(hwnd);
        let _ = AddClipboardFormatListener(hwnd);
        launcher::register_launcher_hotkeys(hwnd);
        // Ctrl + Shift + A toggles Argus System & Process Monitor
        let _ = RegisterHotKey(Some(hwnd), HOTKEY_ARGUS_ID, MOD_CONTROL | MOD_SHIFT, 0x41);
        let _ = SetTimer(Some(hwnd), POLL_TIMER_ID, 60, None);
    }

    let gpu = GpuContext::new()?;

    let installed_apps = launcher::index_start_menu_apps();
    let launcher_window = LauncherWindow::new(&gpu, installed_apps)?;
    let settings_window = SettingsWindow::new(&gpu)?;
    let argus_window = ArgusWindow::new(&gpu)?;

    let surface_expanded_h = config.notch.expanded_height_px.max(300);
    let renderer = DCompRenderer::new(
        &gpu,
        hwnd,
        config.notch.expanded_width_px,
        surface_expanded_h,
    )?;
    let dock_window = DockWindow::new(&gpu, &config.dock)?;
    let exit_button = ExitButtonWindow::new(&gpu)?;
    let toast = ToastWindow::new(&gpu)?;
    let lyrics_window = LyricsWindow::new(&gpu, &config.lyrics, config.widgets.positions.lyrics)?;
    let wallpaper = LiveWallpaperWindow::new(&gpu, &config.wallpaper)?;
    tray::set_wallpaper_state(
        wallpaper.is_enabled(),
        wallpaper.pause_on_fullscreen(),
        wallpaper.mode_id(),
    );
    let desktop_widgets = DesktopWidgetsManager::new(&gpu, &config.widgets, &config.weather)?;
    let initial_tb_mode = TaskbarMode::from_str(config.dock.resolved_taskbar_mode());
    let taskbar = TaskbarManager::new(initial_tb_mode);
    tray::set_taskbar_mode_checked(taskbar.mode());
    let systray_host = SysTrayHost::new(hwnd);
    let media = SmtcController::connect(config.lyrics.sync_offset_ms);
    let audio = SystemAudio::connect();

    let mut hidden_tabs = [false; 7];
    for raw in &config.notch.hidden_tabs {
        if let Some(tab) = NotchTab::from_key(raw) {
            if let Some(idx) = NotchTab::ALL.iter().position(|&t| t == tab) {
                hidden_tabs[idx] = true;
            }
        }
    }
    if hidden_tabs.iter().all(|&h| h) {
        hidden_tabs[0] = false;
    }
    let initial_tab = NotchTab::ALL
        .iter()
        .enumerate()
        .find(|(i, _)| !hidden_tabs[*i])
        .map(|(_, &t)| t)
        .unwrap_or(NotchTab::Media);

    let mut runtime = AppRuntime {
        hwnd,
        notch_win_x,
        notch_spring: Spring2D::new(
            config.notch.resting_width_px as f32,
            config.notch.resting_height_px as f32,
            config.physics.stiffness,
            config.physics.damping,
        ),
        dock_window,
        exit_button,
        toast,
        lyrics_window,
        wallpaper,
        desktop_widgets,
        launcher_window,
        settings_window,
        argus_window,
        taskbar,
        systray_host,
        media,
        audio,
        shelf: ShelfAndClipboard::new(),
        scheduler: DailyScheduler::from_config(&config),
        timer: CountdownTimer::new(),
        renderer,
        holidays,
        config,
        active_tab: initial_tab,
        hidden_tabs,
        expanded: false,
        notch_click_through: true,
        power_menu_open: false,
        shutdown_confirm: false,
        restart_confirm: false,
        tray_panel_open: false,
        tray_scroll_row: 0,
        tray_items_cache: Vec::new(),
        run_at_startup,
        daily_search_open: false,
        daily_search_query: String::new(),
        daily_caret_epoch: Instant::now(),
        last_frame: Instant::now(),
        last_trim: Instant::now(),
        poll_timer_ms: 60,
        gpu,
    };

    let _ = runtime.tick_and_present();
    runtime.gpu.trim();

    let mut msg = MSG::default();
    loop {
        if runtime.is_animating() {
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() } {
                if msg.message == WM_QUIT {
                    unsafe {
                        let _ = KillTimer(Some(hwnd), POLL_TIMER_ID);
                    }
                    return Ok(());
                }
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            runtime.handle_tray_actions();
            runtime.tick_and_present()?;
            unsafe {
                let _ = DwmFlush();
            }
        } else {
            let res = unsafe { GetMessageW(&mut msg, Some(HWND::default()), 0, 0) };
            if res.0 <= 0 {
                break;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            runtime.handle_tray_actions();
            runtime.last_frame = Instant::now();
            runtime.tick_and_present()?;
            runtime.sync_poll_timer();
            if runtime.last_trim.elapsed() >= Duration::from_secs(30) {
                runtime.gpu.trim();
                runtime.last_trim = Instant::now();
            }
        }
    }

    unsafe {
        let _ = KillTimer(Some(hwnd), POLL_TIMER_ID);
    }
    Ok(())
}

impl AppRuntime {
    fn sync_poll_timer(&mut self) {
        let desired = if self.wallpaper.is_active_unoccluded() {
            40
        } else {
            100
        };
        if desired != self.poll_timer_ms {
            self.poll_timer_ms = desired;
            unsafe {
                let _ = SetTimer(Some(self.hwnd), POLL_TIMER_ID, desired, None);
            }
        }
    }

    fn is_animating(&self) -> bool {
        !self
            .notch_spring
            .is_settled(self.config.physics.settle_epsilon_px)
            || self.dock_window.is_animating()
            || self.renderer.is_marquee_active()
            || self.wallpaper.is_active_unoccluded()
            || NOTCH_VOL_DRAGGING.load(Ordering::SeqCst)
    }

    fn handle_tray_actions(&mut self) {
        self.settings_window.sync_window_flags();
        if ArgusWindow::take_toggle_request() {
            self.argus_window.toggle();
        }
        self.argus_window.poll_input();

        if ExitButtonWindow::take_settings_clicked() || tray::take_open_settings_request() {
            self.settings_window.toggle();
        }
        if ExitButtonWindow::take_exit_clicked() {
            unsafe {
                PostQuitMessage(0);
            }
            return;
        }

        let prev_files = self.shelf.file_count();
        self.shelf.drain_pending();
        if self.shelf.file_count() > prev_files {
            self.active_tab = NotchTab::Shelf;
        }
        self.handle_daily_key_events();
        let drag_x = NOTCH_VOL_DRAG_X.swap(-1, Ordering::SeqCst);
        if drag_x >= 0 {
            let vl = NOTCH_VOL_LEFT.load(Ordering::SeqCst) as f32;
            let vr = NOTCH_VOL_RIGHT.load(Ordering::SeqCst) as f32;
            if vr > vl {
                let frac = ((drag_x as f32 - vl) / (vr - vl)).clamp(0.0, 1.0);
                self.audio.set_volume(frac);
            }
        }
        let wheel_delta = NOTCH_WHEEL_DELTA.swap(0, Ordering::SeqCst);
        if wheel_delta != 0 && self.tray_panel_open {
            let total_rows = (self.tray_items_cache.len() + 1) / 2;
            let max_scroll = total_rows.saturating_sub(4);
            if wheel_delta < 0 {
                self.tray_scroll_row = (self.tray_scroll_row + 1).min(max_scroll);
            } else {
                self.tray_scroll_row = self.tray_scroll_row.saturating_sub(1);
            }
        }
        self.handle_notch_click();
        self.handle_notch_right_click();

        if let Some(mode) = tray::take_taskbar_mode_request() {
            self.taskbar.set_mode(mode);
            tray::set_taskbar_mode_checked(mode);
            VeloConfig::save_taskbar_mode(mode.as_str());
        }
        if tray::take_toggle_dock_auto_hide() {
            let next = !self.dock_window.is_auto_hide();
            self.dock_window.set_auto_hide(next);
            tray::set_dock_auto_hide_checked(next);
            VeloConfig::save_dock_auto_hide(next);
        }
        if tray::take_toggle_run_at_startup() {
            let next = !self.run_at_startup;
            let _ = startup::set_run_at_startup(next);
            self.run_at_startup = next;
            tray::set_run_at_startup_checked(next);
            VeloConfig::save_run_at_startup(next);
        }
        if tray::take_run_as_admin_request() {
            if tray::relaunch_as_administrator(self.hwnd) {
                self.taskbar.skip_restore_on_drop();
                unsafe {
                    PostQuitMessage(0);
                }
                return;
            }
        }
        if tray::take_toggle_lyrics_request() {
            let next = !self.lyrics_window.is_enabled();
            self.lyrics_window.set_enabled(next);
            tray::set_lyrics_visible_checked(next);
        }
        if tray::take_toggle_lyrics_on_top_request() {
            let next = !self.lyrics_window.is_always_on_top();
            self.lyrics_window.set_always_on_top(next);
            tray::set_lyrics_on_top_checked(next);
        }
        if let Some(next) = self.lyrics_window.handle_button_actions() {
            tray::set_lyrics_on_top_checked(next);
        }
        if let Some(cmd) = self.lyrics_window.take_media_command() {
            self.media.send(cmd);
        }
        if tray::take_toggle_lyrics_lock_request() {
            let next = !self.lyrics_window.is_click_through_locked();
            self.lyrics_window.set_click_through_locked(next);
            tray::set_lyrics_locked_checked(next);
        }
        let offset_delta = tray::take_lyrics_offset_delta();
        if offset_delta != 0 {
            self.media.adjust_sync_offset_ms(offset_delta);
        }
        let mut widgets_changed = false;
        if tray::take_toggle_weather_widget() {
            self.desktop_widgets.toggle_weather();
            widgets_changed = true;
        }
        if tray::take_toggle_vitals_widget() {
            self.desktop_widgets.toggle_vitals();
            widgets_changed = true;
        }
        if tray::take_toggle_calendar_widget() {
            self.desktop_widgets.toggle_calendar();
            widgets_changed = true;
        }
        if tray::take_toggle_footprint_widget() {
            self.desktop_widgets.toggle_footprint();
            widgets_changed = true;
        }
        if tray::take_toggle_notes_widget() {
            self.desktop_widgets.toggle_notes();
            widgets_changed = true;
        }
        if tray::take_toggle_widgets_on_top() {
            self.desktop_widgets.toggle_always_on_top();
            tray::set_scratchpad_on_top_checked(self.desktop_widgets.is_notes_always_on_top());
            widgets_changed = true;
        }
        if tray::take_toggle_scratchpad_on_top() {
            let next = self.desktop_widgets.toggle_notes_always_on_top();
            tray::set_scratchpad_on_top_checked(next);
        }
        if SCRATCHPAD_HOTKEY_REQ.swap(false, Ordering::SeqCst) {
            self.desktop_widgets.summon_or_toggle_scratchpad();
            widgets_changed = true;
        }
        if widgets_changed {
            let (w, v, c, f, n, top) = self.desktop_widgets.visibility_flags();
            tray::set_widget_states(w, v, c, f, n, top);
        }
        let mut wp_changed = false;
        if tray::take_toggle_wallpaper() {
            self.wallpaper.toggle_enabled();
            wp_changed = true;
        }
        if tray::take_toggle_wallpaper_pause_fs() {
            self.wallpaper.toggle_pause_on_fullscreen();
            wp_changed = true;
        }
        let wp_mode_req = tray::take_wallpaper_mode_request();
        if wp_mode_req > 0 {
            self.wallpaper.set_mode_by_id(wp_mode_req);
            VeloConfig::save_wallpaper_mode(self.wallpaper.mode_config_name());
            wp_changed = true;
        }
        if tray::take_pick_wallpaper_video() {
            if let Some(path) = wallpaper::pick_video_file_dialog(self.hwnd) {
                self.wallpaper.set_video_file(&path);
                wp_changed = true;
            }
        }
        if tray::take_open_wallpaper_studio() {
            launch_wallpaper_studio();
        }
        if wp_changed {
            tray::set_wallpaper_state(
                self.wallpaper.is_enabled(),
                self.wallpaper.pause_on_fullscreen(),
                self.wallpaper.mode_id(),
            );
        }
        self.handle_settings_actions();
        self.dock_window.handle_pending_click();
    }

    fn handle_settings_actions(&mut self) {
        let actions = self.settings_window.poll_actions();
        if actions.is_empty() {
            return;
        }
        let mut widgets_changed = false;
        for action in actions {
            match action {
                SettingsAction::SetTaskbarMode(mode) => {
                    self.taskbar.set_mode(mode);
                    tray::set_taskbar_mode_checked(mode);
                    VeloConfig::save_taskbar_mode(mode.as_str());
                }
                SettingsAction::ToggleDockAutoHide => {
                    let next = !self.dock_window.is_auto_hide();
                    self.dock_window.set_auto_hide(next);
                    tray::set_dock_auto_hide_checked(next);
                    VeloConfig::save_dock_auto_hide(next);
                }
                SettingsAction::ToggleDockVitals => {
                    let next = !self.dock_window.is_show_vitals();
                    self.dock_window.set_show_vitals(next);
                    VeloConfig::save_dock_show_vitals(next);
                }
                SettingsAction::ToggleNotchTab(idx) => {
                    if idx < 7 {
                        let visible_count = self.hidden_tabs.iter().filter(|&&h| !h).count();
                        if !self.hidden_tabs[idx] && visible_count <= 1 {
                            continue;
                        }
                        self.hidden_tabs[idx] = !self.hidden_tabs[idx];
                        let hidden_keys: Vec<String> = NotchTab::ALL
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| self.hidden_tabs[*i])
                            .map(|(_, t)| t.key().to_string())
                            .collect();
                        VeloConfig::save_hidden_notch_tabs(&hidden_keys);
                        if let Some(cur_idx) =
                            NotchTab::ALL.iter().position(|&t| t == self.active_tab)
                        {
                            if self.hidden_tabs[cur_idx] {
                                if let Some((_, &first_vis)) = NotchTab::ALL
                                    .iter()
                                    .enumerate()
                                    .find(|(i, _)| !self.hidden_tabs[*i])
                                {
                                    if first_vis != NotchTab::Daily {
                                        self.close_daily_search();
                                    }
                                    self.active_tab = first_vis;
                                }
                            }
                        }
                    }
                }
                SettingsAction::ToggleRunAtStartup => {
                    let next = !self.run_at_startup;
                    let _ = startup::set_run_at_startup(next);
                    self.run_at_startup = next;
                    tray::set_run_at_startup_checked(next);
                    VeloConfig::save_run_at_startup(next);
                }
                SettingsAction::RunAsAdmin => {
                    if !tray::is_process_elevated() && tray::relaunch_as_administrator(self.hwnd) {
                        self.taskbar.skip_restore_on_drop();
                        unsafe {
                            PostQuitMessage(0);
                        }
                        return;
                    }
                }
                SettingsAction::ToggleWeather => {
                    self.desktop_widgets.toggle_weather();
                    widgets_changed = true;
                }
                SettingsAction::ToggleVitals => {
                    self.desktop_widgets.toggle_vitals();
                    widgets_changed = true;
                }
                SettingsAction::ToggleCalendar => {
                    self.desktop_widgets.toggle_calendar();
                    widgets_changed = true;
                }
                SettingsAction::ToggleFootprint => {
                    self.desktop_widgets.toggle_footprint();
                    widgets_changed = true;
                }
                SettingsAction::ToggleNotes => {
                    self.desktop_widgets.toggle_notes();
                    widgets_changed = true;
                }
                SettingsAction::ToggleWidgetsOnTop => {
                    self.desktop_widgets.toggle_always_on_top();
                    tray::set_scratchpad_on_top_checked(
                        self.desktop_widgets.is_notes_always_on_top(),
                    );
                    widgets_changed = true;
                }
                SettingsAction::ToggleNotesOnTop => {
                    let next = self.desktop_widgets.toggle_notes_always_on_top();
                    tray::set_scratchpad_on_top_checked(next);
                }
                SettingsAction::ToggleLyrics => {
                    let next = !self.lyrics_window.is_enabled();
                    self.lyrics_window.set_enabled(next);
                    tray::set_lyrics_visible_checked(next);
                }
                SettingsAction::ToggleLyricsOnTop => {
                    let next = !self.lyrics_window.is_always_on_top();
                    self.lyrics_window.set_always_on_top(next);
                    tray::set_lyrics_on_top_checked(next);
                }
                SettingsAction::ToggleLyricsLock => {
                    let next = !self.lyrics_window.is_click_through_locked();
                    self.lyrics_window.set_click_through_locked(next);
                    tray::set_lyrics_locked_checked(next);
                }
                SettingsAction::LyricsOffset(delta) => {
                    self.media.adjust_sync_offset_ms(delta);
                }
                SettingsAction::PreviewLyricsOpacity(opacity) => {
                    self.lyrics_window.set_panel_opacity_live(opacity);
                }
                SettingsAction::SetLyricsOpacity(opacity) => {
                    self.lyrics_window.set_panel_opacity(opacity);
                }
                SettingsAction::ToggleWallpaper => {
                    self.wallpaper.toggle_enabled();
                    tray::set_wallpaper_state(
                        self.wallpaper.is_enabled(),
                        self.wallpaper.pause_on_fullscreen(),
                        self.wallpaper.mode_id(),
                    );
                }
                SettingsAction::ToggleWallpaperPauseFs => {
                    self.wallpaper.toggle_pause_on_fullscreen();
                    tray::set_wallpaper_state(
                        self.wallpaper.is_enabled(),
                        self.wallpaper.pause_on_fullscreen(),
                        self.wallpaper.mode_id(),
                    );
                }
                SettingsAction::SetWallpaperMode(id) => {
                    self.wallpaper.set_mode_by_id(id);
                    VeloConfig::save_wallpaper_mode(self.wallpaper.mode_config_name());
                    tray::set_wallpaper_state(
                        self.wallpaper.is_enabled(),
                        self.wallpaper.pause_on_fullscreen(),
                        self.wallpaper.mode_id(),
                    );
                }
                SettingsAction::PickWallpaperVideo => {
                    if let Some(path) = wallpaper::pick_video_file_dialog(self.hwnd) {
                        self.wallpaper.set_video_file(&path);
                        tray::set_wallpaper_state(
                            self.wallpaper.is_enabled(),
                            self.wallpaper.pause_on_fullscreen(),
                            self.wallpaper.mode_id(),
                        );
                    }
                }
                SettingsAction::OpenWallpaperStudio => {
                    launch_wallpaper_studio();
                }
                SettingsAction::OpenConfigFile => unsafe {
                    let _ = tray::handle_command(tray::IDM_OPEN_CONFIG);
                },
                SettingsAction::OpenNotesFile => {
                    widget_windows::open_notes_file();
                }
                SettingsAction::ExitApp => {
                    unsafe {
                        PostQuitMessage(0);
                    }
                    return;
                }
                SettingsAction::Close => {}
            }
        }
        if widgets_changed {
            let (w, v, c, f, n, top) = self.desktop_widgets.visibility_flags();
            tray::set_widget_states(w, v, c, f, n, top);
        }
    }

    fn handle_daily_key_events(&mut self) {
        for ev in drain_notch_keys() {
            match ev {
                NotchKeyEvent::Char(ch) => {
                    if self.daily_search_open && self.daily_search_query.chars().count() < 36 {
                        self.daily_search_query.push(ch);
                        self.daily_caret_epoch = Instant::now();
                    }
                }
                NotchKeyEvent::Backspace => {
                    if self.daily_search_open {
                        self.daily_search_query.pop();
                        self.daily_caret_epoch = Instant::now();
                    }
                }
                NotchKeyEvent::Submit => {
                    if self.daily_search_open {
                        let q = self.daily_search_query.trim().to_string();
                        self.close_daily_search();
                        if q.len() >= 2 {
                            self.scheduler.search_location(q);
                        }
                    }
                }
                NotchKeyEvent::Cancel | NotchKeyEvent::Deactivate => {
                    self.close_daily_search();
                }
            }
        }
    }

    fn close_daily_search(&mut self) {
        self.daily_search_open = false;
        DAILY_SEARCH_ACTIVE.store(false, Ordering::SeqCst);
    }

    fn handle_notch_click(&mut self) {
        let is_dbl = NOTCH_DBLCLICK_PENDING.swap(false, Ordering::SeqCst);
        if !NOTCH_CLICK_PENDING.swap(false, Ordering::SeqCst) && !is_dbl {
            return;
        }
        let x = NOTCH_CLICK_X.load(Ordering::SeqCst) as f32;
        let y = NOTCH_CLICK_Y.load(Ordering::SeqCst) as f32;
        let Some(action) = self.renderer.hit_test(x, y) else {
            return;
        };
        if !matches!(action, NotchAction::PowerShutdown) {
            self.shutdown_confirm = false;
        }
        if !matches!(action, NotchAction::PowerRestart) {
            self.restart_confirm = false;
        }
        match action {
            NotchAction::SelectTab(tab) => {
                self.power_menu_open = false;
                self.set_tray_panel_open(false);
                if tab != NotchTab::Daily {
                    self.close_daily_search();
                }
                self.active_tab = tab;
            }
            NotchAction::MediaPrev => {
                self.media.send(MediaCommand::PreviousTrack);
            }
            NotchAction::MediaTogglePlay => {
                self.media.send(MediaCommand::TogglePlayPause);
            }
            NotchAction::MediaNext => {
                self.media.send(MediaCommand::NextTrack);
            }
            NotchAction::FocusToggle => {
                self.scheduler.toggle_running();
            }
            NotchAction::FocusReset => {
                self.scheduler.reset();
            }
            NotchAction::FocusMode(mode) => {
                self.scheduler.set_mode(mode);
            }
            NotchAction::TimerPreset(secs) => {
                self.timer.set_preset_secs(secs);
            }
            NotchAction::TimerAdjust(delta) => {
                self.timer.adjust_secs(delta);
            }
            NotchAction::TimerToggle => {
                self.timer.toggle_running();
            }
            NotchAction::TimerReset => {
                self.timer.reset();
            }
            NotchAction::ShelfOpenFile(idx) => {
                self.shelf.open_file_at(idx);
            }
            NotchAction::ShelfCopyClip(idx) => {
                self.shelf.copy_clip_at(idx);
            }
            NotchAction::ShelfClear => {
                self.shelf.clear();
            }
            NotchAction::VolumeMute => {
                self.audio.toggle_mute();
            }
            NotchAction::ToggleLyrics => {
                let next = !self.lyrics_window.is_enabled();
                self.lyrics_window.set_enabled(next);
                tray::set_lyrics_visible_checked(next);
            }
            NotchAction::ToggleTaskbar => {
                let next_mode = self.taskbar.cycle_mode();
                tray::set_taskbar_mode_checked(next_mode);
                VeloConfig::save_taskbar_mode(next_mode.as_str());
            }
            NotchAction::OpenYearCalendar => {
                self.desktop_widgets.toggle_year_calendar();
            }
            NotchAction::OpenLauncher => {
                self.power_menu_open = false;
                self.set_tray_panel_open(false);
                self.close_daily_search();
                self.launcher_window.show();
            }
            NotchAction::OpenArgus => {
                self.power_menu_open = false;
                self.set_tray_panel_open(false);
                self.close_daily_search();
                self.argus_window.toggle();
            }
            NotchAction::OpenSettings => {
                self.power_menu_open = false;
                self.set_tray_panel_open(false);
                self.close_daily_search();
                self.settings_window.show();
            }
            NotchAction::OpenWifi => {
                self.power_menu_open = false;
                self.set_tray_panel_open(false);
                self.close_daily_search();
                open_windows_uri("ms-availablenetworks:");
            }
            NotchAction::OpenBluetooth => {
                self.power_menu_open = false;
                self.set_tray_panel_open(false);
                self.close_daily_search();
                open_windows_uri("ms-actioncenter:controlcenter/bluetooth");
            }
            NotchAction::ToggleTrayPanel => {
                self.power_menu_open = false;
                self.close_daily_search();
                let next = !self.tray_panel_open;
                self.set_tray_panel_open(next);
                if next {
                    self.tray_scroll_row = 0;
                    self.tray_items_cache = self.systray_host.snapshot();
                }
            }
            NotchAction::TrayRefresh => {
                self.systray_host.refresh();
                self.tray_items_cache = self.systray_host.snapshot();
            }
            NotchAction::TrayItem(idx) => {
                if let Some(item) = self.tray_items_cache.get(idx) {
                    let mut pt = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut pt);
                    }
                    SysTrayHost::invoke_left_click(item, pt, is_dbl);
                }
            }
            NotchAction::TogglePowerMenu => {
                self.set_tray_panel_open(false);
                self.close_daily_search();
                self.power_menu_open = !self.power_menu_open;
            }
            NotchAction::PowerSleep => {
                self.power_menu_open = false;
                execute_power_sleep();
            }
            NotchAction::PowerHibernate => {
                self.power_menu_open = false;
                execute_power_hibernate();
            }
            NotchAction::PowerSwitchUser => {
                self.power_menu_open = false;
                execute_power_switch_user();
            }
            NotchAction::PowerRestart => {
                if !self.restart_confirm {
                    self.restart_confirm = true;
                } else {
                    self.restart_confirm = false;
                    self.power_menu_open = false;
                    execute_power_restart();
                }
            }
            NotchAction::PowerShutdown => {
                if !self.shutdown_confirm {
                    self.shutdown_confirm = true;
                } else {
                    self.shutdown_confirm = false;
                    self.power_menu_open = false;
                    execute_power_shutdown();
                }
            }
            NotchAction::ExitApp => {
                self.power_menu_open = false;
                self.shutdown_confirm = false;
                unsafe {
                    PostQuitMessage(0);
                }
            }
            NotchAction::DailyToggleSearch => {
                self.daily_search_open = !self.daily_search_open;
                DAILY_SEARCH_ACTIVE.store(self.daily_search_open, Ordering::SeqCst);
                if self.daily_search_open {
                    self.daily_search_query.clear();
                    self.daily_caret_epoch = Instant::now();
                    unsafe {
                        let _ = SetForegroundWindow(self.hwnd);
                        let _ = SetFocus(Some(self.hwnd));
                    }
                }
            }
            NotchAction::DailySubmitSearch => {
                let q = self.daily_search_query.trim().to_string();
                self.close_daily_search();
                if q.len() >= 2 {
                    self.scheduler.search_location(q);
                }
            }
            NotchAction::DailyRefresh => {
                self.scheduler.refresh_prayers();
            }
            NotchAction::DailyToggleAlerts => {
                self.scheduler.toggle_adhan_alerts();
            }
        }
    }

    fn set_tray_panel_open(&mut self, open: bool) {
        self.tray_panel_open = open;
        NOTCH_TRAY_OPEN.store(open, Ordering::SeqCst);
    }

    fn handle_notch_right_click(&mut self) {
        if !NOTCH_RCLICK_PENDING.swap(false, Ordering::SeqCst) {
            return;
        }
        let x = NOTCH_RCLICK_X.load(Ordering::SeqCst) as f32;
        let y = NOTCH_RCLICK_Y.load(Ordering::SeqCst) as f32;
        if let Some(NotchAction::TrayItem(idx)) = self.renderer.hit_test(x, y) {
            if let Some(item) = self.tray_items_cache.get(idx) {
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                SysTrayHost::invoke_right_click(item, pt);
                return;
            }
        }
        unsafe {
            tray::show_context_menu(self.hwnd);
        }
    }

    fn desired_expanded_height(&self) -> f32 {
        let cap = self.config.notch.expanded_height_px.max(300) as f32;
        let h = if self.power_menu_open {
            268.0
        } else if self.tray_panel_open {
            if self.tray_items_cache.is_empty() {
                210.0
            } else {
                let vis_rows = ((self.tray_items_cache.len() + 1) / 2).clamp(1, 4) as f32;
                58.0 + 28.0 + vis_rows * 34.0 + (vis_rows - 1.0) * 6.0 + 18.0
            }
        } else {
            match self.active_tab {
                NotchTab::Media => 246.0,
                NotchTab::Control => 248.0,
                NotchTab::Focus | NotchTab::Timer => 240.0,
                NotchTab::Shelf => 246.0,
                NotchTab::Daily => {
                    if self.daily_search_open {
                        284.0
                    } else {
                        268.0
                    }
                }
                NotchTab::Calendar => {
                    let (year, month, _) = holiday::today_local();
                    let rows = renderer::calendar_month_week_rows(year, month) as f32;
                    58.0 + 38.0 + rows * 29.0 + 18.0
                }
            }
        };
        h.min(cap)
    }

    fn poll_pointer_intent(&mut self) -> (POINT, Option<(f32, f32)>) {
        let mut pt = POINT::default();
        let mut cursor_local = None;
        if unsafe { GetCursorPos(&mut pt).is_ok() } {
            let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
            let center_x = screen_w / 2;
            let target_exp_h = self.desired_expanded_height();
            let hit_w = if self.expanded {
                self.config.notch.expanded_width_px / 2 + 8
            } else {
                self.config.notch.resting_width_px / 2 + 6
            };
            let hit_h = if self.expanded {
                target_exp_h.ceil() as i32 + 12
            } else {
                self.config.notch.resting_height_px + 6
            };

            let inside = (pt.x - center_x).abs() <= hit_w && pt.y <= hit_h;
            let want_expanded =
                inside || self.daily_search_open || NOTCH_VOL_DRAGGING.load(Ordering::SeqCst);
            self.set_notch_click_through(!want_expanded);

            if want_expanded != self.expanded {
                self.expanded = want_expanded;
                if !want_expanded {
                    self.power_menu_open = false;
                    self.shutdown_confirm = false;
                    self.set_tray_panel_open(false);
                }
                let (tw, th) = if want_expanded {
                    (self.config.notch.expanded_width_px as f32, target_exp_h)
                } else {
                    (
                        self.config.notch.resting_width_px as f32,
                        self.config.notch.resting_height_px as f32,
                    )
                };
                self.notch_spring.set_target(tw, th);
            } else if want_expanded && (self.notch_spring.height.target - target_exp_h).abs() > 0.5
            {
                self.notch_spring
                    .set_target(self.config.notch.expanded_width_px as f32, target_exp_h);
            }

            if want_expanded {
                cursor_local = Some(((pt.x - self.notch_win_x) as f32, pt.y as f32));
            }
        }
        (pt, cursor_local)
    }

    fn set_notch_click_through(&mut self, click_through: bool) {
        if self.notch_click_through == click_through {
            return;
        }
        self.notch_click_through = click_through;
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

    fn tick_and_present(&mut self) -> windows::core::Result<()> {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.033);
        self.last_frame = now;

        self.taskbar.enforce_hidden();
        let (cursor, cursor_local) = self.poll_pointer_intent();
        let (w, h) = self.notch_spring.step(dt);
        self.scheduler.tick();

        if self.timer.tick() {
            let msg = "Your countdown timer is complete.";
            self.toast.show("Timer Finished", msg, ToastKind::TimerDone);
            tray::show_balloon_notification(self.hwnd, "Timer Finished", msg);
        }

        if let Some((title, body, is_now)) = self.scheduler.poll_prayer_notification() {
            let kind = if is_now {
                ToastKind::PrayerNow
            } else {
                ToastKind::PrayerSoon
            };
            self.toast.show(&title, &body, kind);
            tray::show_balloon_notification(self.hwnd, &title, &body);
        }

        let daily_caret_on = self.daily_search_open
            && ((self.daily_caret_epoch.elapsed().as_millis() / 530) % 2 == 0);

        self.tray_items_cache = self.systray_host.snapshot();
        let total_rows = (self.tray_items_cache.len() + 1) / 2;
        let max_scroll = total_rows.saturating_sub(4);
        if self.tray_scroll_row > max_scroll {
            self.tray_scroll_row = max_scroll;
        }

        let media_snap = self.media.snapshot();
        let holidays = self.holidays.snapshot();
        let holiday_data_available = self.holidays.is_available();
        let notch_state = NotchRenderState {
            active_tab: self.active_tab,
            hidden_tabs: self.hidden_tabs,
            holidays: &holidays,
            holiday_data_available,
            today: holiday::today_local(),
            media: &media_snap,
            scheduler: &self.scheduler,
            timer: &self.timer,
            shelf: &self.shelf,
            volume_pct: self.audio.volume_percent(),
            muted: self.audio.is_muted(),
            volume_dragging: NOTCH_VOL_DRAGGING.load(Ordering::SeqCst),
            power_menu_open: self.power_menu_open,
            shutdown_confirm: self.shutdown_confirm,
            restart_confirm: self.restart_confirm,
            tray_panel_open: self.tray_panel_open,
            tray_items: &self.tray_items_cache,
            tray_scroll_row: self.tray_scroll_row,
            lyrics_enabled: self.lyrics_window.is_enabled(),
            taskbar_mode: self.taskbar.mode(),
            daily_search_open: self.daily_search_open,
            daily_search_query: &self.daily_search_query,
            daily_caret_on,
            cursor_local,
        };
        self.renderer
            .render_notch_frame(w, h, self.expanded, &notch_state)?;
        if let Some(sr) = self.renderer.volume_slider_rect() {
            NOTCH_VOL_LEFT.store(sr.left.round() as i32, Ordering::SeqCst);
            NOTCH_VOL_RIGHT.store(sr.right.round() as i32, Ordering::SeqCst);
            NOTCH_VOL_TOP.store(sr.top.round() as i32, Ordering::SeqCst);
            NOTCH_VOL_BOTTOM.store(sr.bottom.round() as i32, Ordering::SeqCst);
        } else {
            NOTCH_VOL_LEFT.store(0, Ordering::SeqCst);
            NOTCH_VOL_RIGHT.store(0, Ordering::SeqCst);
            NOTCH_VOL_TOP.store(0, Ordering::SeqCst);
            NOTCH_VOL_BOTTOM.store(0, Ordering::SeqCst);
        }

        self.desktop_widgets.tick_and_render(
            self.dock_window.is_show_vitals(),
            &holidays,
            holiday_data_available,
        )?;
        self.dock_window
            .tick_and_render(cursor, dt, self.desktop_widgets.latest_vitals())?;
        self.exit_button.tick_and_render(cursor)?;
        self.toast.tick_and_render()?;
        self.lyrics_window
            .render(&media_snap, self.media.sync_offset_ms(), cursor)?;
        self.wallpaper.tick_and_render()?;
        self.launcher_window.poll_and_render()?;
        self.argus_window.tick_and_render(cursor)?;
        if self.settings_window.is_visible() {
            let (w_weather, w_vitals, w_calendar, w_footprint, w_notes, widgets_on_top) =
                self.desktop_widgets.visibility_flags();
            let snap = SettingsSnapshot {
                taskbar_mode: self.taskbar.mode(),
                dock_auto_hide: self.dock_window.is_auto_hide(),
                dock_show_vitals: self.dock_window.is_show_vitals(),
                notch_tabs_visible: std::array::from_fn(|i| !self.hidden_tabs[i]),
                run_at_startup: self.run_at_startup,
                running_as_admin: tray::is_process_elevated(),
                w_weather,
                w_vitals,
                w_calendar,
                w_footprint,
                w_notes,
                widgets_on_top,
                notes_on_top: self.desktop_widgets.is_notes_always_on_top(),
                lyrics_enabled: self.lyrics_window.is_enabled(),
                lyrics_on_top: self.lyrics_window.is_always_on_top(),
                lyrics_locked: self.lyrics_window.is_click_through_locked(),
                lyrics_opacity: self.lyrics_window.panel_opacity(),
                wp_enabled: self.wallpaper.is_enabled(),
                wp_pause_fs: self.wallpaper.pause_on_fullscreen(),
                wp_mode_id: self.wallpaper.mode_id(),
            };
            self.settings_window.render_if_visible(&snap, cursor)?;
        }
        Ok(())
    }
}

fn create_notch_window(config: &VeloConfig) -> windows::core::Result<(HWND, i32)> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let class_name = w!("VeloNotchHostClass");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let max_w = config.notch.expanded_width_px + 32;
        let max_h = config.notch.expanded_height_px.max(300) + 32;
        let x = (screen_w - max_w) / 2;

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT,
            class_name,
            w!("VeloNotch"),
            WS_POPUP | WS_VISIBLE,
            x,
            0,
            max_w,
            max_h,
            Some(HWND::default()),
            Some(HMENU::default()),
            Some(hinstance.into()),
            None,
        )?;
        Ok((hwnd, x))
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            tray::WM_TRAYICON => {
                let event = (lparam.0 & 0xFFFF) as u32;
                if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                    tray::show_context_menu(hwnd);
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                let cmd = wparam.0 & 0xFFFF;
                if tray::handle_command(cmd) {
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_HOTKEY => {
                if wparam.0 as i32 == launcher::HOTKEY_SPOTLIGHT_ID {
                    launcher::request_toggle();
                } else if wparam.0 as i32 == launcher::HOTKEY_SCRATCHPAD_ID {
                    SCRATCHPAD_HOTKEY_REQ.store(true, Ordering::SeqCst);
                } else if wparam.0 as i32 == HOTKEY_ARGUS_ID {
                    ArgusWindow::request_toggle();
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let vl = NOTCH_VOL_LEFT.load(Ordering::SeqCst);
                let vr = NOTCH_VOL_RIGHT.load(Ordering::SeqCst);
                let vt = NOTCH_VOL_TOP.load(Ordering::SeqCst);
                let vb = NOTCH_VOL_BOTTOM.load(Ordering::SeqCst);
                if vr > vl && x >= vl - 12 && x <= vr + 12 && y >= vt && y <= vb {
                    let _ = SetCapture(hwnd);
                    NOTCH_VOL_DRAGGING.store(true, Ordering::SeqCst);
                    NOTCH_VOL_DRAG_X.store(x, Ordering::SeqCst);
                    return LRESULT(0);
                }
                NOTCH_CLICK_X.store(x, Ordering::SeqCst);
                NOTCH_CLICK_Y.store(y, Ordering::SeqCst);
                NOTCH_CLICK_PENDING.store(true, Ordering::SeqCst);
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                NOTCH_CLICK_X.store(x, Ordering::SeqCst);
                NOTCH_CLICK_Y.store(y, Ordering::SeqCst);
                NOTCH_DBLCLICK_PENDING.store(true, Ordering::SeqCst);
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                if NOTCH_TRAY_OPEN.load(Ordering::SeqCst) {
                    let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    NOTCH_WHEEL_DELTA.fetch_add(delta, Ordering::SeqCst);
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_MOUSEMOVE => {
                if NOTCH_VOL_DRAGGING.load(Ordering::SeqCst) {
                    let x = (lparam.0 & 0xFFFF) as i16 as i32;
                    NOTCH_VOL_DRAG_X.store(x, Ordering::SeqCst);
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONUP => {
                if NOTCH_VOL_DRAGGING.swap(false, Ordering::SeqCst) {
                    let _ = ReleaseCapture();
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CAPTURECHANGED => {
                NOTCH_VOL_DRAGGING.store(false, Ordering::SeqCst);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CHAR => {
                if DAILY_SEARCH_ACTIVE.load(Ordering::SeqCst) {
                    if let Some(ch) = char::from_u32(wparam.0 as u32) {
                        if !ch.is_control() {
                            push_notch_key(NotchKeyEvent::Char(ch));
                        }
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_KEYDOWN => {
                if DAILY_SEARCH_ACTIVE.load(Ordering::SeqCst) {
                    let vk = wparam.0 as u16;
                    if vk == VK_BACK.0 {
                        push_notch_key(NotchKeyEvent::Backspace);
                    } else if vk == VK_RETURN.0 {
                        push_notch_key(NotchKeyEvent::Submit);
                    } else if vk == VK_ESCAPE.0 {
                        push_notch_key(NotchKeyEvent::Cancel);
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_ACTIVATE => {
                if DAILY_SEARCH_ACTIVE.load(Ordering::SeqCst) && (wparam.0 & 0xFFFF) == 0 {
                    push_notch_key(NotchKeyEvent::Deactivate);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_RBUTTONUP => {
                if NOTCH_TRAY_OPEN.load(Ordering::SeqCst) {
                    let x = (lparam.0 & 0xFFFF) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                    NOTCH_RCLICK_X.store(x, Ordering::SeqCst);
                    NOTCH_RCLICK_Y.store(y, Ordering::SeqCst);
                    NOTCH_RCLICK_PENDING.store(true, Ordering::SeqCst);
                } else {
                    tray::show_context_menu(hwnd);
                }
                LRESULT(0)
            }
            WM_CLIPBOARDUPDATE => {
                if let Some(txt) = shelf::read_clipboard_text_preview() {
                    shelf::enqueue_clipboard_text(txt);
                }
                LRESULT(0)
            }
            WM_DROPFILES => {
                shelf::enqueue_dropped_files(wparam.0 as isize);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn execute_power_sleep() {
    unsafe {
        let _ = SetSuspendState(false, false, false);
    }
}

fn execute_power_hibernate() {
    unsafe {
        if !SetSuspendState(true, false, false) {
            let _ = Command::new("shutdown")
                .args(["/h"])
                .creation_flags(0x0800_0000)
                .spawn();
        }
    }
}

fn execute_power_switch_user() {
    #[link(name = "wtsapi32")]
    unsafe extern "system" {
        fn WTSDisconnectSession(hserver: isize, sessionid: u32, bwait: i32) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn LockWorkStation() -> i32;
    }
    unsafe {
        if WTSDisconnectSession(0, 0xFFFF_FFFF, 0) == 0 {
            let _ = LockWorkStation();
        }
    }
}

fn execute_power_shutdown() {
    let _ = Command::new("shutdown")
        .args(["/s", "/t", "0"])
        .creation_flags(0x0800_0000)
        .spawn();
}

fn execute_power_restart() {
    let _ = Command::new("shutdown")
        .args(["/r", "/t", "0"])
        .creation_flags(0x0800_0000)
        .spawn();
}

fn open_windows_uri(uri: &str) {
    let _ = Command::new("explorer.exe")
        .arg(uri)
        .creation_flags(0x0800_0000)
        .spawn();
}

fn launch_wallpaper_studio() {
    let base = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let studio_dir = base.join("wallpaper-studio");
    let packed_candidates = [
        studio_dir.join("release").join("win-unpacked").join("Three.js Living Wallpaper Studio.exe"),
        base.join("Three.js Living Wallpaper Studio.exe"),
    ];
    for exe in packed_candidates {
        if exe.exists() {
            let _ = Command::new(exe).spawn();
            return;
        }
    }
    if studio_dir.join("package.json").exists() {
        let _ = Command::new("cmd.exe")
            .args(["/c", "start", "", "npm", "run", "dev:electron"])
            .current_dir(&studio_dir)
            .creation_flags(0x0800_0000)
            .spawn();
    }
}
