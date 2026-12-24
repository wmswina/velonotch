use crate::taskbar::TaskbarMode;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use windows::Win32::Foundation::{HINSTANCE, HWND, POINT};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, IDI_APPLICATION, LoadIconW,
    MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, PostQuitMessage,
    SW_SHOWNORMAL, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON,
    TrackPopupMenu, WM_APP,
};
use windows::core::{HSTRING, PCWSTR, w};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn CloseHandle(h_object: *mut c_void) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(
        process_handle: *mut c_void,
        desired_access: u32,
        token_handle: *mut *mut c_void,
    ) -> i32;
    fn GetTokenInformation(
        token_handle: *mut c_void,
        token_information_class: u32,
        token_information: *mut c_void,
        token_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
}

pub const WM_TRAYICON: u32 = WM_APP + 42;
pub const IDM_TASKBAR_FULL_HIDE: usize = 1001;
pub const IDM_TASKBAR_AUTO_HIDE: usize = 1030;
pub const IDM_TASKBAR_NORMAL: usize = 1031;
pub const IDM_RUN_AS_ADMIN: usize = 1032;
pub const IDM_DOCK_AUTO_HIDE: usize = 1033;
pub const IDM_OPEN_SETTINGS: usize = 1034;
pub const IDM_RUN_AT_STARTUP: usize = 1035;
pub const IDM_OPEN_ARGUS: usize = 1036;
pub const IDM_OPEN_CONFIG: usize = 1002;
pub const IDM_EXIT: usize = 1003;
pub const IDM_TOGGLE_LYRICS: usize = 1004;
pub const IDM_TOGGLE_LYRICS_ON_TOP: usize = 1008;
pub const IDM_TOGGLE_LYRICS_LOCK: usize = 1005;
pub const IDM_LYRICS_OFFSET_MINUS: usize = 1006;
pub const IDM_LYRICS_OFFSET_PLUS: usize = 1007;
pub const IDM_WIDGET_WEATHER: usize = 1010;
pub const IDM_WIDGET_VITALS: usize = 1011;
pub const IDM_WIDGET_CALENDAR: usize = 1012;
pub const IDM_WIDGET_FOOTPRINT: usize = 1013;
pub const IDM_WIDGET_NOTES: usize = 1014;
pub const IDM_WIDGETS_ON_TOP: usize = 1015;
pub const IDM_OPEN_NOTES_FILE: usize = 1016;
pub const IDM_NOTES_ON_TOP: usize = 1017;
pub const IDM_WP_TOGGLE: usize = 1020;
pub const IDM_WP_PAUSE_FS: usize = 1021;
pub const IDM_WP_WEATHER_SYNC: usize = 1028;
pub const IDM_WP_AURORA: usize = 1022;
pub const IDM_WP_OBSIDIAN: usize = 1023;
pub const IDM_WP_ALPINE: usize = 1024;
pub const IDM_WP_RAIN: usize = 1025;
pub const IDM_WP_SILK: usize = 1026;
pub const IDM_WP_PICK_VIDEO: usize = 1027;
pub const IDM_WP_OPEN_STUDIO: usize = 1029;
pub const IDM_WP_3D_BASE: usize = 1040;

static TASKBAR_MODE_ID: AtomicI32 = AtomicI32::new(2);
static TASKBAR_MODE_REQ: AtomicI32 = AtomicI32::new(-1);
static DOCK_AUTO_HIDE: AtomicBool = AtomicBool::new(true);
static TOGGLE_DOCK_AUTO_HIDE_REQ: AtomicBool = AtomicBool::new(false);
static RUN_AT_STARTUP: AtomicBool = AtomicBool::new(true);
static TOGGLE_RUN_AT_STARTUP_REQ: AtomicBool = AtomicBool::new(false);
static OPEN_SETTINGS_REQ: AtomicBool = AtomicBool::new(false);
static RUNNING_AS_ADMIN: AtomicBool = AtomicBool::new(false);
static RUN_AS_ADMIN_REQ: AtomicBool = AtomicBool::new(false);
static LYRICS_VISIBLE: AtomicBool = AtomicBool::new(true);
static TOGGLE_LYRICS_REQ: AtomicBool = AtomicBool::new(false);
static LYRICS_ON_TOP: AtomicBool = AtomicBool::new(true);
static TOGGLE_LYRICS_ON_TOP_REQ: AtomicBool = AtomicBool::new(false);
static LYRICS_LOCKED: AtomicBool = AtomicBool::new(false);
static TOGGLE_LYRICS_LOCK_REQ: AtomicBool = AtomicBool::new(false);
static LYRICS_OFFSET_DELTA_MS: AtomicI32 = AtomicI32::new(0);

