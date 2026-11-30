pub mod audio;
pub mod bluetooth;
pub mod brightness;
pub mod indexer;
mod media;
pub mod notifications;
pub mod updates;
pub mod wifi;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::native::WM_APP_STATE_UPDATED;

#[derive(Debug, Clone)]
pub struct AudioEndpointInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub is_input: bool,
    pub container_id: String,
}

#[derive(Debug, Clone)]
pub struct AppAudioSession {
    pub pid: u32,
    pub id: String,
    pub name: String,
    pub exe_path: String,
    pub is_active: bool,
    pub volume: f32,
    pub muted: bool,
    pub session_ids: Vec<String>,
    pub device_id: String,
    pub device_name: String,
    pub device_volume: f32,
    pub device_muted: bool,
    pub is_default_device: bool,
}

#[derive(Debug, Clone)]
pub struct BluetoothDeviceInfo {
    pub address: u64,
    pub name: String,
    pub connected: bool,
    pub is_audio: bool,
    pub device_class: u32,
    pub battery: Option<u8>,
    pub busy: bool,
    pub container_id: String,
    pub audio_connected: bool,
    pub has_music: bool,
    pub has_voice: bool,
    pub busy_connecting: bool,
}

#[derive(Debug, Clone)]
pub struct WifiNetworkInfo {
    pub ssid: String,
    pub signal: u32,
    pub secured: bool,
    pub connected: bool,
    pub is_saved: bool,
    pub profile_name: String,
}

#[derive(Debug, Clone)]
pub struct WifiSavedProfile {
    pub name: String,
    pub in_range: bool,
    pub connected: bool,
}

#[derive(Debug, Clone)]
pub struct MonitorBrightnessInfo {
    pub id: String,
    pub label: String,
    pub is_internal: bool,
    pub is_primary: bool,
    pub supported: bool,
    pub current: u32,
    pub min: u32,
    pub max: u32,
}

#[derive(Debug, Clone, Default)]
pub struct MediaInfo {
    pub active: bool,
    pub playing: bool,
    pub paused: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_name: String,
    pub timeline: Option<MediaTimeline>,
    pub artwork: Option<Arc<MediaArtwork>>,
    pub can_play_pause: bool,
    pub can_previous: bool,
    pub can_next: bool,
}

#[derive(Debug)]
pub struct MediaArtwork {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
pub struct MediaTimeline {
    pub duration_ms: u64,
    position_at_sample_ms: u64,
    sampled_at: Instant,
    playback_rate: Option<f64>,
}

impl MediaTimeline {
    pub fn new(
        duration_ms: u64,
        position_ms: u64,
        sampled_at: Instant,
        playback_rate: Option<f64>,
    ) -> Self {
        Self {
            duration_ms,
            position_at_sample_ms: position_ms.min(duration_ms),
            sampled_at,
            playback_rate: playback_rate.filter(|rate| rate.is_finite()),
        }
    }

    pub fn position_ms(&self, now: Instant) -> u64 {
        let elapsed_ms = now.saturating_duration_since(self.sampled_at).as_secs_f64() * 1000.0;
        let position = self.position_at_sample_ms as f64 + elapsed_ms * self.playback_rate.unwrap_or(0.0);
        position.clamp(0.0, self.duration_ms as f64) as u64
    }

