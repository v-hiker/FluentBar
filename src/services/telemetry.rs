use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{w, PCSTR, PCWSTR};
use windows::Win32::Foundation::{FILETIME, FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;

use crate::config::{Config, SysMonitorLayout, SysMonitorMetric};
use super::SystemState;

pub const TELEMETRY_HISTORY_CAP: usize = 36;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TelemetryDemand {
    pub need_cpu_power: bool,
    pub need_cpu_temp: bool,
    pub need_cpu_clock: bool,
    pub need_gpu_any: bool,
    pub need_disk: bool,
    pub need_net: bool,
    pub record_history: bool,
}

impl TelemetryDemand {
    pub fn from_config(cfg: &Config, settings_monitor_open: bool, panel_open: bool) -> Self {
        if settings_monitor_open {
            return Self {
                need_cpu_power: true,
                need_cpu_temp: true,
                need_cpu_clock: true,
                need_gpu_any: true,
                need_disk: true,
                need_net: true,
                record_history: true,
            };
        }
        let has = |m: SysMonitorMetric| cfg.sys_monitor_metrics.contains(&m);
        Self {
            need_cpu_power: has(SysMonitorMetric::CpuPower),
            need_cpu_temp: has(SysMonitorMetric::CpuTemp),
            need_cpu_clock: has(SysMonitorMetric::CpuClock),
            need_gpu_any: has(SysMonitorMetric::Gpu)
                || has(SysMonitorMetric::GpuPower)
                || has(SysMonitorMetric::GpuTemp)
                || has(SysMonitorMetric::GpuVram)
                || has(SysMonitorMetric::GpuClock)
                || has(SysMonitorMetric::GpuFan),
            need_disk: has(SysMonitorMetric::Disk) || has(SysMonitorMetric::DiskActive),
            need_net: has(SysMonitorMetric::Network),
            record_history: cfg.sys_monitor_layout == SysMonitorLayout::Curves || panel_open,
        }
    }

    pub fn needs_any_pdh(&self, has_nvml: bool) -> bool {
        self.need_net
            || self.need_disk
            || self.need_cpu_power
            || self.need_cpu_temp
            || self.need_cpu_clock
            || (self.need_gpu_any && !has_nvml)
    }

    pub fn is_superset_expansion(&self, prev: &Self) -> bool {
        (self.need_cpu_power && !prev.need_cpu_power)
            || (self.need_cpu_temp && !prev.need_cpu_temp)
            || (self.need_cpu_clock && !prev.need_cpu_clock)
            || (self.need_gpu_any && !prev.need_gpu_any)
            || (self.need_disk && !prev.need_disk)
            || (self.need_net && !prev.need_net)
            || (self.record_history && !prev.record_history)
    }
}

#[derive(Debug, Clone)]
pub struct TelemetryHistory {
    pub cpu: Vec<f32>,
    pub cpu_power: Vec<f32>,
    pub cpu_temp: Vec<f32>,
    pub cpu_clock: Vec<f32>,
    pub gpu: Vec<f32>,
    pub gpu_power: Vec<f32>,
    pub gpu_temp: Vec<f32>,
    pub gpu_vram: Vec<f32>,
    pub gpu_clock: Vec<f32>,
    pub gpu_fan: Vec<f32>,
    pub memory: Vec<f32>,
    pub disk_active: Vec<f32>,
    pub disk_rate: Vec<f32>,
    pub net_rate: Vec<f32>,
    pub battery: Vec<f32>,
    pub cpu_power_peak: f32,
    pub gpu_power_peak: f32,
    pub disk_rate_peak: f64,
    pub net_rate_peak: f64,
}

impl Default for TelemetryHistory {
    fn default() -> Self {
        Self {
            cpu: Vec::new(),
            cpu_power: Vec::new(),
            cpu_temp: Vec::new(),
            cpu_clock: Vec::new(),
            gpu: Vec::new(),
            gpu_power: Vec::new(),
            gpu_temp: Vec::new(),
            gpu_vram: Vec::new(),
            gpu_clock: Vec::new(),
            gpu_fan: Vec::new(),
            memory: Vec::new(),
            disk_active: Vec::new(),
            disk_rate: Vec::new(),
            net_rate: Vec::new(),
            battery: Vec::new(),
            cpu_power_peak: 65.0,
            gpu_power_peak: 150.0,
            disk_rate_peak: 10_000_000.0,
            net_rate_peak: 1_000_000.0,
        }
    }
}

fn push_capped(buf: &mut Vec<f32>, val: f32) {
    if buf.len() >= TELEMETRY_HISTORY_CAP {
        let drop_n = buf.len() - TELEMETRY_HISTORY_CAP + 1;
        buf.drain(0..drop_n);
    }
    buf.push(val.clamp(0.0, 1.0));
}

impl TelemetryHistory {
    pub fn record(&mut self, snap: &TelemetrySnapshot, battery_pct: Option<f32>) {
        if let Some(v) = snap.cpu_pct {
            push_capped(&mut self.cpu, v / 100.0);
        }
        if let Some(w) = snap.cpu_power_w {
            self.cpu_power_peak = (self.cpu_power_peak * 0.985).max(65.0).max(w);
            push_capped(&mut self.cpu_power, w / self.cpu_power_peak.max(1.0));
        }
        if let Some(c) = snap.cpu_temp_c {
            push_capped(&mut self.cpu_temp, (c - 20.0).max(0.0) / 80.0);
        }
        if let Some(mhz) = snap.cpu_clock_mhz {
            push_capped(&mut self.cpu_clock, mhz / 6000.0);
        }
        if let Some(v) = snap.gpu_pct {
            push_capped(&mut self.gpu, v / 100.0);
        }
        if let Some(w) = snap.gpu_power_w {
            self.gpu_power_peak = (self.gpu_power_peak * 0.985).max(150.0).max(w);
            push_capped(&mut self.gpu_power, w / self.gpu_power_peak.max(1.0));
        }
        if let Some(c) = snap.gpu_temp_c {
            push_capped(&mut self.gpu_temp, (c - 20.0).max(0.0) / 80.0);
        }
        if let (Some(used), Some(total)) = (snap.gpu_vram_used_bytes, snap.gpu_vram_total_bytes) {
            if total > 0 {
                push_capped(&mut self.gpu_vram, used as f32 / total as f32);
            }
        }
        if let Some(mhz) = snap.gpu_clock_mhz {
            push_capped(&mut self.gpu_clock, mhz / 3000.0);
        }
        if let Some(fan) = snap.gpu_fan_pct {
            push_capped(&mut self.gpu_fan, fan as f32 / 100.0);
        }
        if let Some(v) = snap.mem_pct {
            push_capped(&mut self.memory, v / 100.0);
        }
        if let Some(v) = snap.disk_active_pct {
            push_capped(&mut self.disk_active, v / 100.0);
        }
        let disk_total = snap.disk_read_bps.saturating_add(snap.disk_write_bps) as f64;
        self.disk_rate_peak = (self.disk_rate_peak * 0.96).max(10_000_000.0).max(disk_total);
        push_capped(&mut self.disk_rate, (disk_total / self.disk_rate_peak.max(1.0)) as f32);

        let net_total = snap.net_down_bps.saturating_add(snap.net_up_bps) as f64;
        self.net_rate_peak = (self.net_rate_peak * 0.96).max(1_000_000.0).max(net_total);
        push_capped(&mut self.net_rate, (net_total / self.net_rate_peak.max(1.0)) as f32);

        if let Some(bat) = battery_pct {
            push_capped(&mut self.battery, bat / 100.0);
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TelemetrySnapshot {
    pub sample_seq: u64,
    pub cpu_pct: Option<f32>,
    pub cpu_power_w: Option<f32>,
    pub cpu_temp_c: Option<f32>,
    pub cpu_clock_mhz: Option<f32>,
    pub gpu_name: String,
    pub gpu_pct: Option<f32>,
    pub gpu_power_w: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    pub gpu_vram_used_bytes: Option<u64>,
    pub gpu_vram_total_bytes: Option<u64>,
    pub gpu_clock_mhz: Option<f32>,
    pub gpu_fan_pct: Option<u32>,
    pub mem_pct: Option<f32>,
    pub mem_used_bytes: u64,
    pub mem_total_bytes: u64,
    pub disk_read_bps: u64,
    pub disk_write_bps: u64,
    pub disk_active_pct: Option<f32>,
    pub net_down_bps: u64,
    pub net_up_bps: u64,
    pub uptime_secs: u64,
    pub history: TelemetryHistory,
}

pub fn clean_gpu_name(raw: &str) -> String {
    let mut name = raw
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace("(tm)", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for maker in ["NVIDIA ", "GeForce ", "AMD ", "Radeon ", "Intel "] {
        if let Some(rest) = name.strip_prefix(maker) {
            if rest.chars().any(|c| c.is_ascii_digit()) {
                name = rest.to_owned();
            }
        }
    }
    name
}

/// Parses Windows `\Energy Meter(*)\Power` milliwatt instances into CPU watts,
/// matching Argus's `CpuPower::from_meters` domain priority (`*_PKG`, else `*_PP0`,
/// else `CPU`/`CPU_*` rails).
pub fn parse_cpu_power_meters(meters: &[(String, f64)]) -> Option<f32> {
    let mut package: Option<f32> = None;
    let mut cores: Option<f32> = None;
    let mut rail_whole: Option<f32> = None;
    let mut rail_parts: Option<f32> = None;
    let mut saw_rapl = false;

    let add_watts = |slot: &mut Option<f32>, name: &str, mw: f64| {
        if !mw.is_finite() || mw < 0.0 || name == "_Total" {
            return;
        }
        let w = f64::from(slot.unwrap_or(0.0)) + mw / 1000.0;
        if w <= 2000.0 {
            *slot = Some(w as f32);
        }
    };

    for (name, mw) in meters {
        if name == "_Total" {
            continue;
        }
        match name.rsplit('_').next() {
            Some("PKG") => {
                saw_rapl = true;
                add_watts(&mut package, name, *mw);
                continue;
            }
            Some("PP0") => {
                saw_rapl = true;
                add_watts(&mut cores, name, *mw);
                continue;
            }
            Some("PP1" | "DRAM") => continue,
            _ => {}
        }
        if name.eq_ignore_ascii_case("CPU") {
            add_watts(&mut rail_whole, name, *mw);
        } else if name
            .get(..4)
            .is_some_and(|p| p.eq_ignore_ascii_case("CPU_") && name.len() > 4)
        {
            add_watts(&mut rail_parts, name, *mw);
        }
    }

    if saw_rapl {
        package.or(cores)
    } else {
        rail_whole.or(rail_parts)
    }
}

type NvmlDevice = *mut c_void;
type NvmlReturn = i32;
const NVML_SUCCESS: NvmlReturn = 0;

#[repr(C)]
#[derive(Default)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Default)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

type FnNvmlInit = unsafe extern "C" fn() -> NvmlReturn;
type FnNvmlShutdown = unsafe extern "C" fn() -> NvmlReturn;
type FnNvmlDeviceGetCount = unsafe extern "C" fn(*mut u32) -> NvmlReturn;
type FnNvmlDeviceGetHandleByIndex = unsafe extern "C" fn(u32, *mut NvmlDevice) -> NvmlReturn;
type FnNvmlDeviceGetName = unsafe extern "C" fn(NvmlDevice, *mut u8, u32) -> NvmlReturn;
type FnNvmlDeviceGetUtilizationRates = unsafe extern "C" fn(NvmlDevice, *mut NvmlUtilization) -> NvmlReturn;
type FnNvmlDeviceGetPowerUsage = unsafe extern "C" fn(NvmlDevice, *mut u32) -> NvmlReturn;
type FnNvmlDeviceGetTemperature = unsafe extern "C" fn(NvmlDevice, u32, *mut u32) -> NvmlReturn;
type FnNvmlDeviceGetMemoryInfo = unsafe extern "C" fn(NvmlDevice, *mut NvmlMemory) -> NvmlReturn;
type FnNvmlDeviceGetClockInfo = unsafe extern "C" fn(NvmlDevice, u32, *mut u32) -> NvmlReturn;
type FnNvmlDeviceGetFanSpeed = unsafe extern "C" fn(NvmlDevice, *mut u32) -> NvmlReturn;

struct NvmlSample {
    pct: Option<f32>,
    power_w: Option<f32>,
    temp_c: Option<f32>,
    vram_used: Option<u64>,
    vram_total: Option<u64>,
    clock_mhz: Option<f32>,
    fan_pct: Option<u32>,
}

impl NvmlSample {
    fn is_empty(&self) -> bool {
        self.pct.is_none()
            && self.power_w.is_none()
            && self.temp_c.is_none()
            && self.vram_used.is_none()
            && self.vram_total.is_none()
            && self.clock_mhz.is_none()
            && self.fan_pct.is_none()
    }
}

fn should_reprobe_nvml(
    has_nvml: bool,
    fail_streak: u8,
    elapsed_since_probe: Option<Duration>,
) -> bool {
    let elapsed_ok = |min_gap: Duration| elapsed_since_probe.is_none_or(|d| d >= min_gap);
    if has_nvml {
        fail_streak >= 3 && elapsed_ok(Duration::from_secs(5))
    } else {
        elapsed_ok(Duration::from_secs(10))
    }
}

struct NvmlProbe {
    module: HMODULE,
    device: NvmlDevice,
    gpu_name: String,
    shutdown: Option<FnNvmlShutdown>,
    utilization: Option<FnNvmlDeviceGetUtilizationRates>,
    power_usage: Option<FnNvmlDeviceGetPowerUsage>,
    temperature: Option<FnNvmlDeviceGetTemperature>,
    memory_info: Option<FnNvmlDeviceGetMemoryInfo>,
    clock_info: Option<FnNvmlDeviceGetClockInfo>,
    fan_speed: Option<FnNvmlDeviceGetFanSpeed>,
}

unsafe fn load_export<F: Copy>(module: HMODULE, sym: PCSTR) -> Option<F> {
    let f = unsafe { GetProcAddress(module, sym) }?;
    Some(unsafe { std::mem::transmute_copy(&f) })
}

impl NvmlProbe {
    fn new() -> Option<Self> {
        unsafe {
            let module =
                LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let init: FnNvmlInit = match load_export(module, windows::core::s!("nvmlInit_v2")) {
                Some(f) => f,
                None => {
                    let _ = FreeLibrary(module);
                    return None;
                }
            };
            let shutdown: Option<FnNvmlShutdown> =
                load_export(module, windows::core::s!("nvmlShutdown"));
            let get_count: FnNvmlDeviceGetCount =
                match load_export(module, windows::core::s!("nvmlDeviceGetCount_v2")) {
                    Some(f) => f,
                    None => {
                        let _ = FreeLibrary(module);
                        return None;
                    }
                };
            let get_by_index: FnNvmlDeviceGetHandleByIndex =
                match load_export(module, windows::core::s!("nvmlDeviceGetHandleByIndex_v2")) {
                    Some(f) => f,
                    None => {
                        let _ = FreeLibrary(module);
                        return None;
                    }
                };
            if init() != NVML_SUCCESS {
                let _ = FreeLibrary(module);
                return None;
            }
            let mut count = 0u32;
            if get_count(&mut count) != NVML_SUCCESS || count == 0 || count > 64 {
                if let Some(sd) = shutdown {
                    let _ = sd();
                }
                let _ = FreeLibrary(module);
                return None;
            }

            let get_name: Option<FnNvmlDeviceGetName> =
                load_export(module, windows::core::s!("nvmlDeviceGetName"));
            let memory_info: Option<FnNvmlDeviceGetMemoryInfo> =
                load_export(module, windows::core::s!("nvmlDeviceGetMemoryInfo"));

            let mut best_dev: NvmlDevice = std::ptr::null_mut();
            let mut best_vram = 0u64;
            for i in 0..count {
                let mut dev: NvmlDevice = std::ptr::null_mut();
                if get_by_index(i, &mut dev) != NVML_SUCCESS || dev.is_null() {
                    continue;
                }
                if best_dev.is_null() {
                    best_dev = dev;
                }
                if let Some(mem_fn) = memory_info {
                    let mut mem = NvmlMemory::default();
                    if mem_fn(dev, &mut mem) == NVML_SUCCESS && mem.total > best_vram {
                        best_vram = mem.total;
                        best_dev = dev;
                    }
                }
            }
            if best_dev.is_null() {
                if let Some(sd) = shutdown {
                    let _ = sd();
                }
                let _ = FreeLibrary(module);
                return None;
            }

            let mut gpu_name = String::new();
            if let Some(name_fn) = get_name {
                let mut buf = [0u8; 96];
                if name_fn(best_dev, buf.as_mut_ptr(), buf.len() as u32) == NVML_SUCCESS {
                    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                    if let Ok(raw) = std::str::from_utf8(&buf[..end]) {
                        gpu_name = clean_gpu_name(raw);
                    }
                }
            }

            Some(Self {
                module,
                device: best_dev,
                gpu_name,
                shutdown,
                utilization: load_export(module, windows::core::s!("nvmlDeviceGetUtilizationRates")),
                power_usage: load_export(module, windows::core::s!("nvmlDeviceGetPowerUsage")),
                temperature: load_export(module, windows::core::s!("nvmlDeviceGetTemperature")),
                memory_info,
                clock_info: load_export(module, windows::core::s!("nvmlDeviceGetClockInfo")),
                fan_speed: load_export(module, windows::core::s!("nvmlDeviceGetFanSpeed")),
            })
        }
    }

    fn sample(&self) -> NvmlSample {
        unsafe {
            let pct = self.utilization.and_then(|f| {
                let mut u = NvmlUtilization::default();
                (f(self.device, &mut u) == NVML_SUCCESS && u.gpu <= 100).then_some(u.gpu as f32)
            });
            let power_w = self.power_usage.and_then(|f| {
                let mut mw = 0u32;
                (f(self.device, &mut mw) == NVML_SUCCESS && mw <= 2_000_000)
                    .then(|| mw as f32 / 1000.0)
            });
            let temp_c = self.temperature.and_then(|f| {
                let mut t = 0u32;
                (f(self.device, 0, &mut t) == NVML_SUCCESS && t > 0 && t <= 130)
                    .then_some(t as f32)
            });
            let (vram_used, vram_total) = self
                .memory_info
                .and_then(|f| {
                    let mut m = NvmlMemory::default();
                    (f(self.device, &mut m) == NVML_SUCCESS && m.total > 0)
                        .then_some((Some(m.used), Some(m.total)))
                })
                .unwrap_or((None, None));
            let clock_mhz = self.clock_info.and_then(|f| {
                let mut mhz = 0u32;
                (f(self.device, 0, &mut mhz) == NVML_SUCCESS && mhz > 0 && mhz <= 10_000)
                    .then_some(mhz as f32)
            });
            let fan_pct = self.fan_speed.and_then(|f| {
                let mut fan = 0u32;
                (f(self.device, &mut fan) == NVML_SUCCESS && fan <= 100).then_some(fan)
            });
            NvmlSample {
                pct,
                power_w,
                temp_c,
                vram_used,
                vram_total,
                clock_mhz,
                fan_pct,
            }
        }
    }
}

impl Drop for NvmlProbe {
    fn drop(&mut self) {
        unsafe {
            if let Some(sd) = self.shutdown {
                let _ = sd();
            }
            if !self.module.is_invalid() {
                let _ = FreeLibrary(self.module);
            }
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValue {
    c_status: u32,
    _pad: u32,
    double_val: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValueItemW {
    sz_name: *mut u16,
    fmt_value: PdhFmtCounterValue,
}

type FnPdhOpenQueryW = unsafe extern "system" fn(*const u16, usize, *mut isize) -> i32;
type FnPdhCloseQuery = unsafe extern "system" fn(isize) -> i32;
type FnPdhAddEnglishCounterW =
    unsafe extern "system" fn(isize, *const u16, usize, *mut isize) -> i32;
type FnPdhCollectQueryData = unsafe extern "system" fn(isize) -> i32;
type FnPdhGetFormattedCounterArrayW =
    unsafe extern "system" fn(isize, u32, *mut u32, *mut u32, *mut PdhFmtCounterValueItemW) -> i32;

struct PdhSample {
    net_down_bps: u64,
    net_up_bps: u64,
    gpu_pct: Option<f32>,
    cpu_power_w: Option<f32>,
    cpu_temp_c: Option<f32>,
    cpu_clock_mhz: Option<f32>,
    disk_read_bps: u64,
    disk_write_bps: u64,
    disk_active_pct: Option<f32>,
}

struct PdhApi {
    open_q: FnPdhOpenQueryW,
    close_q: FnPdhCloseQuery,
    add_c: FnPdhAddEnglishCounterW,
    collect: FnPdhCollectQueryData,
    get_array: FnPdhGetFormattedCounterArrayW,
}

fn pdh_api() -> Option<&'static PdhApi> {
    static API: OnceLock<Option<PdhApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let hmod = LoadLibraryExW(w!("pdh.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        Some(PdhApi {
            open_q: load_export(hmod, windows::core::s!("PdhOpenQueryW"))?,
            close_q: load_export(hmod, windows::core::s!("PdhCloseQuery"))?,
            add_c: load_export(hmod, windows::core::s!("PdhAddEnglishCounterW"))?,
            collect: load_export(hmod, windows::core::s!("PdhCollectQueryData"))?,
            get_array: load_export(hmod, windows::core::s!("PdhGetFormattedCounterArrayW"))?,
        })
    })
    .as_ref()
}

struct PdhSampler {
    query: isize,
    net_recv: isize,
    net_sent: isize,
    gpu_util: isize,
    energy: isize,
    thermal: isize,
    thermal_precise: bool,
    cpu_freq: isize,
    disk_read: isize,
    disk_write: isize,
    disk_active: isize,
    scratch: Vec<u64>,
    collect: FnPdhCollectQueryData,
    get_array: FnPdhGetFormattedCounterArrayW,
    close: FnPdhCloseQuery,
}

impl PdhSampler {
    fn add_counter(add_c: FnPdhAddEnglishCounterW, query: isize, path: PCWSTR) -> isize {
        let mut h = 0isize;
        unsafe {
            if add_c(query, path.as_ptr(), 0, &mut h) == 0 {
                h
            } else {
                0
            }
        }
    }

    fn new(demand: TelemetryDemand, has_nvml: bool) -> Option<Self> {
        if !demand.needs_any_pdh(has_nvml) {
            return None;
        }
        let api = pdh_api()?;
        let open_q = api.open_q;
        let close_q = api.close_q;
        let add_c = api.add_c;
        let collect = api.collect;
        let get_array = api.get_array;
        unsafe {
            let mut query = 0isize;
            if open_q(std::ptr::null(), 0, &mut query) != 0 || query == 0 {
                return None;
            }
            let net_recv = if demand.need_net {
                Self::add_counter(add_c, query, w!(r"\Network Interface(*)\Bytes Received/sec"))
            } else {
                0
            };
            let net_sent = if demand.need_net {
                Self::add_counter(add_c, query, w!(r"\Network Interface(*)\Bytes Sent/sec"))
            } else {
                0
            };
            let gpu_util = if demand.need_gpu_any && !has_nvml {
                Self::add_counter(add_c, query, w!(r"\GPU Engine(*)\Utilization Percentage"))
            } else {
                0
            };
            let energy = if demand.need_cpu_power {
                Self::add_counter(add_c, query, w!(r"\Energy Meter(*)\Power"))
            } else {
                0
            };
            let mut thermal_precise = true;
            let mut thermal = if demand.need_cpu_temp {
                Self::add_counter(
                    add_c,
                    query,
                    w!(r"\Thermal Zone Information(*)\High Precision Temperature"),
                )
            } else {
                0
            };
            if demand.need_cpu_temp && thermal == 0 {
                thermal_precise = false;
                thermal = Self::add_counter(
                    add_c,
                    query,
                    w!(r"\Thermal Zone Information(*)\Temperature"),
                );
            }
            let cpu_freq = if demand.need_cpu_clock {
                Self::add_counter(
                    add_c,
                    query,
                    w!(r"\Processor Information(_Total)\Actual Frequency"),
                )
            } else {
                0
            };
            let disk_read = if demand.need_disk {
                Self::add_counter(
                    add_c,
                    query,
                    w!(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec"),
                )
            } else {
                0
            };
            let disk_write = if demand.need_disk {
                Self::add_counter(
                    add_c,
                    query,
                    w!(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec"),
                )
            } else {
                0
            };
            let disk_active = if demand.need_disk {
                Self::add_counter(add_c, query, w!(r"\PhysicalDisk(_Total)\% Disk Time"))
            } else {
                0
            };

            let _ = collect(query);
            Some(Self {
                query,
                net_recv,
                net_sent,
                gpu_util,
                energy,
                thermal,
                thermal_precise,
                cpu_freq,
                disk_read,
                disk_write,
                disk_active,
                scratch: Vec::with_capacity(1024),
                collect,
                get_array,
                close: close_q,
            })
        }
    }

    fn read_array_with<F>(&mut self, counter: isize, mut on_item: F)
    where
        F: FnMut(&str, f64),
    {
        if counter == 0 {
            return;
        }
        const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
        const PDH_MORE_DATA: i32 = -2147481646; // 0x800007D2
        unsafe {
            let mut buf_sz = 0u32;
            let mut item_cnt = 0u32;
            let st = (self.get_array)(
                counter,
                PDH_FMT_DOUBLE,
                &mut buf_sz,
                &mut item_cnt,
                std::ptr::null_mut(),
            );
            if st != PDH_MORE_DATA || buf_sz == 0 || buf_sz > 2 * 1024 * 1024 {
                return;
            }
            let need_words = (buf_sz as usize).div_ceil(8);
            if self.scratch.len() < need_words {
                self.scratch.resize(need_words, 0);
            }
            let items_ptr = self.scratch.as_mut_ptr() as *mut PdhFmtCounterValueItemW;
            let mut actual_sz = (self.scratch.len() * 8) as u32;
            if (self.get_array)(
                counter,
                PDH_FMT_DOUBLE,
                &mut actual_sz,
                &mut item_cnt,
                items_ptr,
            ) != 0
            {
                return;
            }
            let max_items = (self.scratch.len() * 8) / std::mem::size_of::<PdhFmtCounterValueItemW>();
            let items = std::slice::from_raw_parts(items_ptr, (item_cnt as usize).min(max_items));
            let mut name_buf = String::with_capacity(64);
            for it in items {
                if it.fmt_value.c_status == 0 && it.fmt_value.double_val.is_finite() {
                    name_buf.clear();
                    if !it.sz_name.is_null() {
                        let mut len = 0usize;
                        while len < 160 && *it.sz_name.add(len) != 0 {
                            len += 1;
                        }
                        for ch in std::char::decode_utf16(
                            std::slice::from_raw_parts(it.sz_name, len).iter().copied(),
                        ) {
                            name_buf.push(ch.unwrap_or('\u{FFFD}'));
                        }
                    }
                    on_item(&name_buf, it.fmt_value.double_val);
                }
            }
        }
    }

    fn read_scalar(&mut self, counter: isize) -> Option<f64> {
        let mut total_val: Option<f64> = None;
        let mut first_val: Option<f64> = None;
        self.read_array_with(counter, |name, val| {
            if first_val.is_none() {
                first_val = Some(val);
            }
            if name == "_Total" {
                total_val = Some(val);
            }
        });
        total_val.or(first_val).filter(|v| v.is_finite())
    }

    fn read_net_sum(&mut self, counter: isize) -> u64 {
        let mut sum = 0.0f64;
        self.read_array_with(counter, |name, val| {
            if val <= 0.0 {
                return;
            }
            let lower = name.to_ascii_lowercase();
            if lower.contains("loopback")
                || lower.contains("isatap")
                || lower.contains("teredo")
                || lower == "_total"
            {
                return;
            }
            sum += val;
        });
        sum.max(0.0) as u64
    }

    fn sample(&mut self, read_pdh_gpu: bool) -> PdhSample {
        unsafe {
            if (self.collect)(self.query) != 0 {
                return PdhSample {
                    net_down_bps: 0,
                    net_up_bps: 0,
                    gpu_pct: None,
                    cpu_power_w: None,
                    cpu_temp_c: None,
                    cpu_clock_mhz: None,
                    disk_read_bps: 0,
                    disk_write_bps: 0,
                    disk_active_pct: None,
                };
            }
        }
        let net_down_bps = self.read_net_sum(self.net_recv);
        let net_up_bps = self.read_net_sum(self.net_sent);

        let gpu_pct = if read_pdh_gpu && self.gpu_util != 0 {
            let mut sum = 0.0f64;
            let mut any = false;
            self.read_array_with(self.gpu_util, |_, val| {
                any = true;
                sum += val.max(0.0);
            });
            any.then_some(sum.clamp(0.0, 100.0) as f32)
        } else {
            None
        };

        let cpu_power_w = if self.energy != 0 {
            let mut meters = Vec::with_capacity(8);
            self.read_array_with(self.energy, |name, val| {
                meters.push((name.to_owned(), val));
            });
            parse_cpu_power_meters(&meters)
        } else {
            None
        };

        let cpu_temp_c = if self.thermal != 0 {
            let precise = self.thermal_precise;
            let mut hottest: Option<f32> = None;
            self.read_array_with(self.thermal, |name, raw| {
                if name == "_Total" {
                    return;
                }
                let c = if precise {
                    raw / 10.0 - 273.15
                } else {
                    raw - 273.15
                };
                if c.is_finite() && (0.0..=130.0).contains(&c) {
                    let cf = c as f32;
                    hottest = Some(hottest.map_or(cf, |prev| prev.max(cf)));
                }
            });
            hottest
        } else {
            None
        };

        let cpu_clock_mhz = self
            .read_scalar(self.cpu_freq)
            .filter(|mhz| (100.0..=10_000.0).contains(mhz))
            .map(|mhz| mhz as f32);

        let disk_read_bps = self.read_scalar(self.disk_read).unwrap_or(0.0).max(0.0) as u64;
        let disk_write_bps = self.read_scalar(self.disk_write).unwrap_or(0.0).max(0.0) as u64;
        let disk_active_pct = self
            .read_scalar(self.disk_active)
            .map(|v| v.clamp(0.0, 100.0) as f32);

        PdhSample {
            net_down_bps,
            net_up_bps,
            gpu_pct,
            cpu_power_w,
            cpu_temp_c,
            cpu_clock_mhz,
            disk_read_bps,
            disk_write_bps,
            disk_active_pct,
        }
    }
}

impl Drop for PdhSampler {
    fn drop(&mut self) {
        unsafe {
            if self.query != 0 {
                let _ = (self.close)(self.query);
            }
        }
    }
}

pub(crate) struct SysTelemetrySampler {
    previous_cpu_times: Option<(u64, u64, u64)>,
    pdh: Option<PdhSampler>,
    nvml: Option<NvmlProbe>,
    nvml_probed: bool,
    nvml_fail_streak: u8,
    nvml_last_probe_at: Option<Instant>,
    demand: TelemetryDemand,
    history: TelemetryHistory,
    sample_seq: u64,
}

impl SysTelemetrySampler {
    fn ft_to_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
    }

    fn cpu_times() -> Option<(u64, u64, u64)> {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        unsafe {
            GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?;
        }
        Some((
            Self::ft_to_u64(idle),
            Self::ft_to_u64(kernel),
            Self::ft_to_u64(user),
        ))
    }

    pub fn new(demand: TelemetryDemand) -> Self {
        let nvml_probed = demand.need_gpu_any;
        let nvml = if nvml_probed { NvmlProbe::new() } else { None };
        let nvml_last_probe_at = nvml_probed.then(Instant::now);
        let pdh = PdhSampler::new(demand, nvml.is_some());
        Self {
            previous_cpu_times: Self::cpu_times(),
            pdh,
            nvml,
            nvml_probed,
            nvml_fail_streak: 0,
            nvml_last_probe_at,
            demand,
            history: TelemetryHistory::default(),
            sample_seq: 0,
        }
    }

    pub fn set_demand(&mut self, next: TelemetryDemand) {
        if next == self.demand {
            return;
        }
        if next.need_gpu_any && !self.nvml_probed {
            self.nvml_probed = true;
            self.nvml = NvmlProbe::new();
            self.nvml_last_probe_at = Some(Instant::now());
            self.nvml_fail_streak = 0;
        }
        let pdh_needs_rebuild = self.demand.need_net != next.need_net
            || self.demand.need_disk != next.need_disk
            || self.demand.need_cpu_power != next.need_cpu_power
            || self.demand.need_cpu_temp != next.need_cpu_temp
            || self.demand.need_cpu_clock != next.need_cpu_clock
            || (self.demand.need_gpu_any != next.need_gpu_any && self.nvml.is_none());
        self.demand = next;
        if pdh_needs_rebuild {
            self.pdh = PdhSampler::new(next, self.nvml.is_some());
        }
    }

    pub fn prime_after_pause(&mut self) {
        self.previous_cpu_times = Self::cpu_times();
        if let Some(pdh) = &self.pdh {
            unsafe {
                let _ = (pdh.collect)(pdh.query);
            }
        }
    }

    pub fn refresh(&mut self, state: &Arc<Mutex<SystemState>>) {
        let cpu_pct = Self::cpu_times().and_then(|(idle, kernel, user)| {
            let (prev_idle, prev_kernel, prev_user) =
                self.previous_cpu_times.replace((idle, kernel, user))?;
            let elapsed = kernel.saturating_sub(prev_kernel) + user.saturating_sub(prev_user);
            let idle = idle.saturating_sub(prev_idle);
            (elapsed > 0).then(|| {
                ((elapsed.saturating_sub(idle) as f64 / elapsed as f64) * 100.0).clamp(0.0, 100.0)
                    as f32
            })
        });

        let nvml_sample = if self.demand.need_gpu_any {
            let sample = self.nvml.as_ref().map(|n| n.sample());
            if sample.as_ref().is_some_and(NvmlSample::is_empty) {
                self.nvml_fail_streak = self.nvml_fail_streak.saturating_add(1);
            } else if sample.is_some() {
                self.nvml_fail_streak = 0;
            }
            let elapsed = self.nvml_last_probe_at.map(|t| t.elapsed());
            if should_reprobe_nvml(self.nvml.is_some(), self.nvml_fail_streak, elapsed) {
                let had_nvml = self.nvml.is_some();
                self.nvml = None;
                self.nvml = NvmlProbe::new();
                self.nvml_last_probe_at = Some(Instant::now());
                self.nvml_fail_streak = 0;
                if self.nvml.is_some() != had_nvml {
                    self.pdh = PdhSampler::new(self.demand, self.nvml.is_some());
                }
                self.nvml.as_ref().map(|n| n.sample())
            } else {
                sample
            }
        } else {
            None
        };
        let need_pdh_gpu = self.demand.need_gpu_any
            && nvml_sample.as_ref().and_then(|s| s.pct).is_none();
        let pdh_sample = self.pdh.as_mut().map(|p| p.sample(need_pdh_gpu));

        let mut mem_ex = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let (mem_pct, mem_used_bytes, mem_total_bytes) = unsafe {
            if GlobalMemoryStatusEx(&mut mem_ex).is_ok() && mem_ex.ullTotalPhys > 0 {
                let total = mem_ex.ullTotalPhys;
                let used = total.saturating_sub(mem_ex.ullAvailPhys);
                let pct = (used as f64 / total as f64 * 100.0).clamp(0.0, 100.0) as f32;
                (Some(pct), used, total)
            } else {
                (None, 0, 0)
            }
        };

        let uptime_secs = unsafe { GetTickCount64() / 1000 };

        let gpu_pct = nvml_sample
            .as_ref()
            .and_then(|s| s.pct)
            .or_else(|| pdh_sample.as_ref().and_then(|p| p.gpu_pct));

        self.sample_seq = self.sample_seq.wrapping_add(1);
        let mut snap = TelemetrySnapshot {
            sample_seq: self.sample_seq,
            cpu_pct,
            cpu_power_w: pdh_sample.as_ref().and_then(|p| p.cpu_power_w),
            cpu_temp_c: pdh_sample.as_ref().and_then(|p| p.cpu_temp_c),
            cpu_clock_mhz: pdh_sample.as_ref().and_then(|p| p.cpu_clock_mhz),
            gpu_name: self
                .nvml
                .as_ref()
                .map(|n| n.gpu_name.clone())
                .unwrap_or_default(),
            gpu_pct,
            gpu_power_w: nvml_sample.as_ref().and_then(|s| s.power_w),
            gpu_temp_c: nvml_sample.as_ref().and_then(|s| s.temp_c),
            gpu_vram_used_bytes: nvml_sample.as_ref().and_then(|s| s.vram_used),
            gpu_vram_total_bytes: nvml_sample.as_ref().and_then(|s| s.vram_total),
            gpu_clock_mhz: nvml_sample.as_ref().and_then(|s| s.clock_mhz),
            gpu_fan_pct: nvml_sample.as_ref().and_then(|s| s.fan_pct),
            mem_pct,
            mem_used_bytes,
            mem_total_bytes,
            disk_read_bps: pdh_sample.as_ref().map(|p| p.disk_read_bps).unwrap_or(0),
            disk_write_bps: pdh_sample.as_ref().map(|p| p.disk_write_bps).unwrap_or(0),
            disk_active_pct: pdh_sample.as_ref().and_then(|p| p.disk_active_pct),
            net_down_bps: pdh_sample.as_ref().map(|p| p.net_down_bps).unwrap_or(0),
            net_up_bps: pdh_sample.as_ref().map(|p| p.net_up_bps).unwrap_or(0),
            uptime_secs,
            history: TelemetryHistory::default(),
        };

        if let Ok(mut g) = state.lock() {
            if self.demand.record_history {
                let bat_pct = g.battery.present.then_some(g.battery.percent as f32);
                self.history.record(&snap, bat_pct);
                snap.history = self.history.clone();
            }

            g.sys_cpu_pct = cpu_pct.map(|v| v.round() as u8).unwrap_or(0);
            g.sys_gpu_pct = gpu_pct.map(|v| v.round() as u8).unwrap_or(0);
            g.sys_mem_pct = mem_pct.map(|v| v.round() as u8).unwrap_or(0);
            g.sys_net_down_bps = snap.net_down_bps;
            g.sys_net_up_bps = snap.net_up_bps;
            g.telemetry = snap;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_cpu_power_meters_prefers_rapl_pkg_and_ignores_total_or_nan() {
        let meters = vec![
            ("_Total".to_string(), 99_000.0),
            ("RAPL_Package0_PP0".to_string(), 49_000.0),
            ("RAPL_Package0_PKG".to_string(), 56_350.0),
            ("RAPL_Package0_DRAM".to_string(), 3_000.0),
            ("CPU".to_string(), 12_000.0),
        ];
        assert!((parse_cpu_power_meters(&meters).unwrap() - 56.35).abs() < 0.01);

        let fallback_pp0 = vec![
            ("RAPL_Package0_PP0".to_string(), 24_500.0),
            ("RAPL_Package0_PKG".to_string(), f64::NAN),
        ];
        assert!((parse_cpu_power_meters(&fallback_pp0).unwrap() - 24.5).abs() < 0.01);

        let rails = vec![
            ("CPU_CLUSTER_0".to_string(), 4_000.0),
            ("CPU_CLUSTER_1".to_string(), 2_500.0),
            ("GPU".to_string(), 10_000.0),
        ];
        assert!((parse_cpu_power_meters(&rails).unwrap() - 6.5).abs() < 0.01);
    }

    #[test]
    fn clean_gpu_name_strips_vendor_marks() {
        assert_eq!(
            clean_gpu_name("NVIDIA GeForce RTX 4080 SUPER"),
            "RTX 4080 SUPER"
        );
        assert_eq!(
            clean_gpu_name("Intel(R) UHD Graphics 770"),
            "UHD Graphics 770"
        );
        assert_eq!(clean_gpu_name("AMD Radeon(TM) Graphics"), "AMD Radeon Graphics");
    }

    #[test]
    fn telemetry_history_caps_at_36_and_normalizes() {
        let mut hist = TelemetryHistory::default();
        let mut snap = TelemetrySnapshot::default();
        for i in 0..50 {
            snap.cpu_pct = Some((i * 2).min(100) as f32);
            snap.cpu_power_w = Some(130.0);
            snap.net_down_bps = 2_000_000;
            hist.record(&snap, Some(85.0));
        }
        assert_eq!(hist.cpu.len(), TELEMETRY_HISTORY_CAP);
        assert_eq!(hist.cpu_power.len(), TELEMETRY_HISTORY_CAP);
        assert_eq!(hist.net_rate.len(), TELEMETRY_HISTORY_CAP);
        assert_eq!(hist.battery.len(), TELEMETRY_HISTORY_CAP);
        assert!(hist.cpu.iter().all(|&v| (0.0..=1.0).contains(&v)));
    }

    #[test]
    fn telemetry_demand_skips_unused_sensors_and_pdh_gpu_when_nvml_present() {
        let mut cfg = Config::default();
        cfg.sys_monitor_layout = SysMonitorLayout::Figures;
        cfg.sys_monitor_metrics = vec![SysMonitorMetric::Cpu, SysMonitorMetric::Memory];
        let d = TelemetryDemand::from_config(&cfg, false, false);
        assert!(!d.need_cpu_power && !d.need_cpu_temp && !d.need_cpu_clock);
        assert!(!d.need_gpu_any && !d.need_disk && !d.need_net && !d.record_history);
        assert!(!d.needs_any_pdh(true));
        assert!(!d.needs_any_pdh(false));

        cfg.sys_monitor_metrics = vec![SysMonitorMetric::Gpu, SysMonitorMetric::GpuPower];
        let d_gpu = TelemetryDemand::from_config(&cfg, false, false);
        assert!(d_gpu.need_gpu_any);
        assert!(!d_gpu.needs_any_pdh(true));
        assert!(d_gpu.needs_any_pdh(false));

        cfg.sys_monitor_layout = SysMonitorLayout::Curves;
        let d_curves = TelemetryDemand::from_config(&cfg, false, false);
        assert!(d_curves.record_history);
    }

    #[test]
    fn nvml_reprobe_policy_handles_driver_loss_and_backoff() {
        assert!(!should_reprobe_nvml(true, 2, Some(Duration::from_secs(30))));
        assert!(!should_reprobe_nvml(true, 3, Some(Duration::from_secs(4))));
        assert!(should_reprobe_nvml(true, 3, Some(Duration::from_secs(5))));
        assert!(should_reprobe_nvml(true, 3, None));
        assert!(!should_reprobe_nvml(false, 0, Some(Duration::from_secs(9))));
        assert!(should_reprobe_nvml(false, 0, Some(Duration::from_secs(10))));
        assert!(should_reprobe_nvml(false, 0, None));
    }
}
