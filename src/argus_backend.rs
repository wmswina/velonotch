use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::fs;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use windows::Win32::Foundation::{FILETIME, HMODULE, HWND};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{PCWSTR, s, w};

// ============================================================================
// Process Engine: Priority, Eco Mode, Handles, Leak Detection, Tree & Apps
// ============================================================================

const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
const INVALID_HANDLE_VALUE: *mut c_void = (-1isize) as *mut c_void;
const PROCESS_TERMINATE: u32 = 0x0001;
const PROCESS_VM_READ: u32 = 0x0010;
const PROCESS_SET_INFORMATION: u32 = 0x0200;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

const IDLE_PRIORITY_CLASS: u32 = 0x0000_0040;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
const NORMAL_PRIORITY_CLASS: u32 = 0x0000_0020;
const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
const HIGH_PRIORITY_CLASS: u32 = 0x0000_0080;
const REALTIME_PRIORITY_CLASS: u32 = 0x0000_0100;

const PROCESS_POWER_THROTTLING_CURRENT_VERSION: u32 = 1;
const PROCESS_POWER_THROTTLING_EXECUTION_SPEED: u32 = 0x1;
const PROCESS_INFORMATION_POWER_THROTTLING: u32 = 4;

#[repr(C)]
struct ProcessPowerThrottlingState {
    version: u32,
    control_mask: u32,
    state_mask: u32,
}

#[repr(C)]
struct ProcessEntry32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCounters {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
}

#[repr(C)]
#[derive(Default)]
struct LocalTimeWin32 {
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
    fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> *mut c_void;
    fn Process32FirstW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
    fn OpenProcess(
        dw_desired_access: u32,
        b_inherit_handle: i32,
        dw_process_id: u32,
    ) -> *mut c_void;
    fn QueryFullProcessImageNameW(
        h_process: *mut c_void,
        dw_flags: u32,
        lp_exe_name: *mut u16,
        lpdw_size: *mut u32,
    ) -> i32;
    fn GetProcessTimes(
        h_process: *mut c_void,
        lp_creation_time: *mut FILETIME,
        lp_exit_time: *mut FILETIME,
        lp_kernel_time: *mut FILETIME,
        lp_user_time: *mut FILETIME,
    ) -> i32;
    fn K32GetProcessMemoryInfo(
        process: *mut c_void,
        ppsmem_counters: *mut ProcessMemoryCounters,
        cb: u32,
    ) -> i32;
    fn GetProcessHandleCount(h_process: *mut c_void, pdw_handle_count: *mut u32) -> i32;
    fn GetPriorityClass(h_process: *mut c_void) -> u32;
    fn SetPriorityClass(h_process: *mut c_void, dw_priority_class: u32) -> i32;
    fn SetProcessInformation(
        h_process: *mut c_void,
        process_information_class: u32,
        process_information: *const c_void,
        process_information_size: u32,
    ) -> i32;
    fn TerminateProcess(h_process: *mut c_void, u_exit_code: u32) -> i32;
    fn CloseHandle(h_object: *mut c_void) -> i32;
    fn GetLocalTime(lp_system_time: *mut LocalTimeWin32);
    fn FreeLibrary(h_lib_module: *mut c_void) -> i32;
    fn GetLogicalDriveStringsW(n_buffer_length: u32, lp_buffer: *mut u16) -> u32;
    fn GetDriveTypeW(lp_root_path_name: *const u16) -> u32;
    fn GetDiskFreeSpaceExW(
        lp_directory_name: *const u16,
        lp_free_bytes_available_to_caller: *mut u64,
        lp_total_number_of_bytes: *mut u64,
        lp_total_number_of_free_bytes: *mut u64,
    ) -> i32;
    fn GetVolumeInformationW(
        lp_root_path_name: *const u16,
        lp_volume_name_buffer: *mut u16,
        n_volume_name_size: u32,
        lp_volume_serial_number: *mut u32,
        lp_maximum_component_length: *mut u32,
        lp_file_system_flags: *mut u32,
        lp_file_system_name_buffer: *mut u16,
        n_file_system_name_size: u32,
    ) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessPriority {
    Idle,
    BelowNormal,
    Normal,
    AboveNormal,
    High,
    Realtime,
    Unknown,
}

impl ProcessPriority {
    pub fn from_class(raw: u32) -> Self {
        match raw {
            IDLE_PRIORITY_CLASS => Self::Idle,
            BELOW_NORMAL_PRIORITY_CLASS => Self::BelowNormal,
            NORMAL_PRIORITY_CLASS => Self::Normal,
            ABOVE_NORMAL_PRIORITY_CLASS => Self::AboveNormal,
            HIGH_PRIORITY_CLASS => Self::High,
            REALTIME_PRIORITY_CLASS => Self::Realtime,
            _ => Self::Unknown,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::BelowNormal => "Below",
            Self::Normal => "Normal",
            Self::AboveNormal => "Above",
            Self::High => "High",
            Self::Realtime => "Realtime",
            Self::Unknown => "-",
        }
    }

    pub fn next_cycle(&self) -> Self {
        match self {
            Self::Normal => Self::AboveNormal,
            Self::AboveNormal => Self::High,
            Self::High => Self::BelowNormal,
            Self::BelowNormal => Self::Idle,
            Self::Idle | Self::Realtime | Self::Unknown => Self::Normal,
        }
    }

