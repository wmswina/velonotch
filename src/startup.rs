use std::fs;
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TASK_NAME: &str = "VeloNotch";

const HKEY_CURRENT_USER: isize = -2147483647i32 as isize;
const KEY_SET_VALUE: u32 = 0x0002;
const ERROR_SUCCESS: i32 = 0;
const ERROR_FILE_NOT_FOUND: i32 = 2;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(
        h_key: isize,
        lp_sub_key: *const u16,
        ul_options: u32,
        sam_desired: u32,
        phk_result: *mut isize,
    ) -> i32;
    fn RegDeleteValueW(h_key: isize, lp_value_name: *const u16) -> i32;
    fn RegCloseKey(h_key: isize) -> i32;
}

fn to_wide_z(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn current_user_sid_or_name() -> Option<String> {
    if let Ok(out) = Command::new("whoami.exe")
        .args(["/user", "/fo", "csv", "/nh"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() {
            let line = String::from_utf8_lossy(&out.stdout);
            if let Some(sid_raw) = line.trim().rsplit(',').next() {
                let sid = sid_raw.trim().trim_matches('"');
                if sid.starts_with("S-1-") {
                    return Some(sid.to_string());
                }
            }
        }
    }

    if let Ok(out) = Command::new("whoami.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() {
            let user = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !user.is_empty() {
                return Some(user);
            }
        }
    }

    let domain = std::env::var("USERDOMAIN").unwrap_or_default();
    let user = std::env::var("USERNAME").unwrap_or_default();
    if !user.is_empty() {
        if !domain.is_empty() {
            Some(format!("{domain}\\{user}"))
        } else {
            Some(user)
        }
    } else {
        None
    }
}

fn build_task_xml(user_id: &str, exe_path: &str, working_dir: &str) -> Vec<u8> {
    let uid = xml_escape(user_id);
    let cmd = xml_escape(exe_path);
    let wd_block = if working_dir.trim().is_empty() {
        String::new()
    } else {
        format!(
            "\r\n      <WorkingDirectory>{}</WorkingDirectory>",
            xml_escape(working_dir)
        )
    };
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n\
  <RegistrationInfo>\r\n\
    <Author>{uid}</Author>\r\n\
    <Description>Auto-start VeloNotch elevated at user logon.</Description>\r\n\
    <URI>\\{TASK_NAME}</URI>\r\n\
  </RegistrationInfo>\r\n\
  <Triggers>\r\n\
    <LogonTrigger>\r\n\
      <Enabled>true</Enabled>\r\n\
      <UserId>{uid}</UserId>\r\n\
      <Delay>PT3S</Delay>\r\n\
    </LogonTrigger>\r\n\
  </Triggers>\r\n\
  <Principals>\r\n\
    <Principal id=\"Author\">\r\n\
      <UserId>{uid}</UserId>\r\n\
      <LogonType>InteractiveToken</LogonType>\r\n\
      <RunLevel>HighestAvailable</RunLevel>\r\n\
    </Principal>\r\n\
  </Principals>\r\n\
  <Settings>\r\n\
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\r\n\
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\r\n\
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\r\n\
    <AllowHardTerminate>false</AllowHardTerminate>\r\n\
    <StartWhenAvailable>true</StartWhenAvailable>\r\n\
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>\r\n\
    <IdleSettings>\r\n\
      <StopOnIdleEnd>false</StopOnIdleEnd>\r\n\
      <RestartOnIdle>false</RestartOnIdle>\r\n\
    </IdleSettings>\r\n\
    <AllowStartOnDemand>true</AllowStartOnDemand>\r\n\
    <Enabled>true</Enabled>\r\n\
    <Hidden>false</Hidden>\r\n\
    <RunOnlyIfIdle>false</RunOnlyIfIdle>\r\n\
    <WakeToRun>false</WakeToRun>\r\n\
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>\r\n\
    <Priority>5</Priority>\r\n\
  </Settings>\r\n\
  <Actions Context=\"Author\">\r\n\
    <Exec>\r\n\
      <Command>\"{cmd}\"</Command>{wd_block}\r\n\
    </Exec>\r\n\
  </Actions>\r\n\
</Task>\r\n"
    );

    let mut bytes = Vec::with_capacity(2 + xml.len() * 2);
    bytes.push(0xFF);
    bytes.push(0xFE);
    for unit in xml.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "VeloNotch";

/// Registers or unregisters VeloNotch to run elevated at logon using Windows Task Scheduler 1.2 XML
/// (`HighestAvailable`, `InteractiveToken`, battery-safe, unlimited execution time, 3s logon delay),
/// cleaning up any legacy HKCU Run entry (which Windows ignores for `requireAdministrator` binaries).
pub fn set_run_at_startup(enabled: bool) -> bool {
    if enabled {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        delete_hkcu_run_value();
        let exe_str = exe.to_string_lossy().into_owned();
        let working_dir = exe
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        if let Some(user_id) = current_user_sid_or_name() {
            let xml_bytes = build_task_xml(&user_id, &exe_str, &working_dir);
            let xml_path = std::env::temp_dir().join("velonotch_startup_task.xml");
            if fs::write(&xml_path, &xml_bytes).is_ok() {
                let xml_arg = xml_path.to_string_lossy().into_owned();
                let ok_xml = Command::new("schtasks.exe")
                    .args(["/Create", "/TN", TASK_NAME, "/XML", &xml_arg, "/F"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false);
                let _ = fs::remove_file(&xml_path);
                if ok_xml {
                    return true;
                }
            }
        }

        let tr = format!("\"{exe_str}\"");
        Command::new("schtasks.exe")
            .args([
                "/Create", "/TN", TASK_NAME, "/TR", &tr, "/SC", "ONLOGON", "/RL", "HIGHEST", "/F",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    } else {
        let ok_del = Command::new("schtasks.exe")
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        let ok_reg = delete_hkcu_run_value();
        ok_del || ok_reg
    }
}

/// Returns `true` if the elevated VeloNotch logon task is registered in Task Scheduler.
pub fn is_run_at_startup_enabled() -> bool {
    Command::new("schtasks.exe")
        .args(["/Query", "/TN", TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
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
