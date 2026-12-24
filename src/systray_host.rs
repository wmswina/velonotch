use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DI_NORMAL, DefWindowProcW, DestroyWindow,
    DispatchMessageW, DrawIconEx, EnumWindows, GetMessageW, GetWindowThreadProcessId, HICON,
    HMENU, HWND_TOPMOST, IsWindow, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SendMessageTimeoutW, SetForegroundWindow, SetWindowPos, TranslateMessage, WM_CLOSE,
    WM_CONTEXTMENU, WM_COPYDATA, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{BOOL, PWSTR, w};

const SHELLTRAY_SIGNATURE: u32 = 0x3475_3423;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;

const NIF_MESSAGE: u32 = 0x0000_0001;
const NIF_ICON: u32 = 0x0000_0002;
const NIF_TIP: u32 = 0x0000_0004;
const NIF_STATE: u32 = 0x0000_0008;
const NIF_GUID: u32 = 0x0000_0020;
const NIS_HIDDEN: u32 = 0x0000_0001;
const NIN_SELECT: u32 = 0x0400;

const MSGFLT_ALLOW: u32 = 1;

#[link(name = "user32")]
unsafe extern "system" {
    fn ChangeWindowMessageFilterEx(
        hwnd: HWND,
        message: u32,
        action: u32,
        p_change_filter_struct: *mut c_void,
    ) -> i32;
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
    fn DestroyIcon(hicon: *mut c_void) -> i32;
    fn CopyIcon(hicon: *mut c_void) -> *mut c_void;
}

struct TrayCopyPacket {
    bytes: Vec<u8>,
    copied_hicon_raw: isize,
}

static REAL_EXPLORER_TRAY: AtomicIsize = AtomicIsize::new(0);
static SELF_MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static TRAY_ITEMS: OnceLock<Mutex<Vec<TrayAppItem>>> = OnceLock::new();
static ICON_GEN_SEQ: AtomicU64 = AtomicU64::new(1);
static TRAY_WORKER_TX: OnceLock<mpsc::Sender<TrayCopyPacket>> = OnceLock::new();
static MONOTONIC_EPOCH: OnceLock<Instant> = OnceLock::new();
static SYNTHETIC_REFRESH_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

fn monotonic_ms() -> u64 {
    MONOTONIC_EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
}

fn tray_worker_tx() -> &'static mpsc::Sender<TrayCopyPacket> {
    TRAY_WORKER_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<TrayCopyPacket>();
        let _ = std::thread::Builder::new()
            .name("velonotch-systray-worker".to_string())
            .spawn(move || {
                while let Ok(pkt) = rx.recv() {
                    let copied = HICON(pkt.copied_hicon_raw as *mut c_void);
                    unsafe {
                        process_shell_tray_copydata(&pkt.bytes, copied);
                        if !copied.0.is_null() {
                            let _ = DestroyIcon(copied.0);
                        }
                    }
                }
            });
        tx
    })
}

fn tray_store() -> &'static Mutex<Vec<TrayAppItem>> {
    TRAY_ITEMS.get_or_init(|| Mutex::new(Vec::new()))
}

#[derive(Clone)]
pub struct TrayAppItem {
    pub key: (isize, u32),
    pub target_hwnd_raw: isize,
    pub u_id: u32,
    pub callback_msg: u32,
    pub version: u32,
    pub guid: [u8; 16],
    pub tooltip: String,
    pub exe_name: String,
    pub hidden: bool,
    pub icon_pixels: Option<Arc<Vec<u8>>>,
    pub icon_gen: u64,
}

impl TrayAppItem {
    pub fn target_hwnd(&self) -> HWND {
        HWND(self.target_hwnd_raw as *mut c_void)
    }

    pub fn display_label(&self) -> &str {
        for line in self.tooltip.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
        if !self.exe_name.is_empty() {
            &self.exe_name
        } else {
            "Tray App"
        }
    }
}