static WIDGET_WEATHER_VIS: AtomicBool = AtomicBool::new(true);
static WIDGET_VITALS_VIS: AtomicBool = AtomicBool::new(true);
static WIDGET_CALENDAR_VIS: AtomicBool = AtomicBool::new(true);
static WIDGET_FOOTPRINT_VIS: AtomicBool = AtomicBool::new(true);
static WIDGET_NOTES_VIS: AtomicBool = AtomicBool::new(true);
static WIDGETS_ON_TOP: AtomicBool = AtomicBool::new(false);
static NOTES_ON_TOP: AtomicBool = AtomicBool::new(false);

static TOGGLE_WIDGET_WEATHER_REQ: AtomicBool = AtomicBool::new(false);
static TOGGLE_WIDGET_VITALS_REQ: AtomicBool = AtomicBool::new(false);
static TOGGLE_WIDGET_CALENDAR_REQ: AtomicBool = AtomicBool::new(false);
static TOGGLE_WIDGET_FOOTPRINT_REQ: AtomicBool = AtomicBool::new(false);
static TOGGLE_WIDGET_NOTES_REQ: AtomicBool = AtomicBool::new(false);
static TOGGLE_WIDGETS_ON_TOP_REQ: AtomicBool = AtomicBool::new(false);
static TOGGLE_NOTES_ON_TOP_REQ: AtomicBool = AtomicBool::new(false);

static WP_ENABLED: AtomicBool = AtomicBool::new(true);
static WP_PAUSE_FS: AtomicBool = AtomicBool::new(true);
static WP_MODE_ID: AtomicI32 = AtomicI32::new(4);
static TOGGLE_WP_REQ: AtomicBool = AtomicBool::new(false);
static TOGGLE_WP_PAUSE_FS_REQ: AtomicBool = AtomicBool::new(false);
static WP_MODE_REQ: AtomicI32 = AtomicI32::new(0);
static WP_PICK_VIDEO_REQ: AtomicBool = AtomicBool::new(false);
static OPEN_WP_STUDIO_REQ: AtomicBool = AtomicBool::new(false);

pub fn set_taskbar_mode_checked(mode: TaskbarMode) {
    TASKBAR_MODE_ID.store(mode.id(), Ordering::SeqCst);
}

pub fn take_taskbar_mode_request() -> Option<TaskbarMode> {
    let raw = TASKBAR_MODE_REQ.swap(-1, Ordering::SeqCst);
    if raw >= 0 {
        Some(TaskbarMode::from_id(raw))
    } else {
        None
    }
}

pub fn set_dock_auto_hide_checked(checked: bool) {
    DOCK_AUTO_HIDE.store(checked, Ordering::SeqCst);
}

pub fn take_toggle_dock_auto_hide() -> bool {
    TOGGLE_DOCK_AUTO_HIDE_REQ.swap(false, Ordering::SeqCst)
}

pub fn set_run_at_startup_checked(checked: bool) {
    RUN_AT_STARTUP.store(checked, Ordering::SeqCst);
}

pub fn take_toggle_run_at_startup() -> bool {
    TOGGLE_RUN_AT_STARTUP_REQ.swap(false, Ordering::SeqCst)
}

pub fn take_open_settings_request() -> bool {
    OPEN_SETTINGS_REQ.swap(false, Ordering::SeqCst)
}

