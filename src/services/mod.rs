pub mod audio;
pub mod bluetooth;
pub mod brightness;
pub mod indexer;
pub mod install;
pub mod media;
pub mod notif_sound;
pub mod notif_takeover;
pub mod notifications;
pub mod peripherals;
pub mod telemetry;
pub mod uninstall;
pub mod updates;
pub mod wifi;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::native::WM_APP_STATE_UPDATED;
use telemetry::SysTelemetrySampler;

#[derive(Debug, Clone)]
pub struct AudioEndpointInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub is_input: bool,
    pub container_id: String,
}

#[derive(Debug, Clone, PartialEq)]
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

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedAppAudio {
    pub app_key: String,
    pub name: String,
    pub exe_path: String,
    pub volume: f32,
    pub muted: bool,
    #[serde(default)]
    pub pending_apply: bool,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PeripheralKind {
    Mouse = 0,
    Keyboard = 1,
    Headset = 2,
    Gamepad = 3,
    Pen = 4,
    Other = 5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeripheralTransport {
    Bluetooth,
    LogitechHidpp,
    XInput,
    PlayStationHid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeripheralBatteryInfo {
    pub id: String,
    pub name: String,
    pub kind: PeripheralKind,
    pub transport: PeripheralTransport,
    pub battery_percent: u8,
    pub charging: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WifiConnectivity {
    #[default]
    Unknown,
    Internet,
    NoInternet,
    CaptivePortal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WifiHiddenSecurity {
    #[default]
    Wpa2Psk,
    Wpa3Sae,
    Open,
}

#[derive(Debug, Clone)]
pub struct WifiNetworkInfo {
    pub ssid: String,
    pub signal: u32,
    pub secured: bool,
    pub connected: bool,
    pub is_saved: bool,
    pub auto_connect: bool,
    pub profile_name: String,
    pub auth_algo: u32,
    pub cipher_algo: u32,
}

impl WifiNetworkInfo {
    /// 802.1X enterprise auth algorithms: WPA=3, WPA2=6, WPA3-192(legacy)=8, WPA3-192=11, WPA3-Enterprise=12.
    pub fn is_enterprise(&self) -> bool {
        matches!(self.auth_algo, 3 | 6 | 8 | 11 | 12)
    }

    /// True when the network needs a passphrase/key prompt before calling `WlanConnect`.
    pub fn needs_password(&self) -> bool {
        self.secured && !self.is_saved && self.auth_algo != 10 && !self.is_enterprise()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WifiConnectError {
    PasswordRequired,
    InvalidPasswordLength,
    InvalidSsid,
    CredentialsRequired,
    BadPasswordOrTimeout,
    EnterpriseRequired,
    SystemError(u32),
}

#[derive(Debug, Clone)]
pub struct WifiSavedProfile {
    pub name: String,
    pub in_range: bool,
    pub connected: bool,
    pub auto_connect: bool,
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
    pub source_aumid: String,
    pub session_index: usize,
    pub session_count: usize,
    pub timeline: Option<MediaTimeline>,
    pub artwork: Option<Arc<MediaArtwork>>,
    pub can_play_pause: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub can_seek: bool,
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

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ToastAction {
    pub content: String,
    pub arguments: String,
    pub activation_type: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
    #[serde(default)]
    pub actions: Vec<ToastAction>,
    #[serde(default)]
    pub otp_code: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SystemState {
    pub master_volume: f32,
    pub master_muted: bool,
    pub audio_available: bool,
    pub audio_outputs: Vec<AudioEndpointInfo>,
    pub audio_inputs: Vec<AudioEndpointInfo>,
    pub input_volume: f32,
    pub input_muted: bool,
    pub input_available: bool,
    pub app_sessions: Vec<AppAudioSession>,
    pub saved_app_audio: Vec<SavedAppAudio>,

    pub bt_available: bool,
    pub bt_enabled: bool,
    pub bt_devices: Vec<BluetoothDeviceInfo>,
    pub bt_scanning: bool,
    pub bt_toggling: bool,
    pub peripherals: Vec<PeripheralBatteryInfo>,
    pub peripherals_scanning: bool,

    pub wifi_available: bool,
    pub wifi_enabled: bool,
    pub wifi_ssid: String,
    pub wifi_signal: u32,
    pub wifi_connectivity: WifiConnectivity,
    pub wifi_networks: Vec<WifiNetworkInfo>,
    pub wifi_saved_profiles: Vec<WifiSavedProfile>,
    pub wifi_scanning: bool,
    pub wifi_toggling: bool,
    pub wifi_busy_ssid: Option<String>,
    pub wifi_disconnecting: bool,
    pub wifi_error: Option<(String, WifiConnectError)>,

    pub displays: Vec<MonitorBrightnessInfo>,
    pub media: MediaInfo,
    pub power_mode: PowerMode,
    pub battery: BatteryInfo,
    pub notifications: Vec<NotificationItem>,
    pub notification_history: Vec<NotificationItem>,
    pub unread_notifications: usize,
    pub notifications_ready: bool,
    pub sys_cpu_pct: u8,
    pub sys_gpu_pct: u8,
    pub sys_mem_pct: u8,
    pub sys_net_down_bps: u64,
    pub sys_net_up_bps: u64,
    pub telemetry: telemetry::TelemetrySnapshot,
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
    notif_identity: u64,
    notif_hist_len: usize,
    notif_hist_pinned: usize,
    notif_hist_read: usize,
}

fn service_med_sig(st: &SystemState) -> ServiceMedSig {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let mut notifications = DefaultHasher::new();
    for item in &st.notifications {
        (item.id, item.arrival_time).hash(&mut notifications);
    }
    ServiceMedSig {
        vol_pct: (st.master_volume * 100.0).round() as u16,
        muted: st.master_muted,
        bat_present: st.battery.present,
        bat_pct: st.battery.percent,
        bat_chg: st.battery.charging,
        ac_online: st.battery.ac_online,
        unread_notif: st.unread_notifications,
        notif_len: st.notifications.len(),
        notif_identity: notifications.finish(),
        notif_hist_len: st.notification_history.len(),
        notif_hist_pinned: st.notification_history.iter().filter(|n| n.pinned).count(),
        notif_hist_read: st.notification_history.iter().filter(|n| n.read).count(),
    }
}

fn service_slow_sig(
    st: &SystemState,
) -> (usize, usize, bool, bool, usize, usize, bool, bool, u32, String, usize, u64) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut ph = DefaultHasher::new();
    st.peripherals.len().hash(&mut ph);
    for p in &st.peripherals {
        (&p.id, p.battery_percent, p.charging).hash(&mut ph);
    }
    (
        st.app_sessions.len(),
        st.saved_app_audio.len(),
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
        ph.finish(),
    )
}

#[derive(Debug, Clone)]
pub enum ServiceCmd {
    RefreshAll,
    RefreshBluetooth,
    ScanBluetooth,
    RefreshPeripherals,
    RefreshWifi,
    RefreshAudio,
    RefreshBrightness,
    RefreshNotifications,
    SetTelemetryInterval(u32),
    SetTelemetryActive(bool),
    SetTelemetryDemand(telemetry::TelemetryDemand),
    SetQuickSettingsOpen(bool),
    SetMasterVolume(f32),
    ToggleMute,
    SetInputVolume(f32),
    ToggleInputMute,
    SetDefaultAudio(String, bool),
    SetAppVolume(String, f32),
    ToggleAppMute(String),
    SetSavedAppVolume(String, f32),
    ToggleSavedAppMute(String),
    RemoveSavedAppAudio(String),
    AudioSessionCreated,
    ToggleBluetoothRadio(bool),
    ToggleBluetoothAudioDevice(u64, bool),
    ScanWifi,
    ToggleWifiRadio(bool),
    ConnectWifi(String),
    ConnectWifiWithOptions {
        ssid: String,
        auto_connect: bool,
    },
    ConnectWifiWithPassword {
        ssid: String,
        password: String,
        auto_connect: bool,
    },
    ConnectWifiEnterprise {
        ssid: String,
        auth_algo: u32,
        username: String,
        password: String,
        auto_connect: bool,
    },
    ConnectHiddenWifi {
        ssid: String,
        security: WifiHiddenSecurity,
        password: Option<String>,
        auto_connect: bool,
    },
    SetWifiAutoConnect {
        profile_name: String,
        auto_connect: bool,
    },
    ForgetWifi(String),
    DisconnectWifi,
    SetBrightness(String, u32),
    CyclePowerMode,
    MediaPlayPause,
    MediaNext,
    MediaPrev,
    MediaSeek(u64),
    MediaCycleSession(i32),
    DismissNotification(i64),
    DismissAppNotifications(String),
    DisableAppNotifications(String),
    SetAppHighPriority(String),
    ClearNotifications,
    DeleteHistoryNotification(i64),
    ClearNotificationHistory,
    TogglePinNotification(i64),
    SetPinNotification(i64, bool),
    SetNotifHistoryLimit(usize),
    Shutdown,
}

struct ActiveHubStop {
    id: u64,
    tx: Sender<ServiceCmd>,
    shutdown_flag: Arc<AtomicBool>,
    bright_pending: Arc<(Mutex<(HashMap<String, u32>, bool)>, Condvar)>,
    notify_raw: Arc<AtomicIsize>,
    state: Arc<Mutex<SystemState>>,
    published: Arc<Mutex<PublishedState>>,
    publish_seq: Arc<AtomicU64>,
}

static ACTIVE_HUB_COUNTER: AtomicU64 = AtomicU64::new(1);
static ACTIVE_HUBS: Mutex<Vec<ActiveHubStop>> = Mutex::new(Vec::new());
static WIFI_ACTION_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

// The audio callback skips zero. HWND_TOPMOST (-1) is reserved and cannot be a delivery target.
const HEADLESS_NOTIFY_RAW: isize = -1;

struct WifiActionGuard;

impl WifiActionGuard {
    fn try_acquire() -> Option<Self> {
        WIFI_ACTION_IN_FLIGHT
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self)
    }
}

impl Drop for WifiActionGuard {
    fn drop(&mut self) {
        WIFI_ACTION_IN_FLIGHT.store(false, Ordering::Release);
    }
}

struct PublishedState {
    seq: u64,
    snap: Arc<SystemState>,
}

impl PublishedState {
    fn replace_if_current(&mut self, seq: u64, next: Arc<SystemState>) -> Arc<SystemState> {
        if seq < self.seq {
            return next;
        }
        self.seq = seq;
        std::mem::replace(&mut self.snap, next)
    }
}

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
    published: Arc<Mutex<PublishedState>>,
    publish_seq: Arc<AtomicU64>,
    tx: Sender<ServiceCmd>,
    ready: Arc<AtomicBool>,
    shutdown_flag: Arc<AtomicBool>,
    bright_pending: Arc<(Mutex<(HashMap<String, u32>, bool)>, Condvar)>,
    notify_raw: Arc<AtomicIsize>,
    svc_thread: Option<std::thread::JoinHandle<()>>,
    bright_thread: Option<std::thread::JoinHandle<()>>,
}

fn publish_snapshot(
    state: &Arc<Mutex<SystemState>>,
    published: &Arc<Mutex<PublishedState>>,
    publish_seq: &Arc<AtomicU64>,
) {
    let (seq, next) = {
        let Ok(g) = state.lock() else {
            return;
        };
        let seq = publish_seq.fetch_add(1, Ordering::AcqRel) + 1;
        (seq, Arc::new(g.clone()))
    };
    let discarded = match published.lock() {
        Ok(mut slot) => slot.replace_if_current(seq, next),
        Err(_) => next,
    };
    drop(discarded);
}

fn published_differs(
    state: &Arc<Mutex<SystemState>>,
    published: &Arc<Mutex<PublishedState>>,
    differs: impl FnOnce(&SystemState, &SystemState) -> bool,
) -> bool {
    let Ok(snap) = published.lock().map(|slot| Arc::clone(&slot.snap)) else {
        return false;
    };
    state.lock().is_ok_and(|current| differs(&current, &snap))
}

fn post_update_hwnd_raw(notify_raw: isize) {
    if notify_raw != 0 && notify_raw != HEADLESS_NOTIFY_RAW {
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

fn publish_and_post(
    state: &Arc<Mutex<SystemState>>,
    published: &Arc<Mutex<PublishedState>>,
    publish_seq: &Arc<AtomicU64>,
    notify_raw: isize,
) {
    publish_snapshot(state, published, publish_seq);
    post_update_hwnd_raw(notify_raw);
}

pub(crate) fn post_update_hwnd(notify_raw: isize) {
    let targets: Vec<_> = ACTIVE_HUBS
        .lock()
        .map(|hubs| {
            hubs.iter()
                .filter(|h| {
                    !h.shutdown_flag.load(Ordering::Acquire)
                        && h.notify_raw.load(Ordering::Acquire) == notify_raw
                })
                .map(|h| {
                    (
                        Arc::clone(&h.state),
                        Arc::clone(&h.published),
                        Arc::clone(&h.publish_seq),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    for (state, published, publish_seq) in targets {
        publish_snapshot(&state, &published, &publish_seq);
    }
    post_update_hwnd_raw(notify_raw);
}

/// Only adjacent slider updates to the same target can replace each other.
fn coalesce_slider_commands(
    cmd: ServiceCmd,
    rx: &mpsc::Receiver<ServiceCmd>,
    pending: &mut Option<ServiceCmd>,
) -> ServiceCmd {
    let mut cur = cmd;
    if !matches!(
        cur,
        ServiceCmd::SetMasterVolume(_)
            | ServiceCmd::SetInputVolume(_)
            | ServiceCmd::SetAppVolume(_, _)
            | ServiceCmd::SetSavedAppVolume(_, _)
            | ServiceCmd::SetBrightness(_, _)
            | ServiceCmd::AudioSessionCreated
    ) {
        return cur;
    }
    for next in rx.try_iter().take(64) {
        match (&cur, &next) {
            (ServiceCmd::SetMasterVolume(_), ServiceCmd::SetMasterVolume(_))
            | (ServiceCmd::SetInputVolume(_), ServiceCmd::SetInputVolume(_))
            | (ServiceCmd::AudioSessionCreated, ServiceCmd::AudioSessionCreated) => {
                cur = next;
            }
            (ServiceCmd::SetAppVolume(id1, _), ServiceCmd::SetAppVolume(id2, _))
            | (ServiceCmd::SetSavedAppVolume(id1, _), ServiceCmd::SetSavedAppVolume(id2, _))
            | (ServiceCmd::SetBrightness(id1, _), ServiceCmd::SetBrightness(id2, _)) if id1 == id2 => {
                cur = next;
            }
            _ => {
                *pending = Some(next);
                break;
            }
        }
    }
    cur
}

impl ServiceHub {
    pub fn start(notify_hwnd: Option<HWND>, telemetry_active: bool) -> Self {
        let state = Arc::new(Mutex::new(SystemState::default()));
        let published = Arc::new(Mutex::new(PublishedState {
            seq: 0,
            snap: Arc::new(SystemState::default()),
        }));
        let publish_seq = Arc::new(AtomicU64::new(0));
        let ready = Arc::new(AtomicBool::new(false));
        let shutdown_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<ServiceCmd>();
        let state_bg = Arc::clone(&state);
        let published_bg = Arc::clone(&published);
        let publish_seq_bg = Arc::clone(&publish_seq);
        let ready_bg = Arc::clone(&ready);
        let shutdown_bg = Arc::clone(&shutdown_flag);
        let notify_raw_arc = Arc::new(AtomicIsize::new(
            notify_hwnd
                .filter(|h| !h.0.is_null())
                .map_or(HEADLESS_NOTIFY_RAW, |h| h.0 as isize),
        ));
        let notify_bg = Arc::clone(&notify_raw_arc);
        let tx_clone = tx.clone();

        // Register before either callback can publish its initial state.
        let bright_pending: Arc<(Mutex<(HashMap<String, u32>, bool)>, Condvar)> =
            Arc::new((Mutex::new((HashMap::new(), false)), Condvar::new()));
        let hub_id = ACTIVE_HUB_COUNTER.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut g) = ACTIVE_HUBS.lock() {
            g.push(ActiveHubStop {
                id: hub_id,
                tx: tx.clone(),
                shutdown_flag: Arc::clone(&shutdown_flag),
                bright_pending: Arc::clone(&bright_pending),
                notify_raw: Arc::clone(&notify_raw_arc),
                state: Arc::clone(&state),
                published: Arc::clone(&published),
                publish_seq: Arc::clone(&publish_seq),
            });
        }
        let media = media::MediaWorker::start(
            Arc::clone(&state),
            Arc::clone(&notify_raw_arc),
            Arc::clone(&shutdown_flag),
        );
        media.refresh();

        // Dedicated non-blocking brightness writer (latest-value-wins per display id)
        let bright_worker = Arc::clone(&bright_pending);
        let state_bright = Arc::clone(&state);
        let published_bright = Arc::clone(&published);
        let publish_seq_bright = Arc::clone(&publish_seq);
        let notify_bright = Arc::clone(&notify_raw_arc);
        let shutdown_bright = Arc::clone(&shutdown_flag);
        let bright_thread = std::thread::Builder::new()
            .name("batten-brightness".into())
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
                    publish_and_post(
                        &state_bright,
                        &published_bright,
                        &publish_seq_bright,
                        notify_bright.load(Ordering::Acquire),
                    );
                }
                CoUninitialize();
            })
            .ok();

        let bright_bg = Arc::clone(&bright_pending);
        let svc_thread = std::thread::Builder::new()
            .name("batten-services".into())
            .spawn(move || unsafe {
                let _com = ComMtaGuard::initialize();

                let post_update = || {
                    publish_and_post(
                        &state_bg,
                        &published_bg,
                        &publish_seq_bg,
                        notify_bg.load(Ordering::Acquire),
                    );
                };
                let worker_update = || {
                    let published = Arc::clone(&published_bg);
                    let publish_seq = Arc::clone(&publish_seq_bg);
                    let notify = Arc::clone(&notify_bg);
                    move |state: &Arc<Mutex<SystemState>>| {
                        publish_and_post(
                            state, &published, &publish_seq, notify.load(Ordering::Acquire),
                        );
                    }
                };
                let mut telemetry_active = telemetry_active;
                let mut telemetry_demand = telemetry::TelemetryDemand::default();
                let mut telemetry = telemetry_active.then(|| SysTelemetrySampler::new(telemetry_demand));

                // Initial progressive snapshot
                audio::refresh(&state_bg);
                post_update();
                notifications::refresh(&state_bg);
                if let Ok(mut g) = state_bg.lock() {
                    g.notifications_ready = true;
                }
                post_update();
                brightness::refresh(&state_bg);
                post_update();
                bluetooth::refresh(&state_bg);
                bluetooth::reconcile_state_audio(&state_bg);
                peripherals::refresh(&state_bg);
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
                let mut session_sub = if shutdown_bg.load(Ordering::Acquire) {
                    None
                } else {
                    audio::subscribe_session_notifications(
                        tx_clone.clone(),
                        Arc::clone(&shutdown_bg),
                    )
                };
                let wpndb_watcher = if shutdown_bg.load(Ordering::Acquire) {
                    None
                } else {
                    notifications::start_wpndb_watcher(tx_clone.clone(), Arc::clone(&shutdown_bg))
                };

                let mut telemetry_interval = Duration::from_millis(1000);
                let mut qs_open = false;
                let mut last_slow_poll = std::time::Instant::now();
                let mut last_peripheral_poll = std::time::Instant::now();
                let mut last_med_poll = std::time::Instant::now();
                let mut last_media_poll = std::time::Instant::now();
                let mut last_telemetry_poll = Instant::now();
                let mut pending = None;
                loop {
                    if shutdown_bg.load(Ordering::Acquire) {
                        break;
                    }
                    let med_interval = Duration::from_secs(2);
                    let slow_interval = Duration::from_secs(if qs_open { 6 } else { 15 });
                    let next_cmd = if let Some(c) = pending.take() {
                        Ok(c)
                    } else {
                        let med_rem = med_interval.saturating_sub(last_med_poll.elapsed());
                        let slow_rem = slow_interval.saturating_sub(last_slow_poll.elapsed());
                        let wait_dur = compute_service_wait_timeout(
                            telemetry_active,
                            telemetry_interval.saturating_sub(last_telemetry_poll.elapsed()),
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
                            let cmd = coalesce_slider_commands(raw_cmd, &rx, &mut pending);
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
                                if !shutdown_bg.load(Ordering::Acquire) {
                                    session_sub = audio::subscribe_session_notifications(
                                        tx_clone.clone(),
                                        Arc::clone(&shutdown_bg),
                                    );
                                }
                                bluetooth::refresh(&state_bg);
                                peripherals::refresh(&state_bg);
                                wifi::refresh(&state_bg);
                                brightness::refresh(&state_bg);
                                notifications::refresh(&state_bg);
                                post_update();
                            }
                            ServiceCmd::RefreshBluetooth => {
                                bluetooth::refresh(&state_bg);
                                post_update();
                            }
                            ServiceCmd::RefreshPeripherals => {
                                let already = state_bg
                                    .lock()
                                    .map(|g| g.peripherals_scanning)
                                    .unwrap_or(false);
                                if !already {
                                    if let Ok(mut g) = state_bg.lock() {
                                        g.peripherals_scanning = true;
                                    }
                                    post_update();
                                    let st_w = Arc::clone(&state_bg);
                                    let update = worker_update();
                                    std::thread::spawn(move || {
                                        let _com = ComMtaGuard::initialize();
                                        bluetooth::refresh(&st_w);
                                        peripherals::refresh(&st_w);
                                        if let Ok(mut g) = st_w.lock() {
                                            g.peripherals_scanning = false;
                                        }
                                        update(&st_w);
                                    });
                                }
                            }
                            ServiceCmd::ScanBluetooth => {
                                let already = state_bg.lock().map(|g| g.bt_scanning).unwrap_or(false);
                                if !already {
                                    if let Ok(mut g) = state_bg.lock() {
                                        g.bt_scanning = true;
                                    }
                                    post_update();
                                    let st_w = Arc::clone(&state_bg);
                                    let update = worker_update();
                                    std::thread::spawn(move || {
                                        let _com = ComMtaGuard::initialize();
                                        bluetooth::refresh_with_scan(&st_w);
                                        audio::refresh(&st_w);
                                        bluetooth::reconcile_state_audio(&st_w);
                                        if let Ok(mut g) = st_w.lock() {
                                            g.bt_scanning = false;
                                        }
                                        update(&st_w);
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
                                if !shutdown_bg.load(Ordering::Acquire) {
                                    session_sub = audio::subscribe_session_notifications(
                                        tx_clone.clone(),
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
                                if notifications::refresh_changed_forced(&state_bg) {
                                    post_update();
                                }
                            }
                            ServiceCmd::SetTelemetryInterval(ms) => {
                                telemetry_interval = Duration::from_millis(ms.clamp(500, 5000) as u64);
                            }
                            ServiceCmd::SetTelemetryActive(active) => {
                                if active && !telemetry_active {
                                    if let Some(sampler) = telemetry.as_mut() {
                                        sampler.set_demand(telemetry_demand);
                                        sampler.prime_after_pause();
                                    } else {
                                        telemetry = Some(SysTelemetrySampler::new(telemetry_demand));
                                    }
                                    last_telemetry_poll = Instant::now();
                                }
                                telemetry_active = active;
                            }
                            ServiceCmd::SetTelemetryDemand(next_demand) => {
                                let expanded = next_demand.is_superset_expansion(&telemetry_demand);
                                telemetry_demand = next_demand;
                                if let Some(sampler) = telemetry.as_mut() {
                                    sampler.set_demand(next_demand);
                                    if telemetry_active && expanded {
                                        sampler.refresh(&state_bg);
                                        last_telemetry_poll = Instant::now();
                                        post_update();
                                    }
                                }
                            }
                            ServiceCmd::SetQuickSettingsOpen(open) => {
                                let just_opened = open && !qs_open;
                                qs_open = open;
                                media.set_visible(open);
                                if !open {
                                    audio::flush_saved_app_audio();
                                }
                                if just_opened {
                                    media.refresh();
                                    last_media_poll = std::time::Instant::now();
                                    let prev_slow = state_bg.lock().ok().map(|st| service_slow_sig(&st));
                                    audio::refresh_sessions_only(&state_bg);
                                    let next_slow = state_bg.lock().ok().map(|st| service_slow_sig(&st));
                                    if prev_slow != next_slow {
                                        post_update();
                                    } else if published_differs(&state_bg, &published_bg, |a, b| {
                                        a.app_sessions != b.app_sessions
                                            || a.saved_app_audio != b.saved_app_audio
                                    }) {
                                        publish_snapshot(&state_bg, &published_bg, &publish_seq_bg);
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
                            ServiceCmd::SetInputVolume(v) => {
                                audio::set_input_volume(&state_bg, v);
                                post_update();
                            }
                            ServiceCmd::ToggleInputMute => {
                                audio::toggle_input_mute(&state_bg);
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
                                if !shutdown_bg.load(Ordering::Acquire) {
                                    session_sub = audio::subscribe_session_notifications(
                                        tx_clone.clone(),
                                        Arc::clone(&shutdown_bg),
                                    );
                                }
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
                            ServiceCmd::SetSavedAppVolume(key, v) => {
                                audio::set_saved_app_volume(&state_bg, &key, v);
                                post_update();
                            }
                            ServiceCmd::ToggleSavedAppMute(key) => {
                                audio::toggle_saved_app_mute(&state_bg, &key);
                                post_update();
                            }
                            ServiceCmd::RemoveSavedAppAudio(key) => {
                                audio::remove_saved_app_audio(&state_bg, &key);
                                post_update();
                            }
                            ServiceCmd::AudioSessionCreated => {
                                audio::reconcile_live_sessions(&state_bg);
                                if published_differs(&state_bg, &published_bg, |a, b| {
                                    a.app_sessions != b.app_sessions
                                        || a.saved_app_audio != b.saved_app_audio
                                }) {
                                    if qs_open {
                                        post_update();
                                    } else {
                                        publish_snapshot(&state_bg, &published_bg, &publish_seq_bg);
                                    }
                                }
                            }
                            ServiceCmd::ToggleBluetoothRadio(on) => {
                                let already = state_bg.lock().map(|g| g.bt_toggling).unwrap_or(false);
                                if !already {
                                    if let Ok(mut g) = state_bg.lock() {
                                        g.bt_toggling = true;
                                    }
                                    post_update();
                                    let st_w = Arc::clone(&state_bg);
                                    let update = worker_update();
                                    std::thread::spawn(move || {
                                        let _com = ComMtaGuard::initialize();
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
                                        update(&st_w);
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
                                    let update = worker_update();
                                    std::thread::spawn(move || {
                                        let _com = ComMtaGuard::initialize();
                                        let _ok = bluetooth::perform_connection_toggle(
                                            addr, &name, &cid, is_audio, connect,
                                        );
                                        for wait_ms in [400u64, 600, 800, 1000, 1200] {
                                            std::thread::sleep(Duration::from_millis(wait_ms));
                                            audio::refresh(&st_w);
                                            bluetooth::refresh(&st_w);
                                            update(&st_w);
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
                                        update(&st_w);
                                    });
                                }
                            }
                            ServiceCmd::ScanWifi => {
                                let already = state_bg.lock().map(|g| g.wifi_scanning).unwrap_or(false);
                                if !already {
                                    if let Ok(mut g) = state_bg.lock() {
                                        g.wifi_scanning = true;
                                        g.wifi_error = None;
                                    }
                                    post_update();
                                    let st_w = Arc::clone(&state_bg);
                                    let update = worker_update();
                                    std::thread::spawn(move || {
                                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                                        wifi::trigger_scan();
                                        std::thread::sleep(Duration::from_millis(1400));
                                        wifi::refresh(&st_w);
                                        if let Ok(mut g) = st_w.lock() {
                                            g.wifi_scanning = false;
                                        }
                                        update(&st_w);
                                        CoUninitialize();
                                    });
                                }
                            }
                            ServiceCmd::ToggleWifiRadio(on) => {
                                let already = state_bg.lock().map(|g| g.wifi_toggling).unwrap_or(false);
                                if !already {
                                    if let Ok(mut g) = state_bg.lock() {
                                        g.wifi_toggling = true;
                                        g.wifi_error = None;
                                    }
                                    post_update();
                                    let st_w = Arc::clone(&state_bg);
                                    let update = worker_update();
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
                                        update(&st_w);
                                        CoUninitialize();
                                    });
                                }
                            }
                            ServiceCmd::ConnectWifi(ssid) => {
                                spawn_wifi_connect(
                                    ssid,
                                    None,
                                    true,
                                    Arc::clone(&state_bg),
                                    Arc::clone(&notify_bg),
                                    Arc::clone(&shutdown_bg),
                                    Arc::clone(&published_bg),
                                    Arc::clone(&publish_seq_bg),
                                );
                            }
                            ServiceCmd::ConnectWifiWithOptions { ssid, auto_connect } => {
                                spawn_wifi_connect(
                                    ssid,
                                    None,
                                    auto_connect,
                                    Arc::clone(&state_bg),
                                    Arc::clone(&notify_bg),
                                    Arc::clone(&shutdown_bg),
                                    Arc::clone(&published_bg),
                                    Arc::clone(&publish_seq_bg),
                                );
                            }
                            ServiceCmd::ConnectWifiWithPassword {
                                ssid,
                                password,
                                auto_connect,
                            } => {
                                spawn_wifi_connect(
                                    ssid,
                                    Some(password),
                                    auto_connect,
                                    Arc::clone(&state_bg),
                                    Arc::clone(&notify_bg),
                                    Arc::clone(&shutdown_bg),
                                    Arc::clone(&published_bg),
                                    Arc::clone(&publish_seq_bg),
                                );
                            }
                            ServiceCmd::ConnectWifiEnterprise {
                                ssid,
                                auth_algo,
                                username,
                                password,
                                auto_connect,
                            } => {
                                let target = ssid.clone();
                                spawn_wifi_connect_job(
                                    target.clone(),
                                    Arc::clone(&state_bg),
                                    Arc::clone(&notify_bg),
                                    Arc::clone(&shutdown_bg),
                                    Arc::clone(&published_bg),
                                    Arc::clone(&publish_seq_bg),
                                    move || {
                                        wifi::connect_enterprise_peap(
                                            &target,
                                            auth_algo,
                                            &username,
                                            &password,
                                            auto_connect,
                                        )
                                    },
                                );
                            }
                            ServiceCmd::ConnectHiddenWifi {
                                ssid,
                                security,
                                password,
                                auto_connect,
                            } => {
                                let target = ssid.clone();
                                spawn_wifi_connect_job(
                                    target.clone(),
                                    Arc::clone(&state_bg),
                                    Arc::clone(&notify_bg),
                                    Arc::clone(&shutdown_bg),
                                    Arc::clone(&published_bg),
                                    Arc::clone(&publish_seq_bg),
                                    move || {
                                        wifi::connect_hidden_network(
                                            &target,
                                            security,
                                            password.as_deref(),
                                            auto_connect,
                                        )
                                    },
                                );
                            }
                            ServiceCmd::SetWifiAutoConnect {
                                profile_name,
                                auto_connect,
                            } => {
                                if let Ok(mut g) = state_bg.lock() {
                                    for n in &mut g.wifi_networks {
                                        if n.profile_name == profile_name || n.ssid == profile_name {
                                            n.auto_connect = auto_connect;
                                        }
                                    }
                                    for p in &mut g.wifi_saved_profiles {
                                        if p.name == profile_name {
                                            p.auto_connect = auto_connect;
                                        }
                                    }
                                }
                                post_update();
                                let st_w = Arc::clone(&state_bg);
                                let notify_w = Arc::clone(&notify_bg);
                                let shutdown_w = Arc::clone(&shutdown_bg);
                                let published_w = Arc::clone(&published_bg);
                                let publish_seq_w = Arc::clone(&publish_seq_bg);
                                let _ = std::thread::Builder::new()
                                    .name("batten-wifi-autoconn".into())
                                    .spawn(move || {
                                        let _com = WifiWorkerCom::initialize();
                                        let _ = wifi::set_profile_auto_connect(
                                            &profile_name,
                                            auto_connect,
                                        );
                                        if !shutdown_w.load(Ordering::Acquire) {
                                            wifi::refresh(&st_w);
                                            publish_and_post(
                                                &st_w,
                                                &published_w,
                                                &publish_seq_w,
                                                notify_w.load(Ordering::Acquire),
                                            );
                                        }
                                    });
                            }
                            ServiceCmd::ForgetWifi(profile_name) => {
                                if let Ok(mut g) = state_bg.lock() {
                                    g.wifi_error = None;
                                }
                                let st_w = Arc::clone(&state_bg);
                                let notify_w = Arc::clone(&notify_bg);
                                let shutdown_w = Arc::clone(&shutdown_bg);
                                let published_w = Arc::clone(&published_bg);
                                let publish_seq_w = Arc::clone(&publish_seq_bg);
                                let _ = std::thread::Builder::new()
                                    .name("batten-wifi-forget".into())
                                    .spawn(move || {
                                        let _com = WifiWorkerCom::initialize();
                                        let _ = wifi::forget_profile(&profile_name);
                                        if !shutdown_w.load(Ordering::Acquire) {
                                            wifi::refresh(&st_w);
                                            publish_and_post(
                                                &st_w,
                                                &published_w,
                                                &publish_seq_w,
                                                notify_w.load(Ordering::Acquire),
                                            );
                                        }
                                    });
                            }
                            ServiceCmd::DisconnectWifi => {
                                spawn_wifi_disconnect(
                                    Arc::clone(&state_bg),
                                    Arc::clone(&notify_bg),
                                    Arc::clone(&shutdown_bg),
                                    Arc::clone(&published_bg),
                                    Arc::clone(&publish_seq_bg),
                                );
                            }
                            ServiceCmd::SetBrightness(id, val) => {
                                if let Ok(mut g) = state_bg.lock() {
                                    if let Some(d) = g.displays.iter_mut().find(|d| d.id == id && d.supported) {
                                        d.current = val.min(100);
                                    }
                                }
                                publish_snapshot(&state_bg, &published_bg, &publish_seq_bg);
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
                            ServiceCmd::MediaSeek(offset_ms) => {
                                media.command(media::MediaCommand::Seek(offset_ms));
                            }
                            ServiceCmd::MediaCycleSession(delta) => {
                                media.command(media::MediaCommand::CycleSession(delta));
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
                            ServiceCmd::SetPinNotification(id, pinned) => {
                                notifications::set_pin(&state_bg, id, pinned);
                                post_update();
                            }
                            ServiceCmd::SetNotifHistoryLimit(limit) => {
                                if notifications::apply_history_limit(&state_bg, limit) {
                                    post_update();
                                }
                            }
                        }
                        },
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                    let mut updated = false;
                    let mut snapshot_dirty = false;
                    if telemetry_active && last_telemetry_poll.elapsed() >= telemetry_interval {
                        if let Some(sampler) = telemetry.as_mut() {
                            sampler.refresh(&state_bg);
                            updated = true;
                        }
                        last_telemetry_poll = Instant::now();
                    }
                    if last_med_poll.elapsed() >= med_interval {
                        audio::flush_saved_app_audio();
                        let prev_sig = state_bg.lock().ok().map(|st| service_med_sig(&st));
                        wifi::refresh_battery(&state_bg);
                        let media_period = Duration::from_secs(if qs_open { 4 } else { 30 });
                        if last_media_poll.elapsed() >= media_period {
                            media.refresh();
                            last_media_poll = Instant::now();
                        }
                        snapshot_dirty |= notifications::refresh_changed(&state_bg);
                        last_med_poll = Instant::now();
                        let next_sig = state_bg.lock().ok().map(|st| service_med_sig(&st));
                        updated |= prev_sig != next_sig;
                    }
                    if last_slow_poll.elapsed() >= slow_interval {
                        let prev_sig = state_bg.lock().ok().map(|st| service_slow_sig(&st));
                        if qs_open {
                            audio::refresh_sessions_only(&state_bg);
                        }
                        bluetooth::refresh(&state_bg);
                        let periph_interval = Duration::from_secs(if qs_open { 12 } else { 30 });
                        if last_peripheral_poll.elapsed() >= periph_interval {
                            peripherals::refresh(&state_bg);
                            last_peripheral_poll = Instant::now();
                        }
                        wifi::refresh_status_only(&state_bg);
                        last_slow_poll = Instant::now();
                        let next_sig = state_bg.lock().ok().map(|st| service_slow_sig(&st));
                        updated |= prev_sig != next_sig;
                        snapshot_dirty |= published_differs(&state_bg, &published_bg, |a, b| {
                            a.bt_devices != b.bt_devices
                                || a.peripherals != b.peripherals
                                || a.app_sessions != b.app_sessions
                                || a.saved_app_audio != b.saved_app_audio
                        });
                    }
                    if updated {
                        post_update();
                    } else if snapshot_dirty {
                        publish_snapshot(&state_bg, &published_bg, &publish_seq_bg);
                    }
                }
                drop(wpndb_watcher);
                drop(session_sub);
                drop(vol_sub);
                drop(audio_notif);
                audio::flush_saved_app_audio();
                let (lock, cv) = &*bright_bg;
                if let Ok(mut g) = lock.lock() {
                    g.1 = true;
                    cv.notify_all();
                }
            })
            .ok();

        Self {
            hub_id,
            state,
            published,
            publish_seq,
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
        publish_snapshot(&self.state, &self.published, &self.publish_seq);
        self.send(ServiceCmd::DismissNotification(id));
    }

    pub fn dismiss_app_notifications_now(&self, app_id: String) {
        notifications::dismiss_app_in_memory(&self.state, &app_id);
        publish_snapshot(&self.state, &self.published, &self.publish_seq);
        self.send(ServiceCmd::DismissAppNotifications(app_id));
    }

    pub fn clear_notifications_now(&self) {
        notifications::clear_all_in_memory(&self.state);
        publish_snapshot(&self.state, &self.published, &self.publish_seq);
        self.send(ServiceCmd::ClearNotifications);
    }

    pub fn delete_history_notification_now(&self, id: i64) {
        notifications::delete_history_in_memory(&self.state, id);
        publish_snapshot(&self.state, &self.published, &self.publish_seq);
        self.send(ServiceCmd::DeleteHistoryNotification(id));
    }

    pub fn clear_notification_history_now(&self) {
        notifications::clear_history_in_memory(&self.state);
        publish_snapshot(&self.state, &self.published, &self.publish_seq);
        self.send(ServiceCmd::ClearNotificationHistory);
    }

    pub fn toggle_pin_notification_now(&self, id: i64) {
        let pinned = notifications::toggle_pin_in_memory(&self.state, id);
        publish_snapshot(&self.state, &self.published, &self.publish_seq);
        if let Some(pinned) = pinned {
            self.send(ServiceCmd::SetPinNotification(id, pinned));
        }
    }

    pub fn snapshot(&self) -> SystemState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn snapshot_arc(&self) -> Arc<SystemState> {
        self.published
            .lock()
            .map(|g| Arc::clone(&g.snap))
            .unwrap_or_else(|poisoned| {
                drop(poisoned);
                Arc::new(self.snapshot())
            })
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
                eprintln!("[Batten] ServiceHub svc_thread did not exit within 350ms shutdown budget");
            }
        }
        if let Some(h) = self.bright_thread.take() {
            while !h.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if h.is_finished() {
                let _ = h.join();
            } else {
                eprintln!("[Batten] ServiceHub bright_thread did not exit within 350ms shutdown budget");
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

struct ComMtaGuard(bool);

impl ComMtaGuard {
    fn initialize() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() })
    }
}

impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        audio::clear_thread_cache();
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct WifiWorkerCom(bool);

impl WifiWorkerCom {
    fn initialize() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() })
    }
}

impl Drop for WifiWorkerCom {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn spawn_wifi_connect(
    ssid: String,
    password: Option<String>,
    auto_connect: bool,
    state_bg: Arc<Mutex<SystemState>>,
    notify_bg: Arc<AtomicIsize>,
    shutdown_bg: Arc<AtomicBool>,
    published_bg: Arc<Mutex<PublishedState>>,
    publish_seq_bg: Arc<AtomicU64>,
) {
    let target = ssid.clone();
    spawn_wifi_connect_job(
        ssid,
        state_bg,
        notify_bg,
        shutdown_bg,
        published_bg,
        publish_seq_bg,
        move || wifi::connect_ssid_with_password(&target, password.as_deref(), auto_connect),
    );
}

fn spawn_wifi_connect_job<F>(
    ssid: String,
    state_bg: Arc<Mutex<SystemState>>,
    notify_bg: Arc<AtomicIsize>,
    shutdown_bg: Arc<AtomicBool>,
    published_bg: Arc<Mutex<PublishedState>>,
    publish_seq_bg: Arc<AtomicU64>,
    connect_op: F,
) where
    F: FnOnce() -> wifi::WifiConnectOutcome + Send + 'static,
{
    if shutdown_bg.load(Ordering::Acquire) {
        return;
    }
    let Some(action_guard) = WifiActionGuard::try_acquire() else {
        return;
    };
    if let Ok(mut g) = state_bg.lock() {
        g.wifi_busy_ssid = Some(ssid.clone());
        g.wifi_disconnecting = false;
        g.wifi_error = None;
    }
    publish_and_post(&state_bg, &published_bg, &publish_seq_bg, notify_bg.load(Ordering::Acquire));

    let st_w = Arc::clone(&state_bg);
    let notify_w = Arc::clone(&notify_bg);
    let shutdown_w = Arc::clone(&shutdown_bg);
    let published_w = Arc::clone(&published_bg);
    let publish_seq_w = Arc::clone(&publish_seq_bg);
    let spawned = std::thread::Builder::new()
        .name("batten-wifi-connect".into())
        .spawn(move || {
            let _action_guard = action_guard;
            let _com = WifiWorkerCom::initialize();
            let mut refresh = false;
            let mut open_enterprise_settings = false;
            let mut error = None;
            if !shutdown_w.load(Ordering::Acquire) {
                match connect_op() {
                    wifi::WifiConnectOutcome::Initiated { created_profile } => {
                        let mut joined = false;
                        for _ in 0..16 {
                            if shutdown_w.load(Ordering::Acquire) {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(500));
                            if shutdown_w.load(Ordering::Acquire) {
                                break;
                            }
                            wifi::refresh(&st_w);
                            if shutdown_w.load(Ordering::Acquire) {
                                break;
                            }
                            publish_and_post(
                                &st_w, &published_w, &publish_seq_w, notify_w.load(Ordering::Acquire),
                            );
                            if st_w.lock().map(|g| g.wifi_ssid == ssid).unwrap_or(false) {
                                joined = true;
                                break;
                            }
                        }
                        if !shutdown_w.load(Ordering::Acquire) {
                            if !joined {
                                if let Some(prof_name) = created_profile {
                                    wifi::delete_profile(&prof_name);
                                }
                                error = Some(WifiConnectError::BadPasswordOrTimeout);
                            }
                            refresh = true;
                        }
                    }
                    wifi::WifiConnectOutcome::NeedsPassword => {
                        error = Some(WifiConnectError::PasswordRequired);
                    }
                    wifi::WifiConnectOutcome::NeedsEnterpriseSettings => {
                        error = Some(WifiConnectError::EnterpriseRequired);
                        open_enterprise_settings = true;
                    }
                    wifi::WifiConnectOutcome::Failed(err) => {
                        error = Some(err);
                    }
                }
            }
            if let Ok(mut g) = st_w.lock() {
                g.wifi_busy_ssid = None;
                if !shutdown_w.load(Ordering::Acquire) {
                    g.wifi_error = error.map(|err| (ssid, err));
                }
            }
            if refresh && !shutdown_w.load(Ordering::Acquire) {
                wifi::refresh(&st_w);
            }
            if shutdown_w.load(Ordering::Acquire) {
                publish_snapshot(&st_w, &published_w, &publish_seq_w);
            } else {
                publish_and_post(&st_w, &published_w, &publish_seq_w, notify_w.load(Ordering::Acquire));
                if open_enterprise_settings && !shutdown_w.load(Ordering::Acquire) {
                    crate::native::shell_open("ms-settings:network-wifi", None);
                }
            }
        });
    if spawned.is_err() {
        if let Ok(mut g) = state_bg.lock() {
            g.wifi_busy_ssid = None;
        }
        publish_and_post(&state_bg, &published_bg, &publish_seq_bg, notify_bg.load(Ordering::Acquire));
    }
}

fn spawn_wifi_disconnect(
    state_bg: Arc<Mutex<SystemState>>,
    notify_bg: Arc<AtomicIsize>,
    shutdown_bg: Arc<AtomicBool>,
    published_bg: Arc<Mutex<PublishedState>>,
    publish_seq_bg: Arc<AtomicU64>,
) {
    if shutdown_bg.load(Ordering::Acquire) {
        return;
    }
    let Some(action_guard) = WifiActionGuard::try_acquire() else {
        return;
    };
    if let Ok(mut g) = state_bg.lock() {
        g.wifi_disconnecting = true;
        g.wifi_busy_ssid = None;
        g.wifi_error = None;
    }
    publish_and_post(&state_bg, &published_bg, &publish_seq_bg, notify_bg.load(Ordering::Acquire));

    let st_w = Arc::clone(&state_bg);
    let notify_w = Arc::clone(&notify_bg);
    let shutdown_w = Arc::clone(&shutdown_bg);
    let published_w = Arc::clone(&published_bg);
    let publish_seq_w = Arc::clone(&publish_seq_bg);
    let spawned = std::thread::Builder::new()
        .name("batten-wifi-disconnect".into())
        .spawn(move || {
            let _action_guard = action_guard;
            let _com = WifiWorkerCom::initialize();
            if !shutdown_w.load(Ordering::Acquire) {
                wifi::disconnect();
                for _ in 0..5 {
                    if shutdown_w.load(Ordering::Acquire) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(300));
                    if shutdown_w.load(Ordering::Acquire) {
                        break;
                    }
                    wifi::refresh(&st_w);
                    if st_w.lock().map(|g| g.wifi_ssid.is_empty()).unwrap_or(false) {
                        break;
                    }
                }
            }
            if let Ok(mut g) = st_w.lock() {
                g.wifi_disconnecting = false;
            }
            if shutdown_w.load(Ordering::Acquire) {
                publish_snapshot(&st_w, &published_w, &publish_seq_w);
            } else {
                publish_and_post(&st_w, &published_w, &publish_seq_w, notify_w.load(Ordering::Acquire));
            }
        });
    if spawned.is_err() {
        if let Ok(mut g) = state_bg.lock() {
            g.wifi_disconnecting = false;
        }
        publish_and_post(&state_bg, &published_bg, &publish_seq_bg, notify_bg.load(Ordering::Acquire));
    }
}

pub(crate) fn compute_service_wait_timeout(
    telemetry_active: bool,
    telemetry_remaining: Duration,
    med_remaining: Duration,
    slow_remaining: Duration,
) -> Duration {
    let next_poll = med_remaining.min(slow_remaining);
    if telemetry_active {
        telemetry_remaining.min(next_poll)
    } else {
        next_poll
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_snapshot_updates_without_accepting_stale_sequences() {
        let original = Arc::new(SystemState::default());
        let state = Arc::new(Mutex::new(SystemState {
            master_volume: 0.5,
            ..Default::default()
        }));
        let published = Arc::new(Mutex::new(PublishedState {
            seq: 0,
            snap: Arc::clone(&original),
        }));
        let seq = Arc::new(AtomicU64::new(0));

        publish_snapshot(&state, &published, &seq);
        assert_eq!(original.master_volume, 0.0);
        let snap = {
            let mut slot = published.lock().unwrap();
            assert_eq!(slot.seq, 1);
            assert_eq!(slot.snap.master_volume, 0.5);
            let stale = Arc::new(SystemState::default());
            assert!(Arc::ptr_eq(&slot.replace_if_current(0, Arc::clone(&stale)), &stale));
            assert_eq!(slot.seq, 1);
            Arc::clone(&slot.snap)
        };
        state.lock().unwrap().master_volume = 0.75;
        publish_snapshot(&state, &published, &seq);
        assert_eq!(snap.master_volume, 0.5);
        let slot = published.lock().unwrap();
        assert_eq!(slot.seq, 2);
        assert_eq!(slot.snap.master_volume, 0.75);
    }

    #[test]
    fn wifi_action_guard_excludes_reentry_and_releases_on_drop() {
        let guard = WifiActionGuard::try_acquire().expect("initial Wi-Fi action");
        assert!(WifiActionGuard::try_acquire().is_none());
        drop(guard);
        assert!(WifiActionGuard::try_acquire().is_some());
    }

    #[test]
    fn coalesce_slider_commands_keeps_latest_volume_and_preserves_others() {
        let (tx, rx) = mpsc::channel();
        tx.send(ServiceCmd::SetMasterVolume(0.2)).unwrap();
        tx.send(ServiceCmd::SetMasterVolume(0.5)).unwrap();
        tx.send(ServiceCmd::SetDefaultAudio("headphones".into(), false)).unwrap();
        tx.send(ServiceCmd::SetMasterVolume(0.85)).unwrap();

        let mut pending = None;
        let first = rx.recv().unwrap();
        let coalesced = coalesce_slider_commands(first, &rx, &mut pending);
        match coalesced {
            ServiceCmd::SetMasterVolume(v) => assert!((v - 0.5).abs() < 1e-4),
            _ => panic!("expected SetMasterVolume"),
        }
        assert!(matches!(pending, Some(ServiceCmd::SetDefaultAudio(_, false))));
        assert!(matches!(rx.try_recv(), Ok(ServiceCmd::SetMasterVolume(v)) if (v - 0.85).abs() < 1e-4));
    }

    #[test]
    fn service_wait_timeout_avoids_1s_wakeup_when_telemetry_off() {
        let med_rem = Duration::from_millis(1850);
        let slow_rem = Duration::from_secs(12);
        let t_off = compute_service_wait_timeout(false, Duration::from_secs(1), med_rem, slow_rem);
        assert_eq!(t_off, med_rem);
        let t_on = compute_service_wait_timeout(true, Duration::from_secs(1), med_rem, slow_rem);
        assert_eq!(t_on, Duration::from_secs(1));
        let overdue =
            compute_service_wait_timeout(false, Duration::from_secs(1), Duration::ZERO, slow_rem);
        assert_eq!(overdue, Duration::ZERO);
    }

    #[test]
    fn coalesce_slider_commands_coalesces_saved_app_volume_and_session_created() {
        let (tx, rx) = mpsc::channel();
        tx.send(ServiceCmd::SetSavedAppVolume("c:\\app\\a.exe".into(), 0.25)).unwrap();
        tx.send(ServiceCmd::SetSavedAppVolume("c:\\app\\a.exe".into(), 0.65)).unwrap();
        tx.send(ServiceCmd::SetSavedAppVolume("c:\\app\\b.exe".into(), 0.4)).unwrap();

        let mut pending = None;
        let first = rx.recv().unwrap();
        let coalesced = coalesce_slider_commands(first, &rx, &mut pending);
        assert!(matches!(
            coalesced,
            ServiceCmd::SetSavedAppVolume(ref k, v) if k == "c:\\app\\a.exe" && (v - 0.65).abs() < 1e-4
        ));
        assert!(matches!(
            pending,
            Some(ServiceCmd::SetSavedAppVolume(ref k, v)) if k == "c:\\app\\b.exe" && (v - 0.4).abs() < 1e-4
        ));

        let (tx2, rx2) = mpsc::channel();
        tx2.send(ServiceCmd::AudioSessionCreated).unwrap();
        tx2.send(ServiceCmd::AudioSessionCreated).unwrap();
        tx2.send(ServiceCmd::RefreshAudio).unwrap();
        let mut pending2 = None;
        let first2 = rx2.recv().unwrap();
        let coalesced2 = coalesce_slider_commands(first2, &rx2, &mut pending2);
        assert!(matches!(coalesced2, ServiceCmd::AudioSessionCreated));
        assert!(matches!(pending2, Some(ServiceCmd::RefreshAudio)));
    }
}