    pub fn win32_class(&self) -> u32 {
        match self {
            Self::Idle => IDLE_PRIORITY_CLASS,
            Self::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
            Self::Normal | Self::Unknown => NORMAL_PRIORITY_CLASS,
            Self::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
            Self::High => HIGH_PRIORITY_CLASS,
            Self::Realtime => REALTIME_PRIORITY_CLASS,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProcessEntry {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub exe_path: String,
    pub cpu_pct: f32,
    pub ram_mb: f32,
    pub threads: u32,
    pub handles: u32,
    pub priority: ProcessPriority,
    pub eco_mode: bool,
    pub leak_suspect: bool,
    pub depth: usize,
}

#[derive(Debug, Clone)]
pub struct AppGroupRow {
    pub key: String,
    pub name: String,
    pub primary_pid: u32,
    pub pids: Vec<u32>,
    pub exe_path: String,
    pub total_cpu: f32,
    pub total_ram_mb: f32,
    pub total_threads: u32,
    pub total_handles: u32,
    pub process_count: usize,
    pub has_leak: bool,
}

#[inline]
fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

pub fn current_hhmmss() -> String {
    let mut st = LocalTimeWin32::default();
    unsafe { GetLocalTime(&mut st) };
    format!("{:02}:{:02}:{:02}", st.hour, st.minute, st.second)
}

pub fn terminate_pid(pid: u32) -> bool {
    unsafe {
        let hproc = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if hproc.is_null() {
            return false;
        }
        let ok = TerminateProcess(hproc, 1) != 0;
        CloseHandle(hproc);
        ok
    }
}

pub fn kill_process_tree(root_pid: u32, procs: &[ProcessEntry]) -> usize {
    let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();
    for p in procs {
        children_map.entry(p.ppid).or_default().push(p.pid);
    }
    let mut stack = vec![root_pid];
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    while let Some(pid) = stack.pop() {
        if !seen.insert(pid) {
            continue;
        }
        order.push(pid);
        if let Some(kids) = children_map.get(&pid) {
            for &kid in kids {
                stack.push(kid);
            }
        }
    }
    let mut killed = 0usize;
    for &pid in order.iter().rev() {
        if terminate_pid(pid) {
            killed += 1;
        }
    }
    killed
}

pub fn set_process_priority(pid: u32, prio: ProcessPriority) -> bool {
    unsafe {
        let hproc = OpenProcess(
            PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        );
        if hproc.is_null() {
            return false;
        }
        let ok = SetPriorityClass(hproc, prio.win32_class()) != 0;
        CloseHandle(hproc);
        ok
    }
}

pub fn set_process_eco_mode(pid: u32, enable: bool) -> bool {
    unsafe {
        let hproc = OpenProcess(
            PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        );
        if hproc.is_null() {
            return false;
        }
        let state = ProcessPowerThrottlingState {
            version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            control_mask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            state_mask: if enable {
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            } else {
                0
            },
        };
        let ok = SetProcessInformation(
            hproc,
            PROCESS_INFORMATION_POWER_THROTTLING,
            (&state as *const ProcessPowerThrottlingState).cast(),
            std::mem::size_of::<ProcessPowerThrottlingState>() as u32,
        ) != 0;
        if enable {
            let _ = SetPriorityClass(hproc, IDLE_PRIORITY_CLASS);
        } else {
            let _ = SetPriorityClass(hproc, NORMAL_PRIORITY_CLASS);
        }
        CloseHandle(hproc);
        ok
    }
}

pub fn build_process_tree(procs: &[ProcessEntry]) -> Vec<ProcessEntry> {
    let mut by_pid: HashMap<u32, ProcessEntry> = procs.iter().map(|p| (p.pid, p.clone())).collect();
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut roots: Vec<u32> = Vec::new();

    for p in procs {
        if p.ppid != p.pid && by_pid.contains_key(&p.ppid) {
            children.entry(p.ppid).or_default().push(p.pid);
        } else {
            roots.push(p.pid);
        }
    }

    let sort_pids = |list: &mut Vec<u32>, map: &HashMap<u32, ProcessEntry>| {
        list.sort_by(|a, b| {
            let pa = &map[a];
            let pb = &map[b];
            pb.cpu_pct
                .partial_cmp(&pa.cpu_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    pb.ram_mb
                        .partial_cmp(&pa.ram_mb)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| pa.pid.cmp(&pb.pid))
        });
    };

    sort_pids(&mut roots, &by_pid);
    for kid_list in children.values_mut() {
        sort_pids(kid_list, &by_pid);
    }

    fn dfs(
        pid: u32,
        depth: usize,
        by_pid: &mut HashMap<u32, ProcessEntry>,
        children: &HashMap<u32, Vec<u32>>,
        visited: &mut HashSet<u32>,
        out: &mut Vec<ProcessEntry>,
    ) {
        if !visited.insert(pid) {
            return;
        }
        if let Some(mut entry) = by_pid.remove(&pid) {
            entry.depth = depth;
            out.push(entry);
        }
        if let Some(kids) = children.get(&pid) {
            for &k in kids {
                dfs(k, depth + 1, by_pid, children, visited, out);
            }
        }
    }

    let mut out = Vec::with_capacity(procs.len());
    let mut visited = HashSet::with_capacity(procs.len());
    for root in roots {
        dfs(root, 0, &mut by_pid, &children, &mut visited, &mut out);
    }
    out
}

pub fn build_app_groups(procs: &[ProcessEntry]) -> Vec<AppGroupRow> {
    let mut map: HashMap<String, AppGroupRow> = HashMap::new();
    for p in procs {
        let key = if !p.exe_path.is_empty() {
            p.exe_path.to_ascii_lowercase()
        } else {
            p.name.to_ascii_lowercase()
        };
        let display = p.name.strip_suffix(".exe").unwrap_or(&p.name).to_string();
        let entry = map.entry(key.clone()).or_insert_with(|| AppGroupRow {
            key,
            name: display,
            primary_pid: p.pid,
            pids: Vec::new(),
            exe_path: p.exe_path.clone(),
            total_cpu: 0.0,
            total_ram_mb: 0.0,
            total_threads: 0,
            total_handles: 0,
            process_count: 0,
            has_leak: false,
        });
        entry.pids.push(p.pid);
        entry.total_cpu += p.cpu_pct;
        entry.total_ram_mb += p.ram_mb;
        entry.total_threads += p.threads;
        entry.total_handles += p.handles;
        entry.process_count += 1;
        entry.has_leak |= p.leak_suspect;
        if entry.exe_path.is_empty() && !p.exe_path.is_empty() {
            entry.exe_path = p.exe_path.clone();
        }
    }
    let mut groups: Vec<AppGroupRow> = map.into_values().collect();
    groups.sort_by(|a, b| {
        b.total_ram_mb
            .partial_cmp(&a.total_ram_mb)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                b.total_cpu
                    .partial_cmp(&a.total_cpu)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });
    groups
}

// ============================================================================
// Per-Core CPU (ntdll.dll), GPU% (PDH), Logical Drives, History Snapshot
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SystemProcessorPerformanceInformation {
    idle_time: i64,
    kernel_time: i64,
    user_time: i64,
    dpc_time: i64,
    interrupt_time: i64,
    interrupt_count: u32,
}

type FnNtQuerySystemInformation = unsafe extern "system" fn(
    system_information_class: u32,
    system_information: *mut c_void,
    system_information_length: u32,
    return_length: *mut u32,
) -> i32;

const SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION_CLASS: u32 = 8;

type PdhHQuery = *mut c_void;
type PdhHCounter = *mut c_void;
const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_MORE_DATA: u32 = 0x8000_07D2;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PdhFmtCounterValue {
    c_status: u32,
    _pad: u32,
    double_value: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValueItemW {
    sz_name: *mut u16,
    fmt_value: PdhFmtCounterValue,
}

#[link(name = "pdh")]
unsafe extern "system" {
    fn PdhOpenQueryW(
        sz_data_source: *const u16,
        dw_user_data: usize,
        ph_query: *mut PdhHQuery,
    ) -> u32;
    fn PdhAddEnglishCounterW(
        h_query: PdhHQuery,
        sz_full_counter_path: *const u16,
        dw_user_data: usize,
        ph_counter: *mut PdhHCounter,
    ) -> u32;
    fn PdhCollectQueryData(h_query: PdhHQuery) -> u32;
    fn PdhGetFormattedCounterArrayW(
        h_counter: PdhHCounter,
        dw_format: u32,
        lpdw_buffer_size: *mut u32,
        lpdw_item_count: *mut u32,
        item_buffer: *mut PdhFmtCounterValueItemW,
    ) -> u32;
    fn PdhCloseQuery(h_query: PdhHQuery) -> u32;
}

#[derive(Debug, Clone)]
pub struct DriveInfo {
    pub letter: String,
    pub label: String,
    pub total_gb: f32,
    pub used_gb: f32,
    pub used_pct: f32,
}

#[derive(Debug, Clone)]
pub struct HistorySnapshot {
    pub timestamp: String,
    pub cpu_pct: f32,
    pub ram_pct: f32,
    pub gpu_pct: f32,
    pub disk_read_mbs: f32,
    pub disk_write_mbs: f32,
    pub net_down_mbps: f32,
    pub net_up_mbps: f32,
    pub core_loads: Vec<f32>,
    pub top_consumers: Vec<(u32, String, f32, f32)>,
}

pub fn sample_drives() -> Vec<DriveInfo> {
    let mut out = Vec::new();
    unsafe {
        let mut buf = [0u16; 256];
        let len = GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr());
        if len == 0 {
            return out;
        }
        let slice = &buf[..(len as usize).min(buf.len())];
        for root in slice.split(|&c| c == 0) {
            if root.is_empty() {
                continue;
            }
            let mut root_z = root.to_vec();
            root_z.push(0);
            let dtype = GetDriveTypeW(root_z.as_ptr());
            if dtype != 2 && dtype != 3 {
                continue;
            }
            let mut free_avail = 0u64;
            let mut total_bytes = 0u64;
            let mut free_bytes = 0u64;
            if GetDiskFreeSpaceExW(
                root_z.as_ptr(),
                &mut free_avail,
                &mut total_bytes,
                &mut free_bytes,
            ) == 0
                || total_bytes == 0
            {
                continue;
            }
            let mut vol_name = [0u16; 64];
            let mut fs_name = [0u16; 32];
            let ok_vol = GetVolumeInformationW(
                root_z.as_ptr(),
                vol_name.as_mut_ptr(),
                vol_name.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                fs_name.as_mut_ptr(),
                fs_name.len() as u32,
            );
            let label = if ok_vol != 0 {
                let end = vol_name.iter().position(|&c| c == 0).unwrap_or(0);
                let s = String::from_utf16_lossy(&vol_name[..end]);
                if s.is_empty() {
                    "Local Disk".to_string()
                } else {
                    s
                }
            } else {
                "Local Disk".to_string()
            };
            let letter = String::from_utf16_lossy(root)
                .trim_end_matches('\\')
                .to_string();
            let gb = 1024.0 * 1024.0 * 1024.0;
            let total_gb = total_bytes as f32 / gb;
            let free_gb = free_bytes as f32 / gb;
            let used_gb = (total_gb - free_gb).max(0.0);
            let used_pct = ((used_gb / total_gb) * 100.0).clamp(0.0, 100.0);
            out.push(DriveInfo {
                letter,
                label,
                total_gb,
                used_gb,
                used_pct,
            });
        }
    }
    out
}

pub struct ArgusSampler {
    ntdll: Option<HMODULE>,
    nt_query_sys_info: Option<FnNtQuerySystemInformation>,
    prev_cores: Vec<SystemProcessorPerformanceInformation>,
    gpu_query: PdhHQuery,
    gpu_counter: PdhHCounter,
    prev_proc_times: HashMap<u32, u64>,
    ram_history: HashMap<u32, VecDeque<f32>>,
    pub eco_pids: HashSet<u32>,
}

impl ArgusSampler {
    pub fn new() -> Self {
        let mut ntdll = None;
        let mut nt_query_sys_info = None;
        let mut gpu_query: PdhHQuery = std::ptr::null_mut();
        let mut gpu_counter: PdhHCounter = std::ptr::null_mut();

        unsafe {
            if let Ok(hmod) = LoadLibraryW(w!("ntdll.dll")) {
                ntdll = Some(hmod);
                if let Some(p) = GetProcAddress(hmod, s!("NtQuerySystemInformation")) {
                    nt_query_sys_info =
                        Some(std::mem::transmute::<_, FnNtQuerySystemInformation>(p));
                }
            }
            if PdhOpenQueryW(std::ptr::null(), 0, &mut gpu_query) == 0 {
                let path: Vec<u16> = "\\GPU Engine(*)\\Utilization Percentage"
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                if PdhAddEnglishCounterW(gpu_query, path.as_ptr(), 0, &mut gpu_counter) == 0 {
                    let _ = PdhCollectQueryData(gpu_query);
                } else {
                    let _ = PdhCloseQuery(gpu_query);
                    gpu_query = std::ptr::null_mut();
                    gpu_counter = std::ptr::null_mut();
                }
            }
        }

        Self {
            ntdll,
            nt_query_sys_info,
            prev_cores: Vec::new(),
            gpu_query,
            gpu_counter,
            prev_proc_times: HashMap::new(),
            ram_history: HashMap::new(),
            eco_pids: HashSet::new(),
        }
    }

    pub fn sample_per_core_cpu(&mut self, expected_cores: u32) -> Vec<f32> {
        let Some(nt_fn) = self.nt_query_sys_info else {
            return Vec::new();
        };
        let count = expected_cores.max(1).min(256) as usize;
        let mut buf = vec![SystemProcessorPerformanceInformation::default(); count];
        let mut ret_len = 0u32;
        let bytes =
            (buf.len() * std::mem::size_of::<SystemProcessorPerformanceInformation>()) as u32;
        let status = unsafe {
            nt_fn(
                SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION_CLASS,
                buf.as_mut_ptr().cast(),
                bytes,
                &mut ret_len,
            )
        };
        if status != 0 || ret_len == 0 {
            return Vec::new();
        }
        let actual = (ret_len as usize
            / std::mem::size_of::<SystemProcessorPerformanceInformation>())
        .min(buf.len());
        let cur = &buf[..actual];

        let mut loads = vec![0.0f32; actual];
        if self.prev_cores.len() == actual {
            for i in 0..actual {
                let dk = cur[i]
                    .kernel_time
                    .saturating_sub(self.prev_cores[i].kernel_time);
                let du = cur[i]
                    .user_time
                    .saturating_sub(self.prev_cores[i].user_time);
                let di = cur[i]
                    .idle_time
                    .saturating_sub(self.prev_cores[i].idle_time);
                let total = (dk + du).max(1);
                let busy = (total - di).max(0);
                loads[i] = ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32;
            }
        }
        self.prev_cores = cur.to_vec();
        loads
    }

    pub fn sample_gpu_pct(&self) -> f32 {
        if self.gpu_query.is_null() || self.gpu_counter.is_null() {
            return 0.0;
        }
        unsafe {
            if PdhCollectQueryData(self.gpu_query) != 0 {
                return 0.0;
            }
            let mut buf_size = 0u32;
            let mut item_count = 0u32;
            let st = PdhGetFormattedCounterArrayW(
                self.gpu_counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                std::ptr::null_mut(),
            );
            if st != PDH_MORE_DATA || buf_size == 0 {
                return 0.0;
            }
            let stride = std::mem::size_of::<PdhFmtCounterValueItemW>();
            let alloc_items = (buf_size as usize)
                .div_ceil(stride)
                .max(item_count as usize + 1);
            let mut items = vec![
                PdhFmtCounterValueItemW {
                    sz_name: std::ptr::null_mut(),
                    fmt_value: PdhFmtCounterValue::default(),
                };
                alloc_items
            ];
            let mut exact_buf = (items.len() * stride) as u32;
            if PdhGetFormattedCounterArrayW(
                self.gpu_counter,
                PDH_FMT_DOUBLE,
                &mut exact_buf,
                &mut item_count,
                items.as_mut_ptr(),
            ) != 0
            {
                return 0.0;
            }
            let mut sum = 0.0f64;
            for item in items.iter().take(item_count as usize) {
                if item.fmt_value.c_status == 0 && item.fmt_value.double_value.is_finite() {
                    sum += item.fmt_value.double_value.max(0.0);
                }
            }
            sum.clamp(0.0, 100.0) as f32
        }
    }

    pub fn collect_processes(&mut self, elapsed_secs: f64, cpu_cores: u32) -> Vec<ProcessEntry> {
        let mut list = Vec::with_capacity(224);
        let mut next_times = HashMap::with_capacity(224);
        let mut alive_pids = HashSet::with_capacity(224);

        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap == INVALID_HANDLE_VALUE {
                return list;
            }

            let mut entry = ProcessEntry32W {
                dw_size: std::mem::size_of::<ProcessEntry32W>() as u32,
                cnt_usage: 0,
                th32_process_id: 0,
                th32_default_heap_id: 0,
                th32_module_id: 0,
                cnt_threads: 0,
                th32_parent_process_id: 0,
                pc_pri_class_base: 0,
                dw_flags: 0,
                sz_exe_file: [0u16; 260],
            };

            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let pid = entry.th32_process_id;
                    if pid != 0 {
                        alive_pids.insert(pid);
                        let end = entry
                            .sz_exe_file
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(260);
                        let name = String::from_utf16_lossy(&entry.sz_exe_file[..end]);
                        let mut exe_path = String::new();
                        let mut ram_mb = 0.0f32;
                        let mut cpu_pct = 0.0f32;
                        let mut handles = 0u32;
                        let mut priority = ProcessPriority::Unknown;

                        let mut hproc = OpenProcess(
                            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
                            0,
                            pid,
                        );
                        if hproc.is_null() {
                            hproc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                        }
                        if !hproc.is_null() {
                            let mut path_buf = vec![0u16; 512];
                            let mut path_len = path_buf.len() as u32;
                            if QueryFullProcessImageNameW(
                                hproc,
                                0,
                                path_buf.as_mut_ptr(),
                                &mut path_len,
                            ) != 0
                                && path_len > 0
                            {
                                exe_path = String::from_utf16_lossy(&path_buf[..path_len as usize]);
                            }

                            let mut mem = ProcessMemoryCounters {
                                cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
                                ..Default::default()
                            };
                            if K32GetProcessMemoryInfo(hproc, &mut mem, mem.cb) != 0 {
                                ram_mb = mem.working_set_size as f32 / (1024.0 * 1024.0);
                            }

                            let _ = GetProcessHandleCount(hproc, &mut handles);
                            let pclass = GetPriorityClass(hproc);
                            priority = ProcessPriority::from_class(pclass);

                            let (mut ct, mut et, mut kt, mut ut) = (
                                FILETIME::default(),
                                FILETIME::default(),
                                FILETIME::default(),
                                FILETIME::default(),
                            );
                            if GetProcessTimes(hproc, &mut ct, &mut et, &mut kt, &mut ut) != 0 {
                                let total_100ns = ft_to_u64(kt) + ft_to_u64(ut);
                                next_times.insert(pid, total_100ns);
                                if let Some(&prev) = self.prev_proc_times.get(&pid) {
                                    let delta_secs = total_100ns.saturating_sub(prev) as f64 * 1e-7;
                                    let denom = elapsed_secs * (cpu_cores.max(1) as f64);
                                    cpu_pct =
                                        ((delta_secs / denom) * 100.0).clamp(0.0, 100.0) as f32;
                                }
                            }
                            CloseHandle(hproc);
                        }

                        // Leak suspicion: track recent working-set samples per PID
                        let hist = self
                            .ram_history
                            .entry(pid)
                            .or_insert_with(|| VecDeque::with_capacity(12));
                        if hist.len() >= 10 {
                            hist.pop_front();
                        }
                        hist.push_back(ram_mb);
                        let mut leak_suspect = false;
                        if hist.len() >= 6 && ram_mb > 40.0 {
                            let first = *hist.front().unwrap_or(&ram_mb);
                            let net_growth = ram_mb - first;
                            let mut climbs = 0usize;
                            for w in hist.make_contiguous().windows(2) {
                                if w[1] > w[0] + 0.1 {
                                    climbs += 1;
                                }
                            }
                            if net_growth >= 15.0 || climbs >= 6 {
                                leak_suspect = true;
                            }
                        }

                        let eco_mode =
                            self.eco_pids.contains(&pid) && priority == ProcessPriority::Idle;
                        list.push(ProcessEntry {
                            pid,
                            ppid: entry.th32_parent_process_id,
                            name,
                            exe_path,
                            cpu_pct,
                            ram_mb,
                            threads: entry.cnt_threads,
                            handles,
                            priority,
                            eco_mode,
                            leak_suspect,
                            depth: 0,
                        });
                    }
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }

        self.prev_proc_times = next_times;
        self.ram_history.retain(|pid, _| alive_pids.contains(pid));
        self.eco_pids.retain(|pid| alive_pids.contains(pid));
        list
    }
}

impl Drop for ArgusSampler {
    fn drop(&mut self) {
        unsafe {
            if !self.gpu_query.is_null() {
                let _ = PdhCloseQuery(self.gpu_query);
            }
            if let Some(hmod) = self.ntdll {
                let _ = FreeLibrary(hmod.0);
            }
        }
    }
}

// ============================================================================
// Network Connections (iphlpapi.dll dynamic load)
// ============================================================================

#[derive(Debug, Clone)]
pub struct NetConnEntry {
    pub proto: &'static str,
    pub local_addr: String,
    pub local_port: u16,
    pub remote_addr: String,
    pub remote_port: u16,
    pub state: &'static str,
    pub state_rank: u8,
    pub pid: u32,
    pub proc_name: String,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MibTcpRowOwnerPid {
    dw_state: u32,
    dw_local_addr: u32,
    dw_local_port: u32,
    dw_remote_addr: u32,
    dw_remote_port: u32,
    dw_owning_pid: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MibUdpRowOwnerPid {
    dw_local_addr: u32,
    dw_local_port: u32,
    dw_owning_pid: u32,
}

type FnGetExtendedTcpTable = unsafe extern "system" fn(
    p_tcp_table: *mut c_void,
    pdw_size: *mut u32,
    b_order: i32,
    ul_af: u32,
    table_class: u32,
    reserved: u32,
) -> u32;

type FnGetExtendedUdpTable = unsafe extern "system" fn(
    p_udp_table: *mut c_void,
    pdw_size: *mut u32,
    b_order: i32,
    ul_af: u32,
    table_class: u32,
    reserved: u32,
) -> u32;

fn tcp_state_info(code: u32) -> (&'static str, u8) {
    match code {
        1 => ("CLOSED", 9),
        2 => ("LISTEN", 2),
        3 => ("SYN_SENT", 1),
        4 => ("SYN_RCVD", 1),
        5 => ("ESTABLISHED", 0),
        6 => ("FIN_WAIT1", 4),
        7 => ("FIN_WAIT2", 4),
        8 => ("CLOSE_WAIT", 3),
        9 => ("CLOSING", 5),
        10 => ("LAST_ACK", 5),
        11 => ("TIME_WAIT", 6),
        12 => ("DELETE_TCB", 8),
        _ => ("UNKNOWN", 10),
    }
}

#[inline]
fn fmt_ipv4(raw: u32) -> String {
    Ipv4Addr::from(raw.to_ne_bytes()).to_string()
}

#[inline]
fn decode_port(raw: u32) -> u16 {
    u16::from_be((raw & 0xFFFF) as u16)
}

pub fn sample_network_connections(pid_names: &HashMap<u32, String>) -> Vec<NetConnEntry> {
    let mut out = Vec::with_capacity(128);
    unsafe {
        let Ok(iphlp) = LoadLibraryW(w!("iphlpapi.dll")) else {
            return out;
        };

        // 1. TCP Table (AF_INET = 2, TCP_TABLE_OWNER_PID_ALL = 5)
        if let Some(p_tcp) = GetProcAddress(iphlp, s!("GetExtendedTcpTable")) {
            let get_tcp: FnGetExtendedTcpTable = std::mem::transmute(p_tcp);
            let mut size = 0u32;
            let _ = get_tcp(std::ptr::null_mut(), &mut size, 1, 2, 5, 0);
            if size > 4 {
                let mut buf = vec![0u8; size as usize + 64];
                let mut exact = buf.len() as u32;
                if get_tcp(buf.as_mut_ptr().cast(), &mut exact, 1, 2, 5, 0) == 0 {
                    let count = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
                    let row_size = std::mem::size_of::<MibTcpRowOwnerPid>();
                    let max_rows = (buf.len().saturating_sub(4)) / row_size;
                    let ptr = buf.as_ptr().add(4) as *const MibTcpRowOwnerPid;
                    for i in 0..count.min(max_rows) {
                        let r = ptr.add(i).read_unaligned();
                        let (state, state_rank) = tcp_state_info(r.dw_state);
                        if state == "CLOSED" {
                            continue;
                        }
                        let proc_name =
                            pid_names.get(&r.dw_owning_pid).cloned().unwrap_or_else(|| {
                                if r.dw_owning_pid == 0 {
                                    "System Idle".to_string()
                                } else {
                                    format!("PID {}", r.dw_owning_pid)
                                }
                            });
                        out.push(NetConnEntry {
                            proto: "TCP",
                            local_addr: fmt_ipv4(r.dw_local_addr),
                            local_port: decode_port(r.dw_local_port),
                            remote_addr: if state == "LISTEN" {
                                "*".to_string()
                            } else {
                                fmt_ipv4(r.dw_remote_addr)
                            },
                            remote_port: if state == "LISTEN" {
                                0
                            } else {
                                decode_port(r.dw_remote_port)
                            },
                            state,
                            state_rank,
                            pid: r.dw_owning_pid,
                            proc_name,
                        });
                    }
                }
            }
        }

        // 2. UDP Table (AF_INET = 2, UDP_TABLE_OWNER_PID = 1)
        if let Some(p_udp) = GetProcAddress(iphlp, s!("GetExtendedUdpTable")) {
            let get_udp: FnGetExtendedUdpTable = std::mem::transmute(p_udp);
            let mut size = 0u32;
            let _ = get_udp(std::ptr::null_mut(), &mut size, 1, 2, 1, 0);
            if size > 4 {
                let mut buf = vec![0u8; size as usize + 64];
                let mut exact = buf.len() as u32;
                if get_udp(buf.as_mut_ptr().cast(), &mut exact, 1, 2, 1, 0) == 0 {
                    let count = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
                    let row_size = std::mem::size_of::<MibUdpRowOwnerPid>();
                    let max_rows = (buf.len().saturating_sub(4)) / row_size;
                    let ptr = buf.as_ptr().add(4) as *const MibUdpRowOwnerPid;
                    for i in 0..count.min(max_rows) {
                        let r = ptr.add(i).read_unaligned();
                        let proc_name = pid_names
                            .get(&r.dw_owning_pid)
                            .cloned()
                            .unwrap_or_else(|| format!("PID {}", r.dw_owning_pid));
                        out.push(NetConnEntry {
                            proto: "UDP",
                            local_addr: fmt_ipv4(r.dw_local_addr),
                            local_port: decode_port(r.dw_local_port),
                            remote_addr: "*".to_string(),
                            remote_port: 0,
                            state: "BOUND",
                            state_rank: 7,
                            pid: r.dw_owning_pid,
                            proc_name,
                        });
                    }
                }
            }
        }

        let _ = FreeLibrary(iphlp.0);
    }

    out.sort_by(|a, b| {
        a.state_rank
            .cmp(&b.state_rank)
            .then_with(|| {
                a.proc_name
                    .to_ascii_lowercase()
                    .cmp(&b.proc_name.to_ascii_lowercase())
            })
            .then_with(|| a.local_port.cmp(&b.local_port))
    });
    out
}

// ============================================================================
// Windows Services (advapi32.dll SCM)
// ============================================================================

const SC_MANAGER_ENUMERATE_SERVICE: u32 = 0x0004;
const SERVICE_WIN32: u32 = 0x0000_0030;
const SERVICE_STATE_ALL: u32 = 0x0000_0003;
const SERVICE_QUERY_STATUS: u32 = 0x0004;
const SERVICE_START: u32 = 0x0010;
const SERVICE_STOP: u32 = 0x0020;
const SERVICE_CONTROL_STOP: u32 = 1;
const ERROR_MORE_DATA_WIN32: u32 = 234;
const ERROR_ACCESS_DENIED_WIN32: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ServiceStatusProcess {
    dw_service_type: u32,
    dw_current_state: u32,
    dw_controls_accepted: u32,
    dw_win32_exit_code: u32,
    dw_service_specific_exit_code: u32,
    dw_check_point: u32,
    dw_wait_hint: u32,
    dw_process_id: u32,
    dw_service_flags: u32,
}

#[repr(C)]
struct EnumServiceStatusProcessW {
    lp_service_name: *mut u16,
    lp_display_name: *mut u16,
    service_status_process: ServiceStatusProcess,
}

#[repr(C)]
#[derive(Default)]
struct ServiceStatus {
    dw_service_type: u32,
    dw_current_state: u32,
    dw_controls_accepted: u32,
    dw_win32_exit_code: u32,
    dw_service_specific_exit_code: u32,
    dw_check_point: u32,
    dw_wait_hint: u32,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenSCManagerW(
        lp_machine_name: *const u16,
        lp_database_name: *const u16,
        dw_desired_access: u32,
    ) -> *mut c_void;
    fn EnumServicesStatusExW(
        h_sc_manager: *mut c_void,
        info_level: u32,
        dw_service_type: u32,
        dw_service_state: u32,
        lp_services: *mut u8,
        cb_buf_size: u32,
        pcb_bytes_needed: *mut u32,
        lp_services_returned: *mut u32,
        lp_resume_handle: *mut u32,
        psz_group_name: *const u16,
    ) -> i32;
    fn OpenServiceW(
        h_sc_manager: *mut c_void,
        lp_service_name: *const u16,
        dw_desired_access: u32,
    ) -> *mut c_void;
    fn StartServiceW(
        h_service: *mut c_void,
        dw_num_service_args: u32,
        lp_service_arg_vectors: *const *const u16,
    ) -> i32;
    fn ControlService(
        h_service: *mut c_void,
        dw_control: u32,
        lp_service_status: *mut ServiceStatus,
    ) -> i32;
    fn CloseServiceHandle(h_sc_object: *mut c_void) -> i32;
    fn RegOpenKeyExW(
        h_key: isize,
        lp_sub_key: *const u16,
        ul_options: u32,
        sam_desired: u32,
        phk_result: *mut isize,
    ) -> i32;
    fn RegEnumValueW(
        h_key: isize,
        dw_index: u32,
        lp_value_name: *mut u16,
        lpcch_value_name: *mut u32,
        lp_reserved: *mut u32,
        lp_type: *mut u32,
        lp_data: *mut u8,
        lpcb_data: *mut u32,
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
    fn RegCloseKey(h_key: isize) -> i32;
    fn OpenProcessToken(
        process_handle: *mut c_void,
        desired_access: u32,
        token_handle: *mut *mut c_void,
    ) -> i32;
    fn LookupPrivilegeValueW(
        lp_system_name: *const u16,
        lp_name: *const u16,
        lp_luid: *mut LuidWin32,
    ) -> i32;
    fn AdjustTokenPrivileges(
        token_handle: *mut c_void,
        disable_all_privileges: i32,
        new_state: *const TokenPrivileges1,
        buffer_length: u32,
        previous_state: *mut c_void,
        return_length: *mut u32,
    ) -> i32;
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct LuidWin32 {
    low_part: u32,
    high_part: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct LuidAndAttributesWin32 {
    luid: LuidWin32,
    attributes: u32,
}

#[repr(C)]
struct TokenPrivileges1 {
    privilege_count: u32,
    privileges: [LuidAndAttributesWin32; 1],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn ChangeWindowMessageFilterEx(
        hwnd: *mut c_void,
        message: u32,
        action: u32,
        p_change_filter_struct: *mut c_void,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn GetLastError() -> u32;
}

/// Enables `SeDebugPrivilege` on the current elevated token so Argus can inspect and manage
/// protected system/admin processes (image paths, memory, handles, priority, Eco Mode, terminate).
pub fn enable_debug_privilege() -> bool {
    const TOKEN_ADJUST_PRIVILEGES: u32 = 0x0020;
    const TOKEN_QUERY: u32 = 0x0008;
    const SE_PRIVILEGE_ENABLED: u32 = 0x0000_0002;
    unsafe {
        let mut token: *mut c_void = std::ptr::null_mut();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        ) == 0
            || token.is_null()
        {
            return false;
        }
        let mut luid = LuidWin32::default();
        let priv_name = w!("SeDebugPrivilege");
        let ok_lookup = LookupPrivilegeValueW(std::ptr::null(), priv_name.as_ptr(), &mut luid) != 0;
        let ok_adj = if ok_lookup {
            let tp = TokenPrivileges1 {
                privilege_count: 1,
                privileges: [LuidAndAttributesWin32 {
                    luid,
                    attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            AdjustTokenPrivileges(
                token,
                0,
                &tp,
                std::mem::size_of::<TokenPrivileges1>() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ) != 0
                && GetLastError() == 0
        } else {
            false
        };
        CloseHandle(token);
        ok_adj
    }
}

/// Allows drag-and-drop messages (`WM_DROPFILES`, `WM_COPYDATA`, `WM_COPYGLOBALDATA`) from
/// non-elevated Windows Explorer into elevated VeloNotch/Argus windows under UIPI.
pub fn allow_uipi_drag_drop(hwnd: HWND) {
    const MSGFLT_ALLOW: u32 = 1;
    const WM_DROPFILES_ID: u32 = 0x0233;
    const WM_COPYDATA_ID: u32 = 0x004A;
    const WM_COPYGLOBALDATA_ID: u32 = 0x0049;
    unsafe {
        for msg in [WM_DROPFILES_ID, WM_COPYDATA_ID, WM_COPYGLOBALDATA_ID] {
            let _ = ChangeWindowMessageFilterEx(hwnd.0, msg, MSGFLT_ALLOW, std::ptr::null_mut());
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    Running,
    Stopped,
    Pending,
    Paused,
}

impl ServiceState {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Stopped => "Stopped",
            Self::Pending => "Pending",
            Self::Paused => "Paused",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ServiceEntry {
    pub name: String,
    pub display_name: String,
    pub state: ServiceState,
    pub pid: u32,
}

unsafe fn ptr_wstr_to_string(ptr: *const u16) -> String {
    unsafe {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while len < 512 && *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }
}

pub fn sample_services() -> Vec<ServiceEntry> {
    let mut out = Vec::new();
    unsafe {
        let scm = OpenSCManagerW(
            std::ptr::null(),
            std::ptr::null(),
            SC_MANAGER_ENUMERATE_SERVICE,
        );
        if scm.is_null() {
            return out;
        }
        let mut bytes_needed = 0u32;
        let mut count = 0u32;
        let mut resume = 0u32;
        let _ = EnumServicesStatusExW(
            scm,
            0,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            std::ptr::null_mut(),
            0,
            &mut bytes_needed,
            &mut count,
            &mut resume,
            std::ptr::null(),
        );
        if GetLastError() == ERROR_MORE_DATA_WIN32 && bytes_needed > 0 {
            let mut buf = vec![0u8; bytes_needed as usize + 64];
            let mut needed2 = 0u32;
            let mut count2 = 0u32;
            let mut resume2 = 0u32;
            if EnumServicesStatusExW(
                scm,
                0,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut needed2,
                &mut count2,
                &mut resume2,
                std::ptr::null(),
            ) != 0
            {
                let entries = buf.as_ptr() as *const EnumServiceStatusProcessW;
                let max_entries = buf.len() / std::mem::size_of::<EnumServiceStatusProcessW>();
                for i in 0..(count2 as usize).min(max_entries) {
                    let item = &*entries.add(i);
                    let state = match item.service_status_process.dw_current_state {
                        4 => ServiceState::Running,
                        1 => ServiceState::Stopped,
                        7 => ServiceState::Paused,
                        _ => ServiceState::Pending,
                    };
                    out.push(ServiceEntry {
                        name: ptr_wstr_to_string(item.lp_service_name),
                        display_name: ptr_wstr_to_string(item.lp_display_name),
                        state,
                        pid: item.service_status_process.dw_process_id,
                    });
                }
            }
        }
        CloseServiceHandle(scm);
    }

    out.sort_by(|a, b| {
        let ra = if a.state == ServiceState::Running {
            0
        } else {
            1
        };
        let rb = if b.state == ServiceState::Running {
            0
        } else {
            1
        };
        ra.cmp(&rb).then_with(|| {
            a.display_name
                .to_ascii_lowercase()
                .cmp(&b.display_name.to_ascii_lowercase())
        })
    });
    out
}

pub fn control_service_action(name: &str, action: &str) -> (bool, String) {
    const SC_MANAGER_CONNECT: u32 = 0x0001;
    unsafe {
        let scm = OpenSCManagerW(
            std::ptr::null(),
            std::ptr::null(),
            SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE,
        );
        if scm.is_null() {
            return (false, "Cannot open Service Control Manager".to_string());
        }
        let name_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let access = SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS;
        let svc = OpenServiceW(scm, name_w.as_ptr(), access);
        if svc.is_null() {
            let err = GetLastError();
            CloseServiceHandle(scm);
            return if err == ERROR_ACCESS_DENIED_WIN32 {
                (false, format!("{} requires Administrator rights", name))
            } else {
                (false, format!("Cannot open service {} (err {})", name, err))
            };
        }

        let res = match action {
            "start" => {
                if StartServiceW(svc, 0, std::ptr::null()) != 0 {
                    (true, format!("Started {}", name))
                } else {
                    let err = GetLastError();
                    (false, format!("Start {} failed (err {})", name, err))
                }
            }
            "stop" => {
                let mut status = ServiceStatus::default();
                if ControlService(svc, SERVICE_CONTROL_STOP, &mut status) != 0 {
                    (true, format!("Stopped {}", name))
                } else {
                    let err = GetLastError();
                    (false, format!("Stop {} failed (err {})", name, err))
                }
            }
            "restart" => {
                let mut status = ServiceStatus::default();
                let _ = ControlService(svc, SERVICE_CONTROL_STOP, &mut status);
                std::thread::sleep(std::time::Duration::from_millis(250));
                if StartServiceW(svc, 0, std::ptr::null()) != 0 {
                    (true, format!("Restarted {}", name))
                } else {
                    let err = GetLastError();
                    (false, format!("Restart {} incomplete (err {})", name, err))
                }
            }
            _ => (false, "Unknown service action".to_string()),
        };

        CloseServiceHandle(svc);
        CloseServiceHandle(scm);
        res
    }
}

// ============================================================================
// Startup Items (HKCU + HKLM Run keys & %APPDATA%\VeloNotch\disabled_startup.json)
// ============================================================================

const HKEY_CURRENT_USER_VAL: isize = -0x7FFF_FFFF; // 0x80000001
const HKEY_LOCAL_MACHINE_VAL: isize = -0x7FFF_FFFE; // 0x80000002
const KEY_READ_VAL: u32 = 0x20019;
const KEY_WRITE_VAL: u32 = 0x20006;
const REG_SZ_VAL: u32 = 1;
const REG_EXPAND_SZ_VAL: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartupScope {
    User,
    Machine,
}

impl StartupScope {
    pub fn label(&self) -> &'static str {
        match self {
            Self::User => "User",
            Self::Machine => "System",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartupEntry {
    pub name: String,
    pub command: String,
    pub scope: StartupScope,
    pub enabled: bool,
}

fn disabled_startup_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(|d| {
            PathBuf::from(d)
                .join("VeloNotch")
                .join("disabled_startup.json")
        })
}

fn load_disabled_startup() -> Vec<StartupEntry> {
    let Some(path) = disabled_startup_path() else {
        return Vec::new();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_disabled_startup(items: &[StartupEntry]) {
    let Some(path) = disabled_startup_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(items) {
        let _ = fs::write(path, json);
    }
}

unsafe fn enum_run_key(root: isize, scope: StartupScope, out: &mut Vec<StartupEntry>) {
    unsafe {
        let sub: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut hkey: isize = 0;
        if RegOpenKeyExW(root, sub.as_ptr(), 0, KEY_READ_VAL, &mut hkey) != 0 {
            return;
        }
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 260];
            let mut name_len = name_buf.len() as u32;
            let mut rtype = 0u32;
            let mut data_buf = [0u8; 2048];
            let mut data_len = data_buf.len() as u32;
            let st = RegEnumValueW(
                hkey,
                idx,
                name_buf.as_mut_ptr(),
                &mut name_len,
                std::ptr::null_mut(),
                &mut rtype,
                data_buf.as_mut_ptr(),
                &mut data_len,
            );
            if st != 0 {
                break;
            }
            idx += 1;
            if rtype == REG_SZ_VAL || rtype == REG_EXPAND_SZ_VAL {
                let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let u16_count = (data_len as usize) / 2;
                let words: Vec<u16> = data_buf[..u16_count * 2]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                let end = words.iter().position(|&c| c == 0).unwrap_or(words.len());
                let command = String::from_utf16_lossy(&words[..end]);
                out.push(StartupEntry {
                    name,
                    command,
                    scope,
                    enabled: true,
                });
            }
        }
        let _ = RegCloseKey(hkey);
    }
}

pub fn sample_startup_entries() -> Vec<StartupEntry> {
    let mut out = Vec::new();
    unsafe {
        enum_run_key(HKEY_CURRENT_USER_VAL, StartupScope::User, &mut out);
        enum_run_key(HKEY_LOCAL_MACHINE_VAL, StartupScope::Machine, &mut out);
    }
    for mut dis in load_disabled_startup() {
        dis.enabled = false;
        if !out
            .iter()
            .any(|e| e.scope == dis.scope && e.name.eq_ignore_ascii_case(&dis.name))
        {
            out.push(dis);
        }
    }
    out.sort_by(|a, b| {
        b.enabled.cmp(&a.enabled).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
    out
}

pub fn toggle_startup_entry(entry: &StartupEntry) -> (bool, String) {
    let (root, root_name) = match entry.scope {
        StartupScope::User => (HKEY_CURRENT_USER_VAL, "HKCU"),
        StartupScope::Machine => (HKEY_LOCAL_MACHINE_VAL, "HKLM"),
    };
    let sub: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let name_w: Vec<u16> = entry
        .name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut hkey: isize = 0;
        let open_st = RegOpenKeyExW(root, sub.as_ptr(), 0, KEY_WRITE_VAL, &mut hkey);
        if open_st != 0 {
            return if open_st as u32 == ERROR_ACCESS_DENIED_WIN32 {
                (
                    false,
                    format!("Administrator rights required for {} Run key", root_name),
                )
            } else {
                (
                    false,
                    format!("Cannot open {} Run key (err {})", root_name, open_st),
                )
            };
        }

        let mut disabled = load_disabled_startup();
        let res = if entry.enabled {
            let st = RegDeleteValueW(hkey, name_w.as_ptr());
            if st == 0 || st == 2 {
                if !disabled
                    .iter()
                    .any(|d| d.scope == entry.scope && d.name.eq_ignore_ascii_case(&entry.name))
                {
                    let mut saved = entry.clone();
                    saved.enabled = false;
                    disabled.push(saved);
                    save_disabled_startup(&disabled);
                }
                (
                    true,
                    format!("Disabled {} startup item {}", root_name, entry.name),
                )
            } else {
                (
                    false,
                    format!("Failed to disable {} (err {})", entry.name, st),
                )
            }
        } else {
            let cmd_w: Vec<u16> = entry
                .command
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let bytes: &[u8] = std::slice::from_raw_parts(cmd_w.as_ptr().cast(), cmd_w.len() * 2);
            let st = RegSetValueExW(
                hkey,
                name_w.as_ptr(),
                0,
                REG_SZ_VAL,
                bytes.as_ptr(),
                bytes.len() as u32,
            );
            if st == 0 {
                disabled.retain(|d| {
                    !(d.scope == entry.scope && d.name.eq_ignore_ascii_case(&entry.name))
                });
                save_disabled_startup(&disabled);
                (
                    true,
                    format!("Enabled {} startup item {}", root_name, entry.name),
                )
            } else {
                (
                    false,
                    format!("Failed to enable {} (err {})", entry.name, st),
                )
            }
        };

        let _ = RegCloseKey(hkey);
        res
    }
}

// ============================================================================
// File Locks Inspector (rstrtmgr.dll dynamic load)
// ============================================================================

#[derive(Debug, Clone)]
pub struct FileLockEntry {
    pub pid: u32,
    pub app_name: String,
    pub app_type: &'static str,
    pub service_name: String,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RmUniqueProcess {
    dw_process_id: u32,
    process_start_time: FILETIME,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RmProcessInfo {
    process: RmUniqueProcess,
    str_app_name: [u16; 256],
    str_service_short_name: [u16; 64],
    application_type: u32,
    app_status: u32,
    ts_session_id: u32,
    b_restartable: i32,
}

impl Default for RmProcessInfo {
    fn default() -> Self {
        Self {
            process: RmUniqueProcess::default(),
            str_app_name: [0u16; 256],
            str_service_short_name: [0u16; 64],
            application_type: 0,
            app_status: 0,
            ts_session_id: 0,
            b_restartable: 0,
        }
    }
}

type FnRmStartSession = unsafe extern "system" fn(*mut u32, u32, *mut u16) -> u32;
type FnRmRegisterResources = unsafe extern "system" fn(
    u32,
    u32,
    *const PCWSTR,
    u32,
    *const c_void,
    u32,
    *const PCWSTR,
) -> u32;
type FnRmGetList =
    unsafe extern "system" fn(u32, *mut u32, *mut u32, *mut RmProcessInfo, *mut u32) -> u32;
type FnRmEndSession = unsafe extern "system" fn(u32) -> u32;

fn rm_app_type_label(code: u32) -> &'static str {
    match code {
        1 => "Window",
        2 => "Background",
        3 => "Service",
        4 => "Explorer",
        5 => "Console",
        1000 => "Critical",
        _ => "Process",
    }
}

pub fn inspect_file_locks(path: &str) -> Result<Vec<FileLockEntry>, String> {
    let trimmed = path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Empty path".to_string());
    }
    unsafe {
        let rm = LoadLibraryW(w!("rstrtmgr.dll"))
            .map_err(|_| "Restart Manager (rstrtmgr.dll) unavailable".to_string())?;

        let (Some(p_start), Some(p_reg), Some(p_list), Some(p_end)) = (
            GetProcAddress(rm, s!("RmStartSession")),
            GetProcAddress(rm, s!("RmRegisterResources")),
            GetProcAddress(rm, s!("RmGetList")),
            GetProcAddress(rm, s!("RmEndSession")),
        ) else {
            let _ = FreeLibrary(rm.0);
            return Err("Restart Manager exports missing".to_string());
        };

        let rm_start: FnRmStartSession = std::mem::transmute(p_start);
        let rm_register: FnRmRegisterResources = std::mem::transmute(p_reg);
        let rm_get_list: FnRmGetList = std::mem::transmute(p_list);
        let rm_end: FnRmEndSession = std::mem::transmute(p_end);

        let mut session = 0u32;
        let mut session_key = [0u16; 33];
        let st = rm_start(&mut session, 0, session_key.as_mut_ptr());
        if st != 0 {
            let _ = FreeLibrary(rm.0);
            return Err(format!("RmStartSession failed (err {})", st));
        }

        let target_w: Vec<u16> = trimmed.encode_utf16().chain(std::iter::once(0)).collect();
        let file_ptrs = [PCWSTR(target_w.as_ptr())];
        let st_reg = rm_register(
            session,
            1,
            file_ptrs.as_ptr(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
        );
        if st_reg != 0 {
            let _ = rm_end(session);
            let _ = FreeLibrary(rm.0);
            return Err(format!("RmRegisterResources failed (err {})", st_reg));
        }

        let mut needed = 0u32;
        let mut count = 0u32;
        let mut reboot_reasons = 0u32;
        let mut st_list = rm_get_list(
            session,
            &mut needed,
            &mut count,
            std::ptr::null_mut(),
            &mut reboot_reasons,
        );
        let mut infos: Vec<RmProcessInfo> = Vec::new();
        if st_list == ERROR_MORE_DATA_WIN32 && needed > 0 {
            infos.resize(needed as usize, RmProcessInfo::default());
            count = needed;
            st_list = rm_get_list(
                session,
                &mut needed,
                &mut count,
                infos.as_mut_ptr(),
                &mut reboot_reasons,
            );
        }

        let _ = rm_end(session);
        let _ = FreeLibrary(rm.0);

        if st_list != 0 && st_list != ERROR_MORE_DATA_WIN32 {
            return Err(format!("RmGetList failed (err {})", st_list));
        }

        let mut out = Vec::with_capacity(count as usize);
        for info in infos.iter().take(count as usize) {
            let app_end = info
                .str_app_name
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(256);
            let svc_end = info
                .str_service_short_name
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(64);
            let app_name = String::from_utf16_lossy(&info.str_app_name[..app_end]);
            let service_name = String::from_utf16_lossy(&info.str_service_short_name[..svc_end]);
            out.push(FileLockEntry {
                pid: info.process.dw_process_id,
                app_name: if app_name.is_empty() {
                    format!("PID {}", info.process.dw_process_id)
                } else {
                    app_name
                },
                app_type: rm_app_type_label(info.application_type),
                service_name,
            });
        }
        Ok(out)
    }
}