/// Displays a native Windows 11 system tray balloon notification (used for Prayer & Timer alerts).
pub fn show_balloon_notification(hwnd: HWND, title: &str, message: &str) {
    unsafe {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_INFO,
            ..Default::default()
        };
        for (dst, src) in nid.szInfoTitle.iter_mut().zip(title.encode_utf16()) {
            *dst = src;
        }
        for (dst, src) in nid.szInfo.iter_mut().zip(message.encode_utf16()) {
            *dst = src;
        }
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

pub fn set_running_as_admin(elevated: bool) {
    RUNNING_AS_ADMIN.store(elevated, Ordering::SeqCst);
}

pub fn take_run_as_admin_request() -> bool {
    RUN_AS_ADMIN_REQ.swap(false, Ordering::SeqCst)
}

/// Returns true if the current VeloNotch process holds an elevated Administrator token.
pub fn is_process_elevated() -> bool {
    unsafe {
        let mut token: *mut c_void = std::ptr::null_mut();
        const TOKEN_QUERY: u32 = 0x0008;
        const TOKEN_ELEVATION_CLASS: u32 = 20;
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 || token.is_null() {
            return false;
        }
        let mut elevated: u32 = 0;
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TOKEN_ELEVATION_CLASS,
            (&mut elevated as *mut u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elevated != 0
    }
}

/// Relaunches velonotch.exe with the Windows "runas" UAC verb so the Smart Dock can
/// minimize, restore, and maximize elevated Administrator windows like Task Manager.
/// Returns true only if elevation succeeded (false if the user canceled UAC).
pub fn relaunch_as_administrator(hwnd: HWND) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let exe_h = HSTRING::from(exe.as_os_str());
    let dir_h = exe
        .parent()
        .map(|d| HSTRING::from(d.as_os_str()))
        .unwrap_or_default();
    unsafe {
        let res = ShellExecuteW(
            Some(hwnd),
            w!("runas"),
            PCWSTR(exe_h.as_ptr()),
            PCWSTR::null(),
            if dir_h.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(dir_h.as_ptr())
            },
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

pub fn set_lyrics_visible_checked(checked: bool) {
    LYRICS_VISIBLE.store(checked, Ordering::SeqCst);
}

pub fn take_toggle_lyrics_request() -> bool {
    TOGGLE_LYRICS_REQ.swap(false, Ordering::SeqCst)
}

pub fn set_lyrics_on_top_checked(checked: bool) {
    LYRICS_ON_TOP.store(checked, Ordering::SeqCst);
}

pub fn take_toggle_lyrics_on_top_request() -> bool {
    TOGGLE_LYRICS_ON_TOP_REQ.swap(false, Ordering::SeqCst)
}

pub fn set_lyrics_locked_checked(checked: bool) {
    LYRICS_LOCKED.store(checked, Ordering::SeqCst);
}

pub fn take_toggle_lyrics_lock_request() -> bool {
    TOGGLE_LYRICS_LOCK_REQ.swap(false, Ordering::SeqCst)
}

pub fn take_lyrics_offset_delta() -> i32 {
    LYRICS_OFFSET_DELTA_MS.swap(0, Ordering::SeqCst)
}

pub fn set_widget_states(
    weather: bool,
    vitals: bool,
    calendar: bool,
    footprint: bool,
    notes: bool,
    on_top: bool,
) {
    WIDGET_WEATHER_VIS.store(weather, Ordering::SeqCst);
    WIDGET_VITALS_VIS.store(vitals, Ordering::SeqCst);
    WIDGET_CALENDAR_VIS.store(calendar, Ordering::SeqCst);
    WIDGET_FOOTPRINT_VIS.store(footprint, Ordering::SeqCst);
    WIDGET_NOTES_VIS.store(notes, Ordering::SeqCst);
    WIDGETS_ON_TOP.store(on_top, Ordering::SeqCst);
}

pub fn take_toggle_weather_widget() -> bool {
    TOGGLE_WIDGET_WEATHER_REQ.swap(false, Ordering::SeqCst)
}

pub fn take_toggle_vitals_widget() -> bool {
    TOGGLE_WIDGET_VITALS_REQ.swap(false, Ordering::SeqCst)
}

pub fn take_toggle_calendar_widget() -> bool {
    TOGGLE_WIDGET_CALENDAR_REQ.swap(false, Ordering::SeqCst)
}

pub fn take_toggle_footprint_widget() -> bool {
    TOGGLE_WIDGET_FOOTPRINT_REQ.swap(false, Ordering::SeqCst)
}

pub fn take_toggle_notes_widget() -> bool {
    TOGGLE_WIDGET_NOTES_REQ.swap(false, Ordering::SeqCst)
}

pub fn take_toggle_widgets_on_top() -> bool {
    TOGGLE_WIDGETS_ON_TOP_REQ.swap(false, Ordering::SeqCst)
}

pub fn set_scratchpad_on_top_checked(checked: bool) {
    NOTES_ON_TOP.store(checked, Ordering::SeqCst);
}

pub fn take_toggle_scratchpad_on_top() -> bool {
    TOGGLE_NOTES_ON_TOP_REQ.swap(false, Ordering::SeqCst)
}

pub fn set_wallpaper_state(enabled: bool, pause_fs: bool, mode_id: i32) {
    WP_ENABLED.store(enabled, Ordering::SeqCst);
    WP_PAUSE_FS.store(pause_fs, Ordering::SeqCst);
    WP_MODE_ID.store(mode_id, Ordering::SeqCst);
}

pub fn take_toggle_wallpaper() -> bool {
    TOGGLE_WP_REQ.swap(false, Ordering::SeqCst)
}

pub fn take_toggle_wallpaper_pause_fs() -> bool {
    TOGGLE_WP_PAUSE_FS_REQ.swap(false, Ordering::SeqCst)
}

pub fn take_wallpaper_mode_request() -> i32 {
    WP_MODE_REQ.swap(0, Ordering::SeqCst)
}

pub fn take_pick_wallpaper_video() -> bool {
    WP_PICK_VIDEO_REQ.swap(false, Ordering::SeqCst)
}

pub fn take_open_wallpaper_studio() -> bool {
    OPEN_WP_STUDIO_REQ.swap(false, Ordering::SeqCst)
}

/// Native Windows 11 System Tray icon with automatic cleanup on Drop.
pub struct TrayIcon {
    hwnd: HWND,
    added: bool,
}

impl TrayIcon {
    pub fn add(hwnd: HWND) -> Self {
        unsafe {
            let icon = LoadIconW(Some(HINSTANCE::default()), IDI_APPLICATION).unwrap_or_default();
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: WM_TRAYICON,
                hIcon: icon,
                ..Default::default()
            };

            let tip = "VeloNotch — Right-click for Widgets, Lyrics, Taskbar & Exit";
            for (dst, src) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
                *dst = src;
            }

            let added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
            Self { hwnd, added }
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if self.added {
            unsafe {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: self.hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
    }
}

fn check_flag(flag: &AtomicBool) -> windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS {
    if flag.load(Ordering::SeqCst) {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    }
}

/// Displays the native Win32 right-click context menu next to the system tray icon.
pub unsafe fn show_context_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };

        let _ = AppendMenuW(
            menu,
            MF_STRING,
            IDM_OPEN_SETTINGS,
            w!("VeloNotch Settings..."),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            IDM_OPEN_ARGUS,
            w!("Argus System Monitor (Ctrl+Shift+A)"),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        if let Ok(widgets_sub) = CreatePopupMenu() {
            let _ = AppendMenuW(
                widgets_sub,
                check_flag(&WIDGET_WEATHER_VIS),
                IDM_WIDGET_WEATHER,
                w!("Live Weather"),
            );
            let _ = AppendMenuW(
                widgets_sub,
                check_flag(&WIDGET_VITALS_VIS),
                IDM_WIDGET_VITALS,
                w!("Battery & System Vitals"),
            );
            let _ = AppendMenuW(
                widgets_sub,
                check_flag(&WIDGET_CALENDAR_VIS),
                IDM_WIDGET_CALENDAR,
                w!("Calendar & Clock"),
            );
            let _ = AppendMenuW(
                widgets_sub,
                check_flag(&WIDGET_FOOTPRINT_VIS),
                IDM_WIDGET_FOOTPRINT,
                w!("Resource Footprint"),
            );
            let _ = AppendMenuW(
                widgets_sub,
                check_flag(&WIDGET_NOTES_VIS),
                IDM_WIDGET_NOTES,
                w!("Scratchpad Notes (Ctrl+Shift+1)"),
            );
            let _ = AppendMenuW(widgets_sub, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                widgets_sub,
                check_flag(&WIDGETS_ON_TOP),
                IDM_WIDGETS_ON_TOP,
                w!("Keep Widgets Always on Top"),
            );
            let _ = AppendMenuW(
                widgets_sub,
                check_flag(&NOTES_ON_TOP),
                IDM_NOTES_ON_TOP,
                w!("Keep Scratchpad Always on Top"),
            );
            let _ = AppendMenuW(
                widgets_sub,
                MF_STRING,
                IDM_OPEN_NOTES_FILE,
                w!("Edit Scratchpad (velonotch-notes.txt)"),
            );
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                widgets_sub.0 as usize,
                w!("Desktop Widgets"),
            );
        }

        if let Ok(wp_sub) = CreatePopupMenu() {
            let cur_mode = WP_MODE_ID.load(Ordering::SeqCst);
            let mode_flag = |id: i32| {
                if cur_mode == id {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING | MF_UNCHECKED
                }
            };
            let _ = AppendMenuW(wp_sub, check_flag(&WP_ENABLED), IDM_WP_TOGGLE, w!("Enable Live Wallpaper"));
            let _ = AppendMenuW(wp_sub, check_flag(&WP_PAUSE_FS), IDM_WP_PAUSE_FS, w!("Pause on Fullscreen Apps"));
            let _ = AppendMenuW(wp_sub, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(wp_sub, mode_flag(7), IDM_WP_WEATHER_SYNC, w!("Weather Sync (Live Auto)"));
            let _ = AppendMenuW(wp_sub, mode_flag(1), IDM_WP_AURORA, w!("Live Aurora"));
            let _ = AppendMenuW(wp_sub, mode_flag(2), IDM_WP_OBSIDIAN, w!("Obsidian Bloom"));
            let _ = AppendMenuW(wp_sub, mode_flag(3), IDM_WP_ALPINE, w!("Alpine Night"));
            let _ = AppendMenuW(wp_sub, mode_flag(4), IDM_WP_RAIN, w!("Midnight Rain"));
            let _ = AppendMenuW(wp_sub, mode_flag(5), IDM_WP_SILK, w!("Liquid Silk"));
            let _ = AppendMenuW(wp_sub, MF_SEPARATOR, 0, PCWSTR::null());
            if let Ok(sub_3d) = CreatePopupMenu() {
                let scenes_3d = [
                    (10, "01 · Cyberpunk City"),
                    (11, "02 · Floating Island"),
                    (12, "03 · Liquid Chrome"),
                    (13, "04 · Deep Space"),
                    (14, "05 · Japanese Dream"),
                    (15, "06 · Digital Dimension"),
                    (16, "07 · Deep Ocean"),
                    (17, "08 · Minimalist Mountains"),
                    (18, "09 · Orbital Machine"),
                    (19, "10 · Cosmic Tree"),
                ];
                for (i, (mode_id, label)) in scenes_3d.into_iter().enumerate() {
                    let h = HSTRING::from(label);
                    let _ = AppendMenuW(sub_3d, mode_flag(mode_id), IDM_WP_3D_BASE + i, PCWSTR(h.as_ptr()));
                }
                let _ = AppendMenuW(wp_sub, MF_POPUP, sub_3d.0 as usize, w!("3D Shaders (Rust GPU)"));
            }
            let _ = AppendMenuW(wp_sub, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(wp_sub, mode_flag(6), IDM_WP_PICK_VIDEO, w!("Choose Video File (.mp4 / .wmv)..."));
            let _ = AppendMenuW(wp_sub, MF_STRING, IDM_WP_OPEN_STUDIO, w!("Open 3D Wallpaper Studio..."));
            let _ = AppendMenuW(menu, MF_POPUP, wp_sub.0 as usize, w!("Live Wallpaper"));
        }

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            menu,
            check_flag(&LYRICS_VISIBLE),
            IDM_TOGGLE_LYRICS,
            w!("Show Synced Lyrics"),
        );
        let _ = AppendMenuW(
            menu,
            check_flag(&LYRICS_ON_TOP),
            IDM_TOGGLE_LYRICS_ON_TOP,
            w!("Keep Lyrics Always on Top"),
        );
        let _ = AppendMenuW(
            menu,
            check_flag(&LYRICS_LOCKED),
            IDM_TOGGLE_LYRICS_LOCK,
            w!("Lock Lyrics Position (Click-Through)"),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            IDM_LYRICS_OFFSET_MINUS,
            w!("Lyrics Sync -0.25s (Earlier)"),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            IDM_LYRICS_OFFSET_PLUS,
            w!("Lyrics Sync +0.25s (Later)"),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            menu,
            check_flag(&DOCK_AUTO_HIDE),
            IDM_DOCK_AUTO_HIDE,
            w!("Auto-Hide Smart Dock"),
        );
        if let Ok(tb_sub) = CreatePopupMenu() {
            let cur_tb = TASKBAR_MODE_ID.load(Ordering::SeqCst);
            let tb_flag = |id: i32| {
                if cur_tb == id {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING | MF_UNCHECKED
                }
            };
            let _ = AppendMenuW(
                tb_sub,
                tb_flag(TaskbarMode::FullHide.id()),
                IDM_TASKBAR_FULL_HIDE,
                w!("Full Hide (No Hover Pop-Up · Notch Control restores)"),
            );
            let _ = AppendMenuW(
                tb_sub,
                tb_flag(TaskbarMode::AutoHide.id()),
                IDM_TASKBAR_AUTO_HIDE,
                w!("Auto-Hide (Show on Bottom Edge)"),
            );
            let _ = AppendMenuW(
                tb_sub,
                tb_flag(TaskbarMode::Normal.id()),
                IDM_TASKBAR_NORMAL,
                w!("Normal (Always Visible)"),
            );
            let _ = AppendMenuW(menu, MF_POPUP, tb_sub.0 as usize, w!("Windows Taskbar"));
        }
        let _ = AppendMenuW(
            menu,
            check_flag(&RUN_AT_STARTUP),
            IDM_RUN_AT_STARTUP,
            w!("Run at Windows Startup"),
        );
        if RUNNING_AS_ADMIN.load(Ordering::SeqCst) {
            let _ = AppendMenuW(
                menu,
                MF_STRING | MF_CHECKED | MF_GRAYED,
                IDM_RUN_AS_ADMIN,
                w!("Running as Administrator (Active)"),
            );
        } else {
            let _ = AppendMenuW(
                menu,
                MF_STRING | MF_UNCHECKED,
                IDM_RUN_AS_ADMIN,
                w!("Run as Administrator (Fix Task Manager)"),
            );
        }
        let _ = AppendMenuW(menu, MF_STRING, IDM_OPEN_CONFIG, w!("Edit velonotch.toml"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, IDM_EXIT, w!("Exit VeloNotch"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Required by Win32 so clicking outside dismisses the tray menu properly
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
    }
}

pub unsafe fn handle_command(cmd_id: usize) -> bool {
    unsafe {
        match cmd_id {
            IDM_WIDGET_WEATHER => {
                TOGGLE_WIDGET_WEATHER_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_WIDGET_VITALS => {
                TOGGLE_WIDGET_VITALS_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_WIDGET_CALENDAR => {
                TOGGLE_WIDGET_CALENDAR_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_WIDGET_FOOTPRINT => {
                TOGGLE_WIDGET_FOOTPRINT_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_WIDGET_NOTES => {
                TOGGLE_WIDGET_NOTES_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_WIDGETS_ON_TOP => {
                TOGGLE_WIDGETS_ON_TOP_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_NOTES_ON_TOP => {
                TOGGLE_NOTES_ON_TOP_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_OPEN_NOTES_FILE => {
                crate::widget_windows::open_notes_file();
                true
            }
            IDM_WP_TOGGLE => {
                TOGGLE_WP_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_WP_PAUSE_FS => {
                TOGGLE_WP_PAUSE_FS_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_WP_WEATHER_SYNC => {
                WP_MODE_REQ.store(7, Ordering::SeqCst);
                true
            }
            IDM_WP_AURORA => {
                WP_MODE_REQ.store(1, Ordering::SeqCst);
                true
            }
            IDM_WP_OBSIDIAN => {
                WP_MODE_REQ.store(2, Ordering::SeqCst);
                true
            }
            IDM_WP_ALPINE => {
                WP_MODE_REQ.store(3, Ordering::SeqCst);
                true
            }
            IDM_WP_RAIN => {
                WP_MODE_REQ.store(4, Ordering::SeqCst);
                true
            }
            IDM_WP_SILK => {
                WP_MODE_REQ.store(5, Ordering::SeqCst);
                true
            }
            IDM_WP_PICK_VIDEO => {
                WP_PICK_VIDEO_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_WP_OPEN_STUDIO => {
                OPEN_WP_STUDIO_REQ.store(true, Ordering::SeqCst);
                true
            }
            id if (IDM_WP_3D_BASE..IDM_WP_3D_BASE + 10).contains(&id) => {
                WP_MODE_REQ.store(10 + (id - IDM_WP_3D_BASE) as i32, Ordering::SeqCst);
                true
            }
            IDM_TOGGLE_LYRICS => {
                TOGGLE_LYRICS_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_TOGGLE_LYRICS_ON_TOP => {
                TOGGLE_LYRICS_ON_TOP_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_TOGGLE_LYRICS_LOCK => {
                TOGGLE_LYRICS_LOCK_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_LYRICS_OFFSET_MINUS => {
                LYRICS_OFFSET_DELTA_MS.fetch_add(-250, Ordering::SeqCst);
                true
            }
            IDM_LYRICS_OFFSET_PLUS => {
                LYRICS_OFFSET_DELTA_MS.fetch_add(250, Ordering::SeqCst);
                true
            }
            IDM_TASKBAR_FULL_HIDE => {
                TASKBAR_MODE_REQ.store(TaskbarMode::FullHide.id(), Ordering::SeqCst);
                true
            }
            IDM_TASKBAR_AUTO_HIDE => {
                TASKBAR_MODE_REQ.store(TaskbarMode::AutoHide.id(), Ordering::SeqCst);
                true
            }
            IDM_TASKBAR_NORMAL => {
                TASKBAR_MODE_REQ.store(TaskbarMode::Normal.id(), Ordering::SeqCst);
                true
            }
            IDM_DOCK_AUTO_HIDE => {
                TOGGLE_DOCK_AUTO_HIDE_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_OPEN_SETTINGS => {
                OPEN_SETTINGS_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_OPEN_ARGUS => {
                crate::argus_window::ArgusWindow::request_toggle();
                true
            }
            IDM_RUN_AT_STARTUP => {
                TOGGLE_RUN_AT_STARTUP_REQ.store(true, Ordering::SeqCst);
                true
            }
            IDM_RUN_AS_ADMIN => {
                if !RUNNING_AS_ADMIN.load(Ordering::SeqCst) {
                    RUN_AS_ADMIN_REQ.store(true, Ordering::SeqCst);
                }
                true
            }
            IDM_OPEN_CONFIG => {
                let path = crate::config::VeloConfig::ensure_config_file();
                let path_h = HSTRING::from(path.as_os_str());
                let _ = ShellExecuteW(
                    Some(HWND::default()),
                    w!("open"),
                    PCWSTR(path_h.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
                true
            }
            IDM_EXIT => {
                PostQuitMessage(0);
                true
            }
            _ => false,
        }
    }
}