/// Pure-Win32 `Shell_TrayWnd` proxy that captures `Shell_NotifyIconW` (`WM_COPYDATA`)
/// updates from background Windows applications while forwarding every message intact to
/// Explorer's real `Shell_TrayWnd` (zero DLL injection).
pub struct SysTrayHost {
    proxy_hwnd_raw: isize,
    proxy_thread: Option<JoinHandle<()>>,
    last_prune: Instant,
}

impl SysTrayHost {
    pub fn new(self_main_hwnd: HWND) -> Self {
        SELF_MAIN_HWND.store(self_main_hwnd.0 as isize, Ordering::SeqCst);
        let explorer_tray = crate::taskbar::find_real_explorer_tray_hwnd()
            .map(|h| h.0 as isize)
            .unwrap_or(0);
        REAL_EXPLORER_TRAY.store(explorer_tray, Ordering::SeqCst);

        // Warm up the background COPYDATA worker before any notifications arrive.
        let _ = tray_worker_tx();

        let (ready_tx, ready_rx) = mpsc::sync_channel::<isize>(1);
        let proxy_thread = std::thread::Builder::new()
            .name("velonotch-systray-proxy".to_string())
            .spawn(move || unsafe {
                let hinst: HINSTANCE = GetModuleHandleW(None).map(|h| h.into()).unwrap_or_default();
                let class_name = w!("Shell_TrayWnd");
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(systray_proxy_wnd_proc),
                    hInstance: hinst,
                    lpszClassName: class_name,
                    ..Default::default()
                };
                RegisterClassExW(&wc);

                let hwnd = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    class_name,
                    w!(""),
                    WS_POPUP,
                    -32000,
                    -32000,
                    0,
                    0,
                    Some(HWND::default()),
                    Some(HMENU::default()),
                    Some(hinst),
                    None,
                )
                .unwrap_or_default();

                if !hwnd.0.is_null() {
                    // Place proxy at top Z-order so FindWindowW("Shell_TrayWnd", NULL) hits it first,
                    // while keeping it 0x0 off-screen and invisible.
                    let _ = SetWindowPos(
                        hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    let _ = ChangeWindowMessageFilterEx(
                        hwnd,
                        WM_COPYDATA,
                        MSGFLT_ALLOW,
                        std::ptr::null_mut(),
                    );
                }

                let _ = ready_tx.send(hwnd.0 as isize);
                if hwnd.0.is_null() {
                    return;
                }

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .ok();

        let proxy_hwnd_raw = ready_rx.recv().unwrap_or(0);
        if proxy_hwnd_raw != 0 {
            let _ = std::thread::Builder::new()
                .name("velonotch-taskbar-notify".to_string())
                .spawn(broadcast_taskbar_created);
        }

        Self {
            proxy_hwnd_raw,
            proxy_thread,
            last_prune: Instant::now(),
        }
    }

    pub fn refresh(&mut self) {
        if REAL_EXPLORER_TRAY.load(Ordering::SeqCst) == 0 {
            if let Some(real) = crate::taskbar::find_real_explorer_tray_hwnd() {
                if real.0 as isize != self.proxy_hwnd_raw {
                    REAL_EXPLORER_TRAY.store(real.0 as isize, Ordering::SeqCst);
                }
            }
        }
        prune_dead_windows();
        let _ = std::thread::Builder::new()
            .name("velonotch-taskbar-notify".to_string())
            .spawn(broadcast_taskbar_created);
    }

    pub fn snapshot(&mut self) -> Vec<TrayAppItem> {
        if self.last_prune.elapsed() >= Duration::from_secs(1) {
            self.last_prune = Instant::now();
            if REAL_EXPLORER_TRAY.load(Ordering::SeqCst) == 0 {
                if let Some(real) = crate::taskbar::find_real_explorer_tray_hwnd() {
                    if real.0 as isize != self.proxy_hwnd_raw {
                        REAL_EXPLORER_TRAY.store(real.0 as isize, Ordering::SeqCst);
                        let _ = std::thread::Builder::new()
                            .name("velonotch-taskbar-notify".to_string())
                            .spawn(broadcast_taskbar_created);
                    }
                }
            }
            prune_dead_windows();
        }
        tray_store()
            .lock()
            .map(|guard| {
                guard
                    .iter()
                    .filter(|item| !item.hidden)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }

    pub fn invoke_left_click(item: &TrayAppItem, pt: POINT, double_click: bool) {
        if item.callback_msg == 0 {
            return;
        }
        let target = item.target_hwnd();
        unsafe {
            if !IsWindow(Some(target)).as_bool() {
                return;
            }
            let mut pid: u32 = 0;
            let _ = GetWindowThreadProcessId(target, Some(&mut pid));
            if pid != 0 {
                let _ = AllowSetForegroundWindow(pid);
            }
            let _ = SetForegroundWindow(target);

            if double_click {
                send_tray_msg(item, WM_LBUTTONDBLCLK, pt);
                send_tray_msg(item, WM_LBUTTONUP, pt);
            } else {
                send_tray_msg(item, WM_LBUTTONDOWN, pt);
                send_tray_msg(item, WM_LBUTTONUP, pt);
                if item.version >= 4 {
                    send_tray_msg(item, NIN_SELECT, pt);
                }
            }
        }
    }

    pub fn invoke_right_click(item: &TrayAppItem, pt: POINT) {
        if item.callback_msg == 0 {
            return;
        }
        let target = item.target_hwnd();
        unsafe {
            if !IsWindow(Some(target)).as_bool() {
                return;
            }
            let mut pid: u32 = 0;
            let _ = GetWindowThreadProcessId(target, Some(&mut pid));
            if pid != 0 {
                let _ = AllowSetForegroundWindow(pid);
            }
            let _ = SetForegroundWindow(target);

            send_tray_msg(item, WM_RBUTTONDOWN, pt);
            send_tray_msg(item, WM_RBUTTONUP, pt);
            send_tray_msg(item, WM_CONTEXTMENU, pt);
        }
    }
}

impl Drop for SysTrayHost {
    fn drop(&mut self) {
        if self.proxy_hwnd_raw != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.proxy_hwnd_raw as *mut c_void)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
            self.proxy_hwnd_raw = 0;
        }
        if let Some(handle) = self.proxy_thread.take() {
            let _ = handle.join();
        }
    }
}

unsafe fn send_tray_msg(item: &TrayAppItem, msg: u32, pt: POINT) {
    unsafe {
        let (wparam, lparam) = if item.version >= 4 {
            let xy = (((pt.y as i16 as u16 as u32) << 16) | (pt.x as i16 as u16 as u32)) as usize;
            let msg_id = (((item.u_id as u16 as u32) << 16) | (msg as u16 as u32)) as isize;
            (WPARAM(xy), LPARAM(msg_id))
        } else {
            (WPARAM(item.u_id as usize), LPARAM(msg as isize))
        };
        let _ = PostMessageW(Some(item.target_hwnd()), item.callback_msg, wparam, lparam);
    }
}

fn should_skip_taskbar_created_exe(exe_path: &str) -> bool {
    let name = Path::new(exe_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        name.as_str(),
        "explorer.exe"
            | "sihost.exe"
            | "shellexperiencehost.exe"
            | "shellhost.exe"
            | "startmenuexperiencehost.exe"
            | "searchhost.exe"
            | "screenclippinghost.exe"
            | "snippingtool.exe"
            | "textinputhost.exe"
            | "ctfmon.exe"
            | "dwm.exe"
            | "applicationframehost.exe"
            | "runtimebroker.exe"
            | "lockapp.exe"
            | "lightshot.exe"
    )
}

unsafe extern "system" fn enum_taskbar_created_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    unsafe {
        let msg = lparam.0 as u32;
        if msg == 0 || hwnd.0.is_null() {
            return BOOL(1);
        }
        let mut pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return BOOL(1);
        }
        let Some(exe_path) = query_exe_path_for_hwnd(hwnd) else {
            // Skip protected SYSTEM/PPL processes we cannot inspect.
            return BOOL(1);
        };
        if should_skip_taskbar_created_exe(&exe_path) {
            return BOOL(1);
        }
        let _ = PostMessageW(Some(hwnd), msg, WPARAM(0), LPARAM(0));
        BOOL(1)
    }
}

