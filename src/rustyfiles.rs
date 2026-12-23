use crate::config::PinnedAppEntry;
use std::ffi::OsStr;
use std::path::PathBuf;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

pub const PIN_ID: &str = "builtin:rustyfiles";
pub const PIN_TARGET: &str = "rustyfiles://open";

const INSTALL_PAGE: &str = "https://rustyfiles.com/#install";

pub fn pinned_app_entry() -> PinnedAppEntry {
    PinnedAppEntry {
        id: PIN_ID.to_string(),
        name: "RustyFiles".to_string(),
        target: PIN_TARGET.to_string(),
    }
}

pub fn start_menu_shortcut() -> Option<PathBuf> {
    crate::launcher::index_start_menu_apps()
        .into_iter()
        .find(|app| app.name.eq_ignore_ascii_case("RustyFiles"))
        .map(|app| app.shortcut_path)
}

pub fn launch() {
    let target = start_menu_shortcut()
        .map(|path| path.into_os_string())
        .unwrap_or_else(|| OsStr::new(INSTALL_PAGE).to_os_string());
    if !shell_open(&target) {
        unsafe {
            MessageBoxW(
                Some(HWND::default()),
                w!(
                    "RustyFiles could not be opened. Check its installation or visit rustyfiles.com."
                ),
                w!("VeloNotch"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

fn shell_open(target: &OsStr) -> bool {
    let target = HSTRING::from(target);
    let result = unsafe {
        ShellExecuteW(
            Some(HWND::default()),
            w!("open"),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    result.0 as usize > 32
}
