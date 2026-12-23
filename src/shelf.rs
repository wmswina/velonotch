use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

const CF_UNICODETEXT: u32 = 13;

#[link(name = "shell32")]
unsafe extern "system" {
    fn DragQueryFileW(
        hdrop: *mut core::ffi::c_void,
        i_file: u32,
        lpsz_file: *mut u16,
        cch: u32,
    ) -> u32;
    fn DragFinish(hdrop: *mut core::ffi::c_void);
}

static PENDING_CLIPS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
static PENDING_FILES: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();

pub fn enqueue_clipboard_text(text: String) {
    let clean = text.trim().replace('\r', "").replace('\n', " ");
    if clean.is_empty() {
        return;
    }
    let q = PENDING_CLIPS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = q.lock() {
        guard.push(clean);
    }
}

pub fn enqueue_dropped_files(hdrop_raw: isize) {
    if hdrop_raw == 0 {
        return;
    }
    let hdrop = hdrop_raw as *mut core::ffi::c_void;
    unsafe {
        let count = DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0);
        let q = PENDING_FILES.get_or_init(|| Mutex::new(Vec::new()));
        if let Ok(mut guard) = q.lock() {
            for i in 0..count.min(24) {
                let len = DragQueryFileW(hdrop, i, std::ptr::null_mut(), 0);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let copied = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32);
                    if copied > 0 {
                        let s = String::from_utf16_lossy(&buf[..copied as usize]);
                        guard.push(PathBuf::from(s));
                    }
                }
            }
        }
        DragFinish(hdrop);
    }
}

pub struct ShelfAndClipboard {
    staged_files: Vec<PathBuf>,
    clipboard_history: Vec<String>,
}

impl ShelfAndClipboard {
    pub fn new() -> Self {
        let mut s = Self {
            staged_files: Vec::with_capacity(16),
            clipboard_history: Vec::with_capacity(32),
        };
        if let Some(initial) = read_clipboard_text_preview() {
            let clean = initial.trim().replace('\r', "").replace('\n', " ");
            if !clean.is_empty() {
                s.push_clip(clean);
            }
        }
        s
    }

    pub fn drain_pending(&mut self) {
        if let Some(q) = PENDING_CLIPS.get() {
            if let Ok(mut guard) = q.lock() {
                for clip in guard.drain(..) {
                    self.push_clip(clip);
                }
            }
        }
        if let Some(q) = PENDING_FILES.get() {
            if let Ok(mut guard) = q.lock() {
                for path in guard.drain(..) {
                    self.push_file(path);
                }
            }
        }
    }

    pub fn push_file(&mut self, path: PathBuf) {
        if !self.staged_files.contains(&path) {
            self.staged_files.insert(0, path);
            self.staged_files.truncate(16);
        }
    }

    pub fn push_clip(&mut self, snippet: String) {
        if self.clipboard_history.first() != Some(&snippet) {
            self.clipboard_history.insert(0, snippet);
            self.clipboard_history.truncate(24);
        }
    }

    pub fn clear(&mut self) {
        self.staged_files.clear();
        self.clipboard_history.clear();
    }

    pub fn file_count(&self) -> usize {
        self.staged_files.len()
    }

    pub fn files(&self) -> &[PathBuf] {
        &self.staged_files
    }

    pub fn clips(&self) -> &[String] {
        &self.clipboard_history
    }

    pub fn open_file_at(&self, index: usize) {
        if let Some(path) = self.staged_files.get(index) {
            open_staged_file(path);
        }
    }

    pub fn copy_clip_at(&self, index: usize) {
        if let Some(text) = self.clipboard_history.get(index) {
            copy_text_to_clipboard(text);
        }
    }
}

pub fn open_staged_file(path: &Path) {
    let target = HSTRING::from(path.as_os_str());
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

pub fn copy_text_to_clipboard(text: &str) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(Some(HWND::default())).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                let _ = GlobalUnlock(hmem);
                let _ = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

/// Zero-polling clipboard reader triggered exclusively by WM_CLIPBOARDUPDATE.
pub fn read_clipboard_text_preview() -> Option<String> {
    unsafe {
        if OpenClipboard(Some(HWND::default())).is_err() {
            return None;
        }
        let handle: HANDLE = match GetClipboardData(CF_UNICODETEXT) {
            Ok(h) => h,
            Err(_) => {
                let _ = CloseClipboard();
                return None;
            }
        };
        let hglobal = HGLOBAL(handle.0);
        let ptr = GlobalLock(hglobal) as *const u16;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return None;
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 && len < 4096 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        let text = String::from_utf16_lossy(slice);
        let _ = GlobalUnlock(hglobal);
        let _ = CloseClipboard();
        Some(text)
    }
}