fn broadcast_taskbar_created() {
    unsafe {
        let msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        if msg != 0 {
            SYNTHETIC_REFRESH_UNTIL_MS.store(monotonic_ms() + 3000, Ordering::SeqCst);
            let _ = EnumWindows(Some(enum_taskbar_created_proc), LPARAM(msg as isize));
        }
    }
}

fn prune_dead_windows() {
    if let Ok(mut guard) = tray_store().lock() {
        guard.retain(|item| unsafe { IsWindow(Some(item.target_hwnd())).as_bool() });
    }
}

unsafe extern "system" fn systray_proxy_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if msg == WM_CLOSE {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        if msg == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
        }

        if msg == WM_COPYDATA && lparam.0 != 0 {
            let cds = &*(lparam.0 as *const COPYDATASTRUCT);
            let mut is_valid_shelltray = false;
            let mut dw_message = u32::MAX;
            if cds.dwData == 1 && !cds.lpData.is_null() && cds.cbData >= 32 {
                let bytes =
                    std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize)
                        .to_vec();
                if bytes.len() >= 36 && read_u32_le(&bytes, 0) == SHELLTRAY_SIGNATURE {
                    is_valid_shelltray = true;
                    dw_message = read_u32_le(&bytes, 4);
                    let mut copied_hicon_raw = 0isize;
                    if dw_message == NIM_ADD || dw_message == NIM_MODIFY {
                        let raw_hicon = read_u32_le(&bytes[8..], 20);
                        if raw_hicon != 0 {
                            let src_hicon = (raw_hicon as i32) as isize as *mut c_void;
                            let dup = CopyIcon(src_hicon);
                            if !dup.is_null() {
                                copied_hicon_raw = dup as isize;
                            }
                        }
                    }
                    let _ = tray_worker_tx().send(TrayCopyPacket {
                        bytes,
                        copied_hicon_raw,
                    });
                }
            }

            let mut real = REAL_EXPLORER_TRAY.load(Ordering::SeqCst);
            if real == 0 {
                if let Some(found) = crate::taskbar::find_real_explorer_tray_hwnd() {
                    if found != hwnd {
                        real = found.0 as isize;
                        REAL_EXPLORER_TRAY.store(real, Ordering::SeqCst);
                    }
                }
            }
            if real != 0 && real != hwnd.0 as isize {
                let mut res: usize = 0;
                let _ = SendMessageTimeoutW(
                    HWND(real as *mut c_void),
                    WM_COPYDATA,
                    wparam,
                    lparam,
                    SMTO_ABORTIFHUNG,
                    50,
                    Some(&mut res),
                );
                if is_valid_shelltray
                    && dw_message == NIM_ADD
                    && res == 0
                    && monotonic_ms() <= SYNTHETIC_REFRESH_UNTIL_MS.load(Ordering::SeqCst)
                {
                    return LRESULT(1);
                }
                return LRESULT(res as isize);
            }
            return LRESULT(1);
        }

        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

