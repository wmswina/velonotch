use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible, SW_HIDE,
    SW_SHOW, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    ShowWindow,
};
use windows::core::{PCWSTR, PWSTR, w};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskbarMode {
    Normal = 0,
    AutoHide = 1,
    FullHide = 2,
}

impl TaskbarMode {
    pub fn from_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "full_hide" | "full" | "hidden" => Self::FullHide,
            "auto_hide" | "autohide" | "auto" => Self::AutoHide,
            _ => Self::Normal,
        }
    }

    pub fn from_id(id: i32) -> Self {
        match id {
            2 => Self::FullHide,
            1 => Self::AutoHide,
            _ => Self::Normal,
        }
    }

    pub fn id(self) -> i32 {
        self as i32
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::FullHide => "full_hide",
            Self::AutoHide => "auto_hide",
            Self::Normal => "normal",
        }
    }

    pub fn button_label(self) -> &'static str {
        match self {
            Self::FullHide => "Taskbar: Full Hide",
            Self::AutoHide => "Taskbar: Auto-Hide",
            Self::Normal => "Taskbar: Normal",
        }
    }
}

/// Safely controls the native Windows 11 Taskbar across three reversible modes:
/// - FullHide: hides Shell_TrayWnd + Shell_SecondaryTrayWnd so hovering the bottom Smart Dock
///   never triggers the Windows taskbar pop-up, while reclaiming the bottom screen work area.
/// - AutoHide: keeps native Windows auto-hide active.
/// - Normal: restores the standard always-visible Windows taskbar.
/// Always restores the user's exact taskbar visibility & setting cleanly on Drop when exiting.
pub struct TaskbarManager {
    original_state: usize,
    mode: TaskbarMode,
    skip_restore: bool,
    last_enforce: Instant,
    mode_set_at: Instant,
    reapply_stage: u8,
}

impl TaskbarManager {
    pub fn new(initial_mode: TaskbarMode) -> Self {
        let original_state = read_taskbar_state();
        let now = Instant::now();
        let mut mgr = Self {
            original_state,
            mode: TaskbarMode::Normal,
            skip_restore: false,
            last_enforce: now,
            mode_set_at: now,
            reapply_stage: 0,
        };
        mgr.set_mode(initial_mode);
        mgr
    }

    pub fn set_mode(&mut self, mode: TaskbarMode) {
        self.mode = mode;
        self.mode_set_at = Instant::now();
        match mode {
            TaskbarMode::FullHide => {
                // Enable auto-hide first so maximized windows reclaim the full bottom work area,
                // then hide primary & secondary taskbar HWNDs so bottom dock hover never summons it.
                self.reapply_stage = 2;
                write_taskbar_state(ABS_AUTOHIDE as usize);
                set_taskbar_windows_visible(false);
            }
            TaskbarMode::AutoHide => {
                self.reapply_stage = 0;
                set_taskbar_windows_visible(true);
                write_taskbar_state(ABS_AUTOHIDE as usize);
            }
            TaskbarMode::Normal => {
                self.reapply_stage = 0;
                set_taskbar_windows_visible(true);
                write_taskbar_state(self.original_state & !(ABS_AUTOHIDE as usize));
            }
        }
    }

    pub fn cycle_mode(&mut self) -> TaskbarMode {
        let next = match self.mode {
            TaskbarMode::FullHide => TaskbarMode::AutoHide,
            TaskbarMode::AutoHide => TaskbarMode::Normal,
            TaskbarMode::Normal => TaskbarMode::FullHide,
        };
        self.set_mode(next);
        next
    }

    pub fn mode(&self) -> TaskbarMode {
        self.mode
    }

    /// Used during Run-as-Administrator handoff so the exiting non-elevated instance
    /// does not flash the hidden taskbar open while the elevated instance starts.
    pub fn skip_restore_on_drop(&mut self) {
        self.skip_restore = true;
    }

