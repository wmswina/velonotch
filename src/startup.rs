use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TASK_NAME: &str = "VeloNotch";

const HKEY_CURRENT_USER: isize = -2147483647i32 as isize;
const KEY_QUERY_VALUE: u32 = 0x0001;
const KEY_SET_VALUE: u32 = 0x0002;
const REG_SZ: u32 = 1;
const ERROR_SUCCESS: i32 = 0;
const ERROR_FILE_NOT_FOUND: i32 = 2;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegCreateKeyExW(
        h_key: isize,
        lp_sub_key: *const u16,
        reserved: u32,
        lp_class: *const u16,
        dw_options: u32,
        sam_desired: u32,
        lp_security_attributes: *const c_void,
        phk_result: *mut isize,
        lpdw_disposition: *mut u32,
    ) -> i32;
    fn RegOpenKeyExW(
        h_key: isize,
        lp_sub_key: *const u16,
        ul_options: u32,
        sam_desired: u32,
        phk_result: *mut isize,
    ) -> i32;
    fn RegSetValueExW(
        h_key: isize,
        lp_value_name: *const u16,
        reserved: u32,
        dw_type: u32,
        lp_data: *const u8,
        cb_data: u32,
    ) -> i32;
    fn RegDeleteValueW(h_key: isize, lp_value_name: *const u16) -> i32;
    fn RegQueryValueExW(
        h_key: isize,
        lp_value_name: *const u16,
        lp_reserved: *mut u32,
        lp_type: *mut u32,
        lp_data: *mut u8,
        lpcb_data: *mut u32,
    ) -> i32;
    fn RegCloseKey(h_key: isize) -> i32;
}

fn to_wide_z(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "VeloNotch";

/// Registers or unregisters VeloNotch to run elevated at logon using Windows Task Scheduler
/// (`/RL HIGHEST`, required for UAC-manifested elevated apps), cleaning up any legacy HKCU Run entry.
pub fn set_run_at_startup(enabled: bool) -> bool {
    if enabled {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        delete_hkcu_run_value();
        let tr = format!("\"{}\"", exe.to_string_lossy());
        let ok_task = Command::new("schtasks.exe")
            .args([
                "/Create",
                "/TN",
                TASK_NAME,
                "/TR",
                &tr,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/F",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if ok_task {
            return true;
        }
        set_hkcu_run_value(&tr)
    } else {
        let _ = Command::new("schtasks.exe")
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        delete_hkcu_run_value()
    }
}

/// Returns `true` if the elevated VeloNotch logon task (or fallback HKCU Run entry) is registered.
pub fn is_run_at_startup_enabled() -> bool {
    let task_exists = Command::new("schtasks.exe")
        .args(["/Query", "/TN", TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if task_exists {
        return true;
    }
    has_hkcu_run_value()
}

fn set_hkcu_run_value(cmd: &str) -> bool {
    let subkey = to_wide_z(RUN_SUBKEY);
    let val_name = to_wide_z(VALUE_NAME);
    let cmd_w = to_wide_z(cmd);
    unsafe {
        let mut hkey: isize = 0;
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        );
        if status != ERROR_SUCCESS {
            return false;
        }
        let byte_len = (cmd_w.len() * std::mem::size_of::<u16>()) as u32;
        let set_status = RegSetValueExW(
            hkey,
            val_name.as_ptr(),
            0,
            REG_SZ,
            cmd_w.as_ptr() as *const u8,
            byte_len,
        );
        let _ = RegCloseKey(hkey);
        set_status == ERROR_SUCCESS
    }
}

fn delete_hkcu_run_value() -> bool {
    let subkey = to_wide_z(RUN_SUBKEY);
    let val_name = to_wide_z(VALUE_NAME);
    unsafe {
        let mut hkey: isize = 0;
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if status == ERROR_FILE_NOT_FOUND {
            return true;
        }
        if status != ERROR_SUCCESS {
            return false;
        }
        let del_status = RegDeleteValueW(hkey, val_name.as_ptr());
        let _ = RegCloseKey(hkey);
        del_status == ERROR_SUCCESS || del_status == ERROR_FILE_NOT_FOUND
    }
}

fn has_hkcu_run_value() -> bool {
    let subkey = to_wide_z(RUN_SUBKEY);
    let val_name = to_wide_z(VALUE_NAME);
    unsafe {
        let mut hkey: isize = 0;
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        );
        if status != ERROR_SUCCESS {
            return false;
        }
        let mut reg_type: u32 = 0;
        let mut size: u32 = 0;
        let q = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            &mut reg_type,
            std::ptr::null_mut(),
            &mut size,
        );
        let _ = RegCloseKey(hkey);
        q == ERROR_SUCCESS && reg_type == REG_SZ && size > 0
    }
}