unsafe fn process_shell_tray_copydata(buf: &[u8], copied_hicon: HICON) {
    unsafe {
        if buf.len() < 36 || read_u32_le(buf, 0) != SHELLTRAY_SIGNATURE {
            return;
        }

        let dw_message = read_u32_le(buf, 4);
        let nid = &buf[8..];
        if nid.len() < 24 {
            return;
        }

        // In cross-process Shell_NotifyIconW WM_COPYDATA packets, HWND and HICON are 32-bit sign-extended handles
        // starting right after cbSize (offset 0) inside NOTIFYICONDATA32W.
        let raw_hwnd = read_u32_le(nid, 4);
        let target_hwnd = HWND((raw_hwnd as i32) as isize as *mut c_void);
        if target_hwnd.0.is_null()
            || target_hwnd.0 as isize == SELF_MAIN_HWND.load(Ordering::SeqCst)
        {
            return;
        }

        let u_id = read_u32_le(nid, 8);
        let u_flags = read_u32_le(nid, 12);
        let callback_msg = read_u32_le(nid, 16);
        let hicon = if !copied_hicon.0.is_null() {
            copied_hicon
        } else {
            let raw_hicon = read_u32_le(nid, 20);
            HICON((raw_hicon as i32) as isize as *mut c_void)
        };

        let key = (target_hwnd.0 as isize, u_id);

        if dw_message == NIM_DELETE {
            if let Ok(mut guard) = tray_store().lock() {
                guard.retain(|it| it.key != key);
            }
            return;
        }

        let tip_update = if (u_flags & NIF_TIP) != 0 && nid.len() >= 24 + 128 {
            let max_chars = if nid.len() >= 24 + 256 { 128 } else { 64 };
            Some(read_utf16_z(&nid[24..24 + max_chars * 2]))
        } else {
            None
        };

        let state_update = if (u_flags & NIF_STATE) != 0 && nid.len() >= 288 {
            let dw_state = read_u32_le(nid, 280);
            let dw_state_mask = read_u32_le(nid, 284);
            Some((dw_state, dw_state_mask))
        } else {
            None
        };

        let version_update = if dw_message == NIM_SETVERSION && nid.len() >= 804 {
            Some(read_u32_le(nid, 800))
        } else {
            None
        };

        let guid_update = if (u_flags & NIF_GUID) != 0 && nid.len() >= 952 {
            let mut g = [0u8; 16];
            g.copy_from_slice(&nid[936..952]);
            Some(g)
        } else {
            None
        };

        let exe_path = query_exe_path_for_hwnd(target_hwnd);
        let exe_name = exe_path
            .as_deref()
            .and_then(|p| Path::new(p).file_stem().and_then(|s| s.to_str()))
            .unwrap_or("")
            .to_string();

        let icon_pixels = if (dw_message == NIM_ADD || dw_message == NIM_MODIFY)
            && ((u_flags & NIF_ICON) != 0 || dw_message == NIM_ADD)
        {
            extract_tray_icon_pixels(hicon, exe_path.as_deref())
        } else {
            None
        };

        if let Ok(mut guard) = tray_store().lock() {
            let pos = guard.iter().position(|it| it.key == key).or_else(|| {
                guid_update.and_then(|g| {
                    if g != [0u8; 16] {
                        guard.iter().position(|it| it.guid == g)
                    } else {
                        None
                    }
                })
            });

            if let Some(idx) = pos {
                let entry = &mut guard[idx];
                entry.target_hwnd_raw = target_hwnd.0 as isize;
                entry.key = key;
                if (u_flags & NIF_MESSAGE) != 0 && callback_msg != 0 {
                    entry.callback_msg = callback_msg;
                }
                if let Some(t) = tip_update {
                    entry.tooltip = t;
                }
                if let Some((st, mask)) = state_update {
                    if (mask & NIS_HIDDEN) != 0 {
                        entry.hidden = (st & NIS_HIDDEN) != 0;
                    }
                }
                if let Some(v) = version_update {
                    entry.version = v;
                }
                if let Some(g) = guid_update {
                    if g != [0u8; 16] {
                        entry.guid = g;
                    }
                }
                if !exe_name.is_empty() && entry.exe_name.is_empty() {
                    entry.exe_name = exe_name;
                }
                if let Some(px) = icon_pixels {
                    entry.icon_pixels = Some(px);
                    entry.icon_gen = ICON_GEN_SEQ.fetch_add(1, Ordering::Relaxed);
                }
            } else if dw_message == NIM_ADD || dw_message == NIM_MODIFY {
                let hidden = state_update
                    .map(|(st, mask)| (mask & NIS_HIDDEN) != 0 && (st & NIS_HIDDEN) != 0)
                    .unwrap_or(false);
                let final_pixels =
                    icon_pixels.or_else(|| extract_tray_icon_pixels(hicon, exe_path.as_deref()));
                let generation = if final_pixels.is_some() {
                    ICON_GEN_SEQ.fetch_add(1, Ordering::Relaxed)
                } else {
                    0
                };
                guard.push(TrayAppItem {
                    key,
                    target_hwnd_raw: target_hwnd.0 as isize,
                    u_id,
                    callback_msg: if (u_flags & NIF_MESSAGE) != 0 {
                        callback_msg
                    } else {
                        0
                    },
                    version: version_update.unwrap_or(0),
                    guid: guid_update.unwrap_or([0u8; 16]),
                    tooltip: tip_update.unwrap_or_default(),
                    exe_name,
                    hidden,
                    icon_pixels: final_pixels,
                    icon_gen: generation,
                });
            }
        }
    }
}