    pub fn is_advancing(&self, now: Instant) -> bool {
        let rate = self.playback_rate.unwrap_or(0.0);
        let position = self.position_ms(now);
        (rate > 0.0 && position < self.duration_ms) || (rate < 0.0 && position > 0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PowerMode {
    Saver,
    #[default]
    Balanced,
    Performance,
}

#[derive(Debug, Clone)]
pub struct BatteryInfo {
    pub present: bool,
    pub percent: u8,
    pub charging: bool,
    pub ac_online: bool,
}

impl Default for BatteryInfo {
    fn default() -> Self {
        Self {
            present: false,
            percent: 100,
            charging: false,
            ac_online: true,
        }
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct NotificationItem {
    pub id: i64,
    pub raw_app_id: String,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub arrival_time: i64,
    pub launch: String,
    pub activation_type: String,
    pub action_uri: String,
    pub handler_type: String,
    pub tag: String,
    pub group: String,
    pub read: bool,
    pub pinned: bool,
    #[serde(default)]
    pub logo_image: String,
    #[serde(default)]
    pub logo_circle: bool,
    #[serde(default)]
    pub hero_image: String,
    #[serde(default)]
    pub inline_image: String,
}

#[derive(Debug, Clone, Default)]
pub struct SystemState {
    pub master_volume: f32,
    pub master_muted: bool,
    pub audio_available: bool,
    pub audio_outputs: Vec<AudioEndpointInfo>,
    pub audio_inputs: Vec<AudioEndpointInfo>,
    pub app_sessions: Vec<AppAudioSession>,

    pub bt_available: bool,
    pub bt_enabled: bool,
    pub bt_devices: Vec<BluetoothDeviceInfo>,
    pub bt_scanning: bool,
    pub bt_toggling: bool,

    pub wifi_available: bool,
    pub wifi_enabled: bool,
    pub wifi_ssid: String,
    pub wifi_signal: u32,
    pub wifi_networks: Vec<WifiNetworkInfo>,
    pub wifi_saved_profiles: Vec<WifiSavedProfile>,
    pub wifi_scanning: bool,
    pub wifi_toggling: bool,
    pub wifi_busy_ssid: Option<String>,
    pub wifi_disconnecting: bool,

    pub displays: Vec<MonitorBrightnessInfo>,
    pub media: MediaInfo,
    pub power_mode: PowerMode,
    pub battery: BatteryInfo,
    pub notifications: Vec<NotificationItem>,
    pub notification_history: Vec<NotificationItem>,
    pub unread_notifications: usize,
    pub sys_cpu_pct: u8,
    pub sys_gpu_pct: u8,
    pub sys_mem_pct: u8,
    pub sys_net_down_bps: u64,
    pub sys_net_up_bps: u64,
}

#[derive(PartialEq, Eq)]
struct ServiceMedSig {
    vol_pct: u16,
    muted: bool,
    bat_present: bool,
    bat_pct: u8,
    bat_chg: bool,
    ac_online: bool,
    unread_notif: usize,
    notif_len: usize,
    first_notif_id: i64,
    notif_hist_len: usize,
    notif_hist_pinned: usize,
}

fn service_med_sig(st: &SystemState) -> ServiceMedSig {
    ServiceMedSig {
        vol_pct: (st.master_volume * 100.0).round() as u16,
        muted: st.master_muted,
        bat_present: st.battery.present,
        bat_pct: st.battery.percent,
        bat_chg: st.battery.charging,
        ac_online: st.battery.ac_online,
        unread_notif: st.unread_notifications,
        notif_len: st.notifications.len(),
        first_notif_id: st.notifications.first().map(|n| n.id).unwrap_or(0),
        notif_hist_len: st.notification_history.len(),
        notif_hist_pinned: st.notification_history.iter().filter(|n| n.pinned).count(),
    }
}

fn service_slow_sig(
    st: &SystemState,
) -> (usize, bool, bool, usize, usize, bool, bool, u32, String, usize) {
    (
        st.app_sessions.len(),
        st.bt_available,
        st.bt_enabled,
        st.bt_devices.len(),
        st.bt_devices
            .iter()
            .filter(|d| d.connected || d.audio_connected)
            .count(),
        st.wifi_available,
        st.wifi_enabled,
        st.wifi_signal,
        st.wifi_ssid.clone(),
        st.wifi_networks.len(),
    )
}

#[derive(Debug, Clone)]
pub enum ServiceCmd {
    RefreshAll,
    RefreshBluetooth,
    ScanBluetooth,
    RefreshWifi,
    RefreshAudio,
    RefreshBrightness,
    RefreshNotifications,
    SetTelemetryInterval(u32),
    SetTelemetryActive(bool),
    SetQuickSettingsOpen(bool),
    SetMasterVolume(f32),
    ToggleMute,
    SetDefaultAudio(String, bool),
    SetAppVolume(String, f32),
    ToggleAppMute(String),
    ToggleBluetoothRadio(bool),
    ToggleBluetoothAudioDevice(u64, bool),
    ScanWifi,
    ToggleWifiRadio(bool),
    ConnectWifi(String),
    DisconnectWifi,
    SetBrightness(String, u32),
    CyclePowerMode,
    MediaPlayPause,
    MediaNext,
    MediaPrev,
    DismissNotification(i64),
    DismissAppNotifications(String),
    DisableAppNotifications(String),
    SetAppHighPriority(String),
    ClearNotifications,
    DeleteHistoryNotification(i64),
    ClearNotificationHistory,
    TogglePinNotification(i64),
    Shutdown,
}

struct ActiveHubStop {
    id: u64,
    tx: Sender<ServiceCmd>,
    shutdown_flag: Arc<AtomicBool>,
    bright_pending: Arc<(Mutex<(HashMap<String, u32>, bool)>, Condvar)>,
    notify_raw: Arc<std::sync::atomic::AtomicIsize>,
}

static ACTIVE_HUB_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static ACTIVE_HUBS: Mutex<Vec<ActiveHubStop>> = Mutex::new(Vec::new());

pub fn stop_all_service_delivery() {
    if let Ok(g) = ACTIVE_HUBS.lock() {
        for h in g.iter() {
            h.notify_raw.store(0, Ordering::Release);
            h.shutdown_flag.store(true, Ordering::Release);
            let _ = h.tx.send(ServiceCmd::Shutdown);
            let (lock, cv) = &*h.bright_pending;
            if let Ok(mut bg) = lock.lock() {
                bg.1 = true;
                cv.notify_all();
            }
        }
    }
}

pub struct ServiceHub {
    hub_id: u64,
    pub state: Arc<Mutex<SystemState>>,
    tx: Sender<ServiceCmd>,
    ready: Arc<AtomicBool>,
    shutdown_flag: Arc<AtomicBool>,
    bright_pending: Arc<(Mutex<(HashMap<String, u32>, bool)>, Condvar)>,
    notify_raw: Arc<std::sync::atomic::AtomicIsize>,
    svc_thread: Option<std::thread::JoinHandle<()>>,
    bright_thread: Option<std::thread::JoinHandle<()>>,
}

pub(crate) fn post_update_hwnd(notify_raw: isize) {
    if notify_raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(notify_raw as *mut _),
                WM_APP_STATE_UPDATED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// Coalesces consecutive high-frequency slider commands (master volume / app volume)
/// to latest-value-wins while preserving ordering of all other commands.
pub fn coalesce_slider_commands(cmd: ServiceCmd, rx: &mpsc::Receiver<ServiceCmd>, queue: &mut VecDeque<ServiceCmd>) -> ServiceCmd {
    let mut cur = cmd;
    while let Ok(next) = rx.try_recv() {
        match (&cur, &next) {
            (ServiceCmd::SetMasterVolume(_), ServiceCmd::SetMasterVolume(_)) => {
                cur = next;
            }
            (ServiceCmd::SetAppVolume(id1, _), ServiceCmd::SetAppVolume(id2, _)) if id1 == id2 => {
                cur = next;
            }
            _ => {
                queue.push_back(next);
            }
        }
    }
    cur
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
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
type FnPdhAddEnglishCounterW = unsafe extern "system" fn(isize, *const u16, usize, *mut isize) -> i32;
type FnPdhCollectQueryData = unsafe extern "system" fn(isize) -> i32;
type FnPdhGetFormattedCounterArrayW =
    unsafe extern "system" fn(isize, u32, *mut u32, *mut u32, *mut PdhFmtCounterValueItemW) -> i32;

struct PdhSampler {
    query: isize,
    net_recv: isize,
    net_sent: isize,
    gpu_util: isize,
    collect: FnPdhCollectQueryData,
    get_array: FnPdhGetFormattedCounterArrayW,
    close: FnPdhCloseQuery,
}

impl PdhSampler {
    fn new() -> Option<Self> {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        unsafe {
            let name = crate::native::to_wide("pdh.dll");
            let hmod = LoadLibraryW(windows::core::PCWSTR(name.as_ptr())).ok()?;
            macro_rules! load {
                ($sym:expr, $ty:ty) => {{
                    let p = GetProcAddress(hmod, windows::core::PCSTR(concat!($sym, "\0").as_ptr()));
                    p.map(|f| std::mem::transmute::<_, $ty>(f))
                }};
            }
            let open_q = load!("PdhOpenQueryW", FnPdhOpenQueryW)?;
            let close_q = load!("PdhCloseQuery", FnPdhCloseQuery)?;
            let add_c = load!("PdhAddEnglishCounterW", FnPdhAddEnglishCounterW)?;
            let collect = load!("PdhCollectQueryData", FnPdhCollectQueryData)?;
            let get_array = load!("PdhGetFormattedCounterArrayW", FnPdhGetFormattedCounterArrayW)?;

            let mut query = 0isize;
            if open_q(std::ptr::null(), 0, &mut query) != 0 || query == 0 {
                return None;
            }
            let mut net_recv = 0isize;
            let mut net_sent = 0isize;
            let mut gpu_util = 0isize;
            let p_recv = crate::native::to_wide("\\Network Interface(*)\\Bytes Received/sec");
            let p_sent = crate::native::to_wide("\\Network Interface(*)\\Bytes Sent/sec");
            let p_gpu = crate::native::to_wide("\\GPU Engine(*)\\Utilization Percentage");
            let _ = add_c(query, p_recv.as_ptr(), 0, &mut net_recv);
            let _ = add_c(query, p_sent.as_ptr(), 0, &mut net_sent);
            let _ = add_c(query, p_gpu.as_ptr(), 0, &mut gpu_util);
            let _ = collect(query);
            Some(Self {
                query,
                net_recv,
                net_sent,
                gpu_util,
                collect,
                get_array,
                close: close_q,
            })
        }
    }

    fn read_sum(get_array: FnPdhGetFormattedCounterArrayW, counter: isize, skip_loopback: bool) -> f64 {
        if counter == 0 {
            return 0.0;
        }
        const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
        const PDH_MORE_DATA: i32 = -2147481646; // 0x800007D2
        unsafe {
            let mut buf_sz = 0u32;
            let mut item_cnt = 0u32;
            let st = get_array(counter, PDH_FMT_DOUBLE, &mut buf_sz, &mut item_cnt, std::ptr::null_mut());
            if st != PDH_MORE_DATA || buf_sz == 0 || buf_sz > 2 * 1024 * 1024 {
                return 0.0;
            }
            let mut buf = vec![0u8; buf_sz as usize];
            let items_ptr = buf.as_mut_ptr() as *mut PdhFmtCounterValueItemW;
            if get_array(counter, PDH_FMT_DOUBLE, &mut buf_sz, &mut item_cnt, items_ptr) != 0 {
                return 0.0;
            }
            let max_items = buf.len() / std::mem::size_of::<PdhFmtCounterValueItemW>();
            let items = std::slice::from_raw_parts(items_ptr, (item_cnt as usize).min(max_items));
            let mut sum = 0.0f64;
            for it in items {
                if it.fmt_value.c_status == 0 && it.fmt_value.double_val.is_finite() && it.fmt_value.double_val > 0.0 {
                    if skip_loopback && !it.sz_name.is_null() {
                        let mut len = 0usize;
                        while len < 160 && *it.sz_name.add(len) != 0 {
                            len += 1;
                        }
                        let name = String::from_utf16_lossy(std::slice::from_raw_parts(it.sz_name, len));
                        if name.to_ascii_lowercase().contains("loopback") {
                            continue;
                        }
                    }
                    sum += it.fmt_value.double_val;
                }
            }
            sum
        }
    }

    fn sample(&self) -> (u8, u64, u64) {
        unsafe {
            if (self.collect)(self.query) != 0 {
                return (0, 0, 0);
            }
            let down = Self::read_sum(self.get_array, self.net_recv, true).max(0.0) as u64;
            let up = Self::read_sum(self.get_array, self.net_sent, true).max(0.0) as u64;
            let gpu = Self::read_sum(self.get_array, self.gpu_util, false).clamp(0.0, 100.0).round() as u8;
            (gpu, down, up)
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

struct SysTelemetrySampler {
    previous_cpu_times: Option<(u64, u64, u64)>,
    pdh: Option<PdhSampler>,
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
        Some((Self::ft_to_u64(idle), Self::ft_to_u64(kernel), Self::ft_to_u64(user)))
    }

    fn new() -> Self {
        Self {
            previous_cpu_times: Self::cpu_times(),
            pdh: PdhSampler::new(),
        }
    }

    fn prime_after_pause(&mut self) {
        self.previous_cpu_times = Self::cpu_times();
        if let Some(pdh) = &self.pdh {
            unsafe {
                let _ = (pdh.collect)(pdh.query);
            }
        }
    }

    fn refresh(&mut self, state: &Arc<Mutex<SystemState>>) {
        let cpu_pct = Self::cpu_times().and_then(|(idle, kernel, user)| {
            let (prev_idle, prev_kernel, prev_user) =
                self.previous_cpu_times.replace((idle, kernel, user))?;
            let elapsed = kernel.saturating_sub(prev_kernel) + user.saturating_sub(prev_user);
            let idle = idle.saturating_sub(prev_idle);
            (elapsed > 0).then(|| {
                ((elapsed.saturating_sub(idle) as f64 / elapsed as f64) * 100.0).round() as u8
            })
        }).unwrap_or(0);
        let (gpu, down, up) = self.pdh.as_ref().map(|p| p.sample()).unwrap_or((0, 0, 0));
        let mut mem_ex = windows::Win32::System::SystemInformation::MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<windows::Win32::System::SystemInformation::MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let mem_pct = unsafe {
            if windows::Win32::System::SystemInformation::GlobalMemoryStatusEx(&mut mem_ex).is_ok() {
                mem_ex.dwMemoryLoad.min(100) as u8
            } else {
                0
            }
        };
        if let Ok(mut g) = state.lock() {
            g.sys_cpu_pct = cpu_pct;
            g.sys_gpu_pct = gpu;
            g.sys_mem_pct = mem_pct;
            g.sys_net_down_bps = down;
            g.sys_net_up_bps = up;
        }
    }
}

impl ServiceHub {
    pub fn start(notify_hwnd: Option<HWND>, telemetry_active: bool) -> Self {
        let state = Arc::new(Mutex::new(SystemState::default()));
        let ready = Arc::new(AtomicBool::new(false));
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<ServiceCmd>();
        let state_bg = Arc::clone(&state);
        let ready_bg = Arc::clone(&ready);
        let shutdown_bg = Arc::clone(&shutdown_flag);
        let notify_raw_arc = Arc::new(std::sync::atomic::AtomicIsize::new(
            notify_hwnd.map(|h| h.0 as isize).unwrap_or(0),
        ));
        let notify_bg = Arc::clone(&notify_raw_arc);
        let tx_clone = tx.clone();
        let media = media::MediaWorker::start(
            Arc::clone(&state),
            Arc::clone(&notify_raw_arc),
            Arc::clone(&shutdown_flag),
        );
        media.refresh();

        // Dedicated non-blocking brightness writer (latest-value-wins per display id)
        let bright_pending: Arc<(Mutex<(HashMap<String, u32>, bool)>, Condvar)> =
            Arc::new((Mutex::new((HashMap::new(), false)), Condvar::new()));
        let bright_worker = Arc::clone(&bright_pending);
        let state_bright = Arc::clone(&state);
        let notify_bright = Arc::clone(&notify_raw_arc);
        let shutdown_bright = Arc::clone(&shutdown_flag);
        let bright_thread = std::thread::Builder::new()
            .name("fluentbar-brightness".into())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                loop {
                    let batch: HashMap<String, u32> = {
                        let (lock, cv) = &*bright_worker;
                        let Ok(mut guard) = lock.lock() else {
                            break;
                        };
                        while guard.0.is_empty() && !guard.1 && !shutdown_bright.load(Ordering::Acquire) {
                            guard = cv.wait(guard).unwrap_or_else(|p| p.into_inner());
                        }
                        if (guard.1 || shutdown_bright.load(Ordering::Acquire)) && guard.0.is_empty() {
                            break;
                        }
                        std::mem::take(&mut guard.0)
                    };
                    if shutdown_bright.load(Ordering::Acquire) {
                        break;
                    }
                    let hints: HashMap<String, (u32, u32)> = state_bright
                        .lock()
                        .map(|g| g.displays.iter().map(|d| (d.id.clone(), (d.min, d.max))).collect())
                        .unwrap_or_default();
                    for (id, val) in batch {
                        let (mn, mx) = hints.get(&id).copied().unwrap_or((0, 0));
                        brightness::set_brightness_fast(&state_bright, &id, val, mn, mx);
                    }
                    post_update_hwnd(notify_bright.load(Ordering::Acquire));
                }
                CoUninitialize();
            })
            .ok();

        let bright_bg = Arc::clone(&bright_pending);
        let svc_thread = std::thread::Builder::new()
            .name("fluentbar-services".into())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

                let post_update = || post_update_hwnd(notify_bg.load(Ordering::Acquire));
                let mut telemetry_active = telemetry_active;
                let mut telemetry = telemetry_active.then(SysTelemetrySampler::new);

                // Initial progressive snapshot
                audio::refresh(&state_bg);
                post_update();
                notifications::refresh(&state_bg);
                post_update();
                brightness::refresh(&state_bg);
                post_update();
                bluetooth::refresh(&state_bg);
                bluetooth::reconcile_state_audio(&state_bg);
                post_update();
                wifi::refresh(&state_bg);
                post_update();
                if let Some(sampler) = telemetry.as_mut() {
                    sampler.refresh(&state_bg);
                }
                post_update();
                ready_bg.store(true, Ordering::Release);

                // Register live Core Audio endpoint & master volume callbacks (unless shutting down)
                let audio_notif = if shutdown_bg.load(Ordering::Acquire) {
                    None
                } else {
                    audio::register_notifications(tx_clone.clone())
                };
                let mut vol_sub = audio::subscribe_master_volume(
                    Arc::clone(&state_bg),
                    Arc::clone(&notify_bg),
                    Arc::clone(&shutdown_bg),
                );

                let mut telemetry_interval = Duration::from_millis(1000);
                let mut qs_open = false;
                let mut last_slow_poll = std::time::Instant::now();
                let mut last_med_poll = std::time::Instant::now();
                let mut last_media_poll = std::time::Instant::now();
                let mut backlog: VecDeque<ServiceCmd> = VecDeque::new();
                loop {
                    if shutdown_bg.load(Ordering::Acquire) {
                        break;
                    }
                    let next_cmd = if let Some(c) = backlog.pop_front() {
                        Ok(c)
                    } else {
                        let med_interval = Duration::from_secs(2);
                        let slow_interval = if qs_open {
                            Duration::from_secs(6)
                        } else {
                            Duration::from_secs(15)
                        };
                        let med_rem = med_interval.saturating_sub(last_med_poll.elapsed());
                        let slow_rem = slow_interval.saturating_sub(last_slow_poll.elapsed());
                        let wait_dur = compute_service_wait_timeout(
                            telemetry_active,
                            telemetry_interval,
                            med_rem,
                            slow_rem,
                        );
                        rx.recv_timeout(wait_dur)
                    };
                    if shutdown_bg.load(Ordering::Acquire) {
                        break;
                    }
                    match next_cmd {
                        Ok(ServiceCmd::Shutdown) => break,
                        Ok(raw_cmd) => {
                            let cmd = coalesce_slider_commands(raw_cmd, &rx, &mut backlog);
                            match cmd {
                            ServiceCmd::Shutdown => break,
                            ServiceCmd::RefreshAll => {
                                audio::refresh(&state_bg);
                                let cur_id = audio::current_default_render_id();
                                if !shutdown_bg.load(Ordering::Acquire)
                                    && !cur_id.is_empty()
                                    && vol_sub.as_ref().map(|s| s.device_id != cur_id).unwrap_or(true)
                                {
                                    vol_sub = audio::subscribe_master_volume(
                                        Arc::clone(&state_bg),
                                        Arc::clone(&notify_bg),
                                        Arc::clone(&shutdown_bg),
                                    );
                                }
                                bluetooth::refresh(&state_bg);
                                bluetooth::reconcile_state_audio(&state_bg);
                                wifi::refresh(&state_bg);
                                brightness::refresh(&state_bg);
                                notifications::refresh(&state_bg);
                                post_update();
                            }
                            ServiceCmd::RefreshBluetooth => {
                                bluetooth::refresh(&state_bg);
                                bluetooth::reconcile_state_audio(&state_bg);
                                post_update();
                            }
                            ServiceCmd::ScanBluetooth => {
                                let already = state_bg.lock().map(|g| g.bt_scanning).unwrap_or(false);
                                if !already {
                                    if let Ok(mut g) = state_bg.lock() {
                                        g.bt_scanning = true;
                                    }
                                    post_update();
                                    let st_w = Arc::clone(&state_bg);
                                    let nb_w = Arc::clone(&notify_bg);
                                    std::thread::spawn(move || {
                                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                                        bluetooth::refresh_with_scan(&st_w);
                                        audio::refresh(&st_w);
                                        bluetooth::reconcile_state_audio(&st_w);
                                        if let Ok(mut g) = st_w.lock() {
                                            g.bt_scanning = false;
                                        }
                                        post_update_hwnd(nb_w.load(Ordering::Acquire));
                                        CoUninitialize();
                                    });
                                }
                            }
                            ServiceCmd::RefreshWifi => {
                                wifi::refresh(&state_bg);
                                post_update();
                            }
                            ServiceCmd::RefreshAudio => {
                                audio::refresh(&state_bg);
                                bluetooth::reconcile_state_audio(&state_bg);
                                let cur_id = audio::current_default_render_id();
                                if !shutdown_bg.load(Ordering::Acquire)
                                    && !cur_id.is_empty()
                                    && vol_sub.as_ref().map(|s| s.device_id != cur_id).unwrap_or(true)
                                {
                                    vol_sub = audio::subscribe_master_volume(
                                        Arc::clone(&state_bg),
                                        Arc::clone(&notify_bg),
                                        Arc::clone(&shutdown_bg),
                                    );
                                }
                                post_update();
                            }
                            ServiceCmd::RefreshBrightness => {
                                brightness::refresh(&state_bg);
                                post_update();
                            }
                            ServiceCmd::RefreshNotifications => {
                                notifications::refresh(&state_bg);
                                post_update();
                            }
                            ServiceCmd::SetTelemetryInterval(ms) => {
                                telemetry_interval = Duration::from_millis(ms.clamp(500, 5000) as u64);
                            }
                            ServiceCmd::SetTelemetryActive(active) => {
                                if active && !telemetry_active {
                                    if let Some(sampler) = telemetry.as_mut() {
                                        sampler.prime_after_pause();
                                    } else {
                                        telemetry = Some(SysTelemetrySampler::new());
                                    }
                                }
                                telemetry_active = active;
                            }
                            ServiceCmd::SetQuickSettingsOpen(open) => {
                                let just_opened = open && !qs_open;
                                qs_open = open;
                                media.set_visible(open);
                                if just_opened {
                                    media.refresh();
                                    last_media_poll = std::time::Instant::now();
                                    let prev_slow = state_bg.lock().ok().map(|st| service_slow_sig(&st));
                                    audio::refresh_sessions_only(&state_bg);
                                    let next_slow = state_bg.lock().ok().map(|st| service_slow_sig(&st));
                                    if prev_slow != next_slow {
                                        post_update();
                                    }
                                }
                            }
                            ServiceCmd::SetMasterVolume(v) => {
                                audio::set_master_volume(&state_bg, v);
                                post_update();
                            }
                            ServiceCmd::ToggleMute => {
                                audio::toggle_mute(&state_bg);
                                post_update();
                            }
                            ServiceCmd::SetDefaultAudio(id, is_input) => {
                                audio::set_default_device(&id, is_input);
                                audio::refresh(&state_bg);
                                bluetooth::reconcile_state_audio(&state_bg);
                                vol_sub = audio::subscribe_master_volume(
                                    Arc::clone(&state_bg),
                                    Arc::clone(&notify_bg),
                                    Arc::clone(&shutdown_bg),
                                );
                                post_update();
                            }
                            ServiceCmd::SetAppVolume(id, v) => {
                                audio::set_app_volume(&state_bg, &id, v);
                                post_update();
                            }
                            ServiceCmd::ToggleAppMute(id) => {
                                audio::toggle_app_mute(&state_bg, &id);
                                post_update();
                            }
                            ServiceCmd::ToggleBluetoothRadio(on) => {
                                let already = state_bg.lock().map(|g| g.bt_toggling).unwrap_or(false);
                                if !already {
                                    if let Ok(mut g) = state_bg.lock() {
                                        g.bt_toggling = true;
                                    }
                                    post_update();
                                    let st_w = Arc::clone(&state_bg);
                                    let nb_w = Arc::clone(&notify_bg);
                                    std::thread::spawn(move || {
                                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                                        bluetooth::set_radio_power(on);
                                        for _ in 0..4 {
                                            std::thread::sleep(Duration::from_millis(350));
                                            bluetooth::refresh(&st_w);
                                            if st_w.lock().map(|g| g.bt_enabled == on).unwrap_or(false) {
                                                break;
                                            }
                                        }
                                        audio::refresh(&st_w);
                                        bluetooth::reconcile_state_audio(&st_w);
                                        if let Ok(mut g) = st_w.lock() {
                                            g.bt_toggling = false;
                                        }
                                        post_update_hwnd(nb_w.load(Ordering::Acquire));
                                        CoUninitialize();
                                    });
                                }
                            }
                            ServiceCmd::ToggleBluetoothAudioDevice(addr, connect) => {
                                let dev_meta = state_bg.lock().ok().and_then(|mut g| {
                                    let d = g.bt_devices.iter_mut().find(|d| d.address == addr)?;
                                    if d.busy {
                                        return None;
                                    }
                                    d.busy = true;
                                    d.busy_connecting = connect;
                                    Some((d.name.clone(), d.container_id.clone(), d.is_audio))
                                });
                                if let Some((name, cid, is_audio)) = dev_meta {
                                    post_update();
                                    let st_w = Arc::clone(&state_bg);
                                    let nb_w = Arc::clone(&notify_bg);
                                    std::thread::spawn(move || {
                                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                                        let _ok = bluetooth::perform_connection_toggle(
                                            addr, &name, &cid, is_audio, connect,
                                        );
                                        for wait_ms in [400u64, 600, 800, 1000, 1200] {
                                            std::thread::sleep(Duration::from_millis(wait_ms));
                                            audio::refresh(&st_w);
                                            bluetooth::refresh(&st_w);
                                            bluetooth::reconcile_state_audio(&st_w);
                                            post_update_hwnd(nb_w.load(Ordering::Acquire));
                                            let reached = st_w
                                                .lock()
                                                .ok()
                                                .and_then(|g| {
                                                    g.bt_devices.iter().find(|d| d.address == addr).map(|d| {
                                                        if is_audio {
                                                            if connect {
                                                                d.audio_connected
                                                            } else {
                                                                !d.audio_connected && !d.connected
                                                            }
                                                        } else {
                                                            d.connected == connect
                                                        }
                                                    })
                                                })
                                                .unwrap_or(false);
                                            if reached {
                                                break;
                                            }
                                        }
                                        if let Ok(mut g) = st_w.lock() {
                                            for d in &mut g.bt_devices {
                                                if d.address == addr {
                                                    d.busy = false;
                                                }
                                            }
                                        }
                                        audio::refresh(&st_w);
                                        bluetooth::refresh(&st_w);
                                        bluetooth::reconcile_state_audio(&st_w);
                                        post_update_hwnd(nb_w.load(Ordering::Acquire));
                                        CoUninitialize();
                                    });
                                }
                            }
                            ServiceCmd::ScanWifi => {
                                let already = state_bg.lock().map(|g| g.wifi_scanning).unwrap_or(false);
                                if !already {
                                    if let Ok(mut g) = state_bg.lock() {
                                        g.wifi_scanning = true;
                                    }
                                    post_update();
                                    let st_w = Arc::clone(&state_bg);
                                    let nb_w = Arc::clone(&notify_bg);
                                    std::thread::spawn(move || {
                                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                                        wifi::trigger_scan();
                                        std::thread::sleep(Duration::from_millis(1400));
                                        wifi::refresh(&st_w);
                                        if let Ok(mut g) = st_w.lock() {
                                            g.wifi_scanning = false;
                                        }
                                        post_update_hwnd(nb_w.load(Ordering::Acquire));
                                        CoUninitialize();
                                    });
                                }
                            }
                            ServiceCmd::ToggleWifiRadio(on) => {
                                let already = state_bg.lock().map(|g| g.wifi_toggling).unwrap_or(false);
                                if !already {
                                    if let Ok(mut g) = state_bg.lock() {
                                        g.wifi_toggling = true;
                                    }
                                    post_update();
                                    let st_w = Arc::clone(&state_bg);
                                    let nb_w = Arc::clone(&notify_bg);
                                    std::thread::spawn(move || {
                                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                                        wifi::set_radio_power(on);
                                        for _ in 0..4 {
                                            std::thread::sleep(Duration::from_millis(400));
                                            wifi::refresh(&st_w);
                                            if st_w.lock().map(|g| g.wifi_enabled == on).unwrap_or(false) {
                                                break;
                                            }
                                        }
                                        if let Ok(mut g) = st_w.lock() {
                                            g.wifi_toggling = false;
                                        }
                                        post_update_hwnd(nb_w.load(Ordering::Acquire));
                                        CoUninitialize();
                                    });
                                }
                            }
                            ServiceCmd::ConnectWifi(ssid) => {
                                if let Ok(mut g) = state_bg.lock() {
                                    g.wifi_busy_ssid = Some(ssid.clone());
                                    g.wifi_disconnecting = false;
                                }
                                post_update();
                                let st_w = Arc::clone(&state_bg);
                                let nb_w = Arc::clone(&notify_bg);
                                std::thread::spawn(move || {
                                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                                    if !wifi::connect_ssid(&ssid) {
                                        if let Ok(mut g) = st_w.lock() {
                                            g.wifi_busy_ssid = None;
                                        }
                                        post_update_hwnd(nb_w.load(Ordering::Acquire));
                                        crate::native::shell_open("ms-settings:network-wifi", None);
                                    } else {
                                        for _ in 0..8 {
                                            std::thread::sleep(Duration::from_millis(500));
                                            wifi::refresh(&st_w);
                                            post_update_hwnd(nb_w.load(Ordering::Acquire));
                                            let connected = st_w
                                                .lock()
                                                .map(|g| g.wifi_ssid == ssid)
                                                .unwrap_or(false);
                                            if connected {
                                                break;
                                            }
                                        }
                                        if let Ok(mut g) = st_w.lock() {
                                            g.wifi_busy_ssid = None;
                                        }
                                        wifi::refresh(&st_w);
                                        post_update_hwnd(nb_w.load(Ordering::Acquire));
                                    }
                                    CoUninitialize();
                                });
                            }
                            ServiceCmd::DisconnectWifi => {
                                if let Ok(mut g) = state_bg.lock() {
                                    g.wifi_disconnecting = true;
                                    g.wifi_busy_ssid = None;
                                }
                                post_update();
                                let st_w = Arc::clone(&state_bg);
                                let nb_w = Arc::clone(&notify_bg);
                                std::thread::spawn(move || {
                                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                                    wifi::disconnect();
                                    for _ in 0..5 {
                                        std::thread::sleep(Duration::from_millis(300));
                                        wifi::refresh(&st_w);
                                        if st_w.lock().map(|g| g.wifi_ssid.is_empty()).unwrap_or(false) {
                                            break;
                                        }
                                    }
                                    if let Ok(mut g) = st_w.lock() {
                                        g.wifi_disconnecting = false;
                                    }
                                    post_update_hwnd(nb_w.load(Ordering::Acquire));
                                    CoUninitialize();
                                });
                            }
                            ServiceCmd::SetBrightness(id, val) => {
                                if let Ok(mut g) = state_bg.lock() {
                                    if let Some(d) = g.displays.iter_mut().find(|d| d.id == id && d.supported) {
                                        d.current = val.min(100);
                                    }
                                }
                                let (lock, cv) = &*bright_bg;
                                if let Ok(mut g) = lock.lock() {
                                    g.0.insert(id, val);
                                    cv.notify_one();
                                }
                            }
                            ServiceCmd::CyclePowerMode => {
                                wifi::cycle_power_mode(&state_bg);
                                post_update();
                            }
                            ServiceCmd::MediaPlayPause => {
                                media.command(media::MediaCommand::PlayPause);
                            }
                            ServiceCmd::MediaNext => {
                                media.command(media::MediaCommand::Next);
                            }
                            ServiceCmd::MediaPrev => {
                                media.command(media::MediaCommand::Previous);
                            }
                            ServiceCmd::DismissNotification(id) => {
                                notifications::dismiss(&state_bg, id);
                                post_update();
                            }
                            ServiceCmd::DismissAppNotifications(app_id) => {
                                notifications::dismiss_app(&state_bg, &app_id);
                                post_update();
                            }
                            ServiceCmd::DisableAppNotifications(app_id) => {
                                notifications::disable_app_notifications(&app_id);
                                notifications::dismiss_app(&state_bg, &app_id);
                                post_update();
                            }
                            ServiceCmd::SetAppHighPriority(app_id) => {
                                notifications::set_app_high_priority(&app_id);
                            }
                            ServiceCmd::ClearNotifications => {
                                notifications::clear_all(&state_bg);
                                post_update();
                            }
                            ServiceCmd::DeleteHistoryNotification(id) => {
                                notifications::delete_history_item(&state_bg, id);
                                post_update();
                            }
                            ServiceCmd::ClearNotificationHistory => {
                                notifications::clear_history(&state_bg);
                                post_update();
                            }
                            ServiceCmd::TogglePinNotification(id) => {
                                notifications::toggle_pin(&state_bg, id);
                                post_update();
                            }
                        }
                        },
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            // Lightweight background refresh for telemetry, battery, media, notifications
                            let mut updated = false;
                            if telemetry_active {
                                if let Some(sampler) = telemetry.as_mut() {
                                    sampler.refresh(&state_bg);
                                    updated = true;
                                }
                            }
                            if last_med_poll.elapsed() >= std::time::Duration::from_secs(2) {
                                let prev_sig = state_bg.lock().ok().map(|st| service_med_sig(&st));
                                wifi::refresh_battery(&state_bg);
                                let media_period = if qs_open {
                                    std::time::Duration::from_secs(4)
                                } else {
                                    std::time::Duration::from_secs(30)
                                };
                                if last_media_poll.elapsed() >= media_period {
                                    media.refresh();
                                    last_media_poll = std::time::Instant::now();
                                }
                                notifications::refresh(&state_bg);
                                last_med_poll = std::time::Instant::now();
                                let next_sig = state_bg.lock().ok().map(|st| service_med_sig(&st));
                                if prev_sig != next_sig {
                                    updated = true;
                                }
                            }
                            let slow_period = if qs_open {
                                std::time::Duration::from_secs(6)
                            } else {
                                std::time::Duration::from_secs(15)
                            };
                            if last_slow_poll.elapsed() >= slow_period {
                                let prev_sig = state_bg.lock().ok().map(|st| service_slow_sig(&st));
                                if qs_open {
                                    audio::refresh_sessions_only(&state_bg);
                                }
                                bluetooth::refresh(&state_bg);
                                bluetooth::reconcile_state_audio(&state_bg);
                                wifi::refresh_status_only(&state_bg);
                                last_slow_poll = std::time::Instant::now();
                                let next_sig = state_bg.lock().ok().map(|st| service_slow_sig(&st));
                                if prev_sig != next_sig {
                                    updated = true;
                                }
                            }
                            if updated {
                                post_update();
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            break;
                        }
                    }
                }
                drop(vol_sub);
                drop(audio_notif);
                let (lock, cv) = &*bright_bg;
                if let Ok(mut g) = lock.lock() {
                    g.1 = true;
                    cv.notify_all();
                }
                CoUninitialize();
            })
            .ok();

        let hub_id = ACTIVE_HUB_COUNTER.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut g) = ACTIVE_HUBS.lock() {
            g.push(ActiveHubStop {
                id: hub_id,
                tx: tx.clone(),
                shutdown_flag: Arc::clone(&shutdown_flag),
                bright_pending: Arc::clone(&bright_pending),
                notify_raw: Arc::clone(&notify_raw_arc),
            });
        }

        Self {
            hub_id,
            state,
            tx,
            ready,
            shutdown_flag,
            bright_pending,
            notify_raw: notify_raw_arc,
            svc_thread,
            bright_thread,
        }
    }

    pub fn wait_initial_ready(&self, timeout: Duration) {
        let start = Instant::now();
        while !self.ready.load(Ordering::Acquire) && start.elapsed() < timeout {
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn send(&self, cmd: ServiceCmd) {
        if !self.shutdown_flag.load(Ordering::Acquire) {
            let _ = self.tx.send(cmd);
        }
    }

    pub fn dismiss_notification_now(&self, id: i64) {
        notifications::dismiss_in_memory(&self.state, id);
        self.send(ServiceCmd::DismissNotification(id));
    }

    pub fn delete_history_notification_now(&self, id: i64) {
        notifications::delete_history_in_memory(&self.state, id);
        self.send(ServiceCmd::DeleteHistoryNotification(id));
    }

    pub fn clear_notification_history_now(&self) {
        notifications::clear_history_in_memory(&self.state);
        self.send(ServiceCmd::ClearNotificationHistory);
    }

    pub fn toggle_pin_notification_now(&self, id: i64) {
        notifications::toggle_pin_in_memory(&self.state, id);
        self.send(ServiceCmd::TogglePinNotification(id));
    }

    pub fn snapshot(&self) -> SystemState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn stop_delivery(&self) {
        self.notify_raw.store(0, Ordering::Release);
        self.shutdown_flag.store(true, Ordering::Release);
        let _ = self.tx.send(ServiceCmd::Shutdown);
        let (lock, cv) = &*self.bright_pending;
        if let Ok(mut g) = lock.lock() {
            g.1 = true;
            cv.notify_all();
        }
    }

    pub fn shutdown(&mut self) {
        self.stop_delivery();
        let deadline = Instant::now() + Duration::from_millis(350);
        if let Some(h) = self.svc_thread.take() {
            while !h.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if h.is_finished() {
                let _ = h.join();
            } else {
                eprintln!("[FluentBar] ServiceHub svc_thread did not exit within 350ms shutdown budget");
            }
        }
        if let Some(h) = self.bright_thread.take() {
            while !h.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if h.is_finished() {
                let _ = h.join();
            } else {
                eprintln!("[FluentBar] ServiceHub bright_thread did not exit within 350ms shutdown budget");
            }
        }
    }
}

impl Drop for ServiceHub {
    fn drop(&mut self) {
        self.shutdown();
        if let Ok(mut g) = ACTIVE_HUBS.lock() {
            g.retain(|h| h.id != self.hub_id);
        }
    }
}

pub(crate) fn compute_service_wait_timeout(
    telemetry_active: bool,
    telemetry_interval: Duration,
    med_remaining: Duration,
    slow_remaining: Duration,
) -> Duration {
    let next_poll = med_remaining.min(slow_remaining);
    if telemetry_active {
        telemetry_interval.min(next_poll).max(Duration::from_millis(100))
    } else {
        next_poll.max(Duration::from_millis(200))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesce_slider_commands_keeps_latest_volume_and_preserves_others() {
        let (tx, rx) = mpsc::channel();
        tx.send(ServiceCmd::SetMasterVolume(0.2)).unwrap();
        tx.send(ServiceCmd::SetMasterVolume(0.5)).unwrap();
        tx.send(ServiceCmd::RefreshAudio).unwrap();
        tx.send(ServiceCmd::SetMasterVolume(0.85)).unwrap();

        let mut backlog = VecDeque::new();
        let first = rx.recv().unwrap();
        let coalesced = coalesce_slider_commands(first, &rx, &mut backlog);
        match coalesced {
            ServiceCmd::SetMasterVolume(v) => assert!((v - 0.85).abs() < 1e-4),
            _ => panic!("expected SetMasterVolume"),
        }
        assert_eq!(backlog.len(), 1);
        assert!(matches!(backlog.pop_front().unwrap(), ServiceCmd::RefreshAudio));
    }

    #[test]
    fn service_wait_timeout_avoids_1s_wakeup_when_telemetry_off() {
        let med_rem = Duration::from_millis(1850);
        let slow_rem = Duration::from_secs(12);
        let t_off = compute_service_wait_timeout(false, Duration::from_secs(1), med_rem, slow_rem);
        assert_eq!(t_off, med_rem);
        let t_on = compute_service_wait_timeout(true, Duration::from_secs(1), med_rem, slow_rem);
        assert_eq!(t_on, Duration::from_secs(1));
        let t_min_clamp =
            compute_service_wait_timeout(false, Duration::from_secs(1), Duration::ZERO, slow_rem);
        assert_eq!(t_min_clamp, Duration::from_millis(200));
    }
}