    pub fn enforce_hidden(&mut self) {
        if self.mode != TaskbarMode::FullHide {
            return;
        }
        if self.last_enforce.elapsed() < Duration::from_millis(120) {
            return;
        }
        self.last_enforce = Instant::now();

        let elapsed = self.mode_set_at.elapsed();
        let due_startup_reapply = (self.reapply_stage == 2
            && elapsed >= Duration::from_millis(350))
            || (self.reapply_stage == 1 && elapsed >= Duration::from_millis(1200));
        if due_startup_reapply {
            if is_start_or_search_foreground() {
                return;
            }
            write_taskbar_state(ABS_AUTOHIDE as usize);
            set_taskbar_windows_visible(false);
            self.reapply_stage -= 1;
            return;
        }

        if !any_taskbar_window_visible() {
            return;
        }

        if is_start_or_search_foreground() {
            return;
        }

        if (read_taskbar_state() & (ABS_AUTOHIDE as usize)) == 0 {
            write_taskbar_state(ABS_AUTOHIDE as usize);
        }
        set_taskbar_windows_visible(false);
    }
}

fn is_start_or_search_foreground() -> bool {
    if let Some(exe) = foreground_process_name_lower() {
        return exe.ends_with("startmenuexperiencehost.exe")
            || exe.ends_with("searchhost.exe")
            || exe.ends_with("shellexperiencehost.exe")
            || exe.ends_with("shellhost.exe");
    }
    false
}

/// Finds Explorer's real `Shell_TrayWnd` window (never VeloNotch's own proxy `Shell_TrayWnd`).
pub fn find_real_explorer_tray_hwnd() -> Option<HWND> {
    unsafe {
        let self_pid = GetCurrentProcessId();
        let mut prev = HWND::default();
        let mut fallback: Option<HWND> = None;
        while let Ok(cand) = FindWindowExW(
            Some(HWND::default()),
            Some(prev),
            w!("Shell_TrayWnd"),
            PCWSTR::null(),
        ) {
            if cand.0.is_null() {
                break;
            }
            let mut pid: u32 = 0;
            let _ = GetWindowThreadProcessId(cand, Some(&mut pid));
            if pid != 0 && pid != self_pid {
                if let Some(exe) = process_name_lower_for_hwnd(cand) {
                    if exe.ends_with("explorer.exe") {
                        return Some(cand);
                    }
                }
                if fallback.is_none() {
                    fallback = Some(cand);
                }
            }
            prev = cand;
        }
        fallback
    }
}

fn any_taskbar_window_visible() -> bool {
    unsafe {
        if let Some(primary) = find_real_explorer_tray_hwnd() {
            if IsWindowVisible(primary).as_bool() {
                return true;
            }
        }
        let mut prev = HWND::default();
        while let Ok(sec) = FindWindowExW(
            Some(HWND::default()),
            Some(prev),
            w!("Shell_SecondaryTrayWnd"),
            PCWSTR::null(),
        ) {
            if sec.0.is_null() {
                break;
            }
            if IsWindowVisible(sec).as_bool() {
                return true;
            }
            prev = sec;
        }
        false
    }
}

fn foreground_process_name_lower() -> Option<String> {
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        return None;
    }
    process_name_lower_for_hwnd(fg)
}

fn process_name_lower_for_hwnd(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Some(full.to_ascii_lowercase())
    }
}

impl Drop for TaskbarManager {
    fn drop(&mut self) {
        if self.skip_restore {
            return;
        }
        // Always unhide taskbar windows and restore original Windows 11 auto-hide flag on exit
        set_taskbar_windows_visible(true);
        write_taskbar_state(self.original_state);
    }
}

fn set_taskbar_windows_visible(visible: bool) {
    let apply = |hwnd: HWND| unsafe {
        if visible {
            let _ = ShowWindow(hwnd, SW_SHOW);
        } else {
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND::default()),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW,
            );
        }
    };
    unsafe {
        if let Some(primary) = find_real_explorer_tray_hwnd() {
            apply(primary);
        }
        let mut prev = HWND::default();
        while let Ok(sec) = FindWindowExW(
            Some(HWND::default()),
            Some(prev),
            w!("Shell_SecondaryTrayWnd"),
            PCWSTR::null(),
        ) {
            if sec.0.is_null() {
                break;
            }
            apply(sec);
            prev = sec;
        }
    }
}

fn read_taskbar_state() -> usize {
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        if let Some(hwnd) = find_real_explorer_tray_hwnd() {
            abd.hWnd = hwnd;
        }
        SHAppBarMessage(ABM_GETSTATE, &mut abd)
    }
}

fn write_taskbar_state(state: usize) {
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            lParam: LPARAM(state as isize),
            ..Default::default()
        };
        if let Some(hwnd) = find_real_explorer_tray_hwnd() {
            abd.hWnd = hwnd;
        }
        let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
    }
}