fn read_u32_le(buf: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

fn read_utf16_z(bytes: &[u8]) -> String {
    let mut u16s = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        let ch = u16::from_le_bytes([chunk[0], chunk[1]]);
        if ch == 0 {
            break;
        }
        u16s.push(ch);
    }
    String::from_utf16_lossy(&u16s).trim().to_string()
}

unsafe fn query_exe_path_for_hwnd(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 320];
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
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

unsafe fn extract_tray_icon_pixels(hicon: HICON, exe_path: Option<&str>) -> Option<Arc<Vec<u8>>> {
    unsafe {
        if !hicon.0.is_null() {
            if let Some(px) = rasterize_hicon_32(hicon) {
                return Some(px);
            }
        }
        let path = exe_path?;
        let mut wide: Vec<u16> = path.encode_utf16().collect();
        wide.push(0);
        let mut extracted: *mut c_void = std::ptr::null_mut();
        let mut icon_id: u32 = 0;
        let count =
            PrivateExtractIconsW(wide.as_ptr(), 0, 32, 32, &mut extracted, &mut icon_id, 1, 0);
        if count > 0 && !extracted.is_null() {
            let px = rasterize_hicon_32(HICON(extracted));
            let _ = DestroyIcon(extracted);
            return px;
        }
        None
    }
}

unsafe fn rasterize_hicon_32(hicon: HICON) -> Option<Arc<Vec<u8>>> {
    unsafe {
        let size = 32i32;
        let mem_dc = CreateCompatibleDC(Some(HDC::default()));
        if mem_dc.0.is_null() {
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits_ptr: *mut c_void = std::ptr::null_mut();
        let dib: HBITMAP =
            CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0).ok()?;
        if dib.0.is_null() || bits_ptr.is_null() {
            let _ = DeleteDC(mem_dc);
            return None;
        }

        let old = SelectObject(mem_dc, HGDIOBJ(dib.0));
        std::ptr::write_bytes(bits_ptr as *mut u8, 0, (size * size * 4) as usize);
        let drawn = DrawIconEx(mem_dc, 0, 0, hicon, size, size, 0, None, DI_NORMAL).is_ok();
        let _ = SelectObject(mem_dc, old);

        let mut pixels = Vec::new();
        if drawn {
            pixels.resize((size * size * 4) as usize, 0);
            std::ptr::copy_nonoverlapping(bits_ptr as *const u8, pixels.as_mut_ptr(), pixels.len());
        }

        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(mem_dc);

        if !drawn || pixels.is_empty() {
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
                if px[0] != 0 || px[1] != 0 || px[2] != 0 {
                    px[3] = 255;
                }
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

        Some(Arc::new(pixels))
    }
}
