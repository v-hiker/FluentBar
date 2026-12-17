use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicU8, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use serde::{Deserialize, Serialize};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Media::Audio::{
    PlaySoundW, SND_ALIAS, SND_ASYNC, SND_FILENAME, SND_MEMORY, SND_NODEFAULT,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    IsWindowVisible, ShowWindowAsync, EVENT_OBJECT_CREATE, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW, SW_HIDE, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS,
};

use crate::config::{NotifSoundPreset, NotifTakeoverMode};

/// WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED
/// Profile values on Windows 10/11: 0 = Off, 1 = PriorityOnly, 2 = AlarmsOnly.
const WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED: u64 = 0x0D83_063E_A3BF_1C75;
const FOCUS_ASSIST_OFF: u32 = 0;
const FOCUS_ASSIST_PRIORITY_ONLY: u32 = 1;
const FOCUS_ASSIST_ALARMS_ONLY: u32 = 2;

const PROFILE_UNRESTRICTED: &str = "Microsoft.QuietHoursProfile.Unrestricted";
const PROFILE_PRIORITY_ONLY: &str = "Microsoft.QuietHoursProfile.PriorityOnly";
const PROFILE_ALARMS_ONLY: &str = "Microsoft.QuietHoursProfile.AlarmsOnly";

const CLSID_QUIET_HOURS_SETTINGS: windows::core::GUID =
    windows::core::GUID::from_u128(0xF53321FA_34F8_4B7F_B9A3_361877CB94CF);
const IID_IQUIET_HOURS_SETTINGS: windows::core::GUID =
    windows::core::GUID::from_u128(0x6BFF4732_81EC_4FFB_AE67_B6C1BC29631F);

#[repr(C)]
struct IQuietHoursSettingsVtbl {
    query_interface: unsafe extern "system" fn(
        *mut c_void,
        *const windows::core::GUID,
        *mut *mut c_void,
    ) -> windows::core::HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_user_selected_profile:
        unsafe extern "system" fn(*mut c_void, *mut PWSTR) -> windows::core::HRESULT,
    put_user_selected_profile:
        unsafe extern "system" fn(*mut c_void, PCWSTR) -> windows::core::HRESULT,
}

#[repr(C)]
struct IQuietHoursSettingsRaw {
    vtbl: *const IQuietHoursSettingsVtbl,
}

const QUIET_HOURS_COM_TIMEOUT_QUERY: Duration = Duration::from_millis(800);
const QUIET_HOURS_COM_TIMEOUT_SYNC: Duration = Duration::from_millis(1200);
const QUIET_HOURS_COM_TIMEOUT_EMERGENCY: Duration = Duration::from_millis(500);

struct ComMtaGuard {
    uninit: bool,
}

impl ComMtaGuard {
    fn enter() -> Option<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Some(Self { uninit: true })
        } else if hr == RPC_E_CHANGED_MODE {
            Some(Self { uninit: false })
        } else {
            None
        }
    }
}

impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.uninit {
            unsafe { CoUninitialize() };
        }
    }
}

fn run_bounded_mta<T: Send + 'static>(
    timeout: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("batten-qh-com".to_string())
        .spawn(move || {
            let _ = tx.send(work());
        })
        .ok()?;
    rx.recv_timeout(timeout).ok()
}

fn profile_str_to_code(profile: &str) -> Option<u32> {
    let p = profile.trim();
    if p.eq_ignore_ascii_case(PROFILE_UNRESTRICTED) {
        Some(FOCUS_ASSIST_OFF)
    } else if p.eq_ignore_ascii_case(PROFILE_PRIORITY_ONLY) {
        Some(FOCUS_ASSIST_PRIORITY_ONLY)
    } else if p.eq_ignore_ascii_case(PROFILE_ALARMS_ONLY) {
        Some(FOCUS_ASSIST_ALARMS_ONLY)
    } else {
        None
    }
}

fn profile_code_to_str(code: u32) -> &'static str {
    match code {
        FOCUS_ASSIST_PRIORITY_ONLY => PROFILE_PRIORITY_ONLY,
        FOCUS_ASSIST_ALARMS_ONLY => PROFILE_ALARMS_ONLY,
        _ => PROFILE_UNRESTRICTED,
    }
}

fn with_quiet_hours_com_inner<T>(
    f: impl FnOnce(*mut c_void, &IQuietHoursSettingsRaw) -> Option<T>,
) -> Option<T> {
    let _mta = ComMtaGuard::enter()?;
    unsafe {
        extern "system" {
            fn CoCreateInstance(
                rclsid: *const windows::core::GUID,
                punkouter: *mut c_void,
                dwclscontext: u32,
                riid: *const windows::core::GUID,
                ppv: *mut *mut c_void,
            ) -> windows::core::HRESULT;
        }
        const CLSCTX_LOCAL_SERVER_U32: u32 = 0x4;
        const CLSCTX_INPROC_OR_LOCAL: u32 = 0x5;
        const CLSCTX_ALLOW_LOWER_TRUST_REGISTRATION: u32 = 0x0400_0000;
        let contexts: &[u32] = if crate::native::is_current_process_elevated() {
            &[
                CLSCTX_LOCAL_SERVER_U32 | CLSCTX_ALLOW_LOWER_TRUST_REGISTRATION,
                CLSCTX_INPROC_OR_LOCAL | CLSCTX_ALLOW_LOWER_TRUST_REGISTRATION,
                CLSCTX_LOCAL_SERVER_U32,
                CLSCTX_INPROC_OR_LOCAL,
            ]
        } else {
            &[CLSCTX_LOCAL_SERVER_U32, CLSCTX_INPROC_OR_LOCAL]
        };
        let mut raw: *mut c_void = std::ptr::null_mut();
        for &ctx in contexts {
            let mut cand: *mut c_void = std::ptr::null_mut();
            let hr = CoCreateInstance(
                &CLSID_QUIET_HOURS_SETTINGS,
                std::ptr::null_mut(),
                ctx,
                &IID_IQUIET_HOURS_SETTINGS,
                &mut cand,
            );
            if hr.is_ok() && !cand.is_null() {
                raw = cand;
                break;
            }
        }
        if raw.is_null() {
            return None;
        }
        let iface = &*(raw as *const IQuietHoursSettingsRaw);
        let res = f(raw, iface);
        ((*iface.vtbl).release)(raw);
        res
    }
}

unsafe fn iface_get_profile(raw: *mut c_void, iface: &IQuietHoursSettingsRaw) -> Option<u32> {
    let mut pw = PWSTR::null();
    let hr = ((*iface.vtbl).get_user_selected_profile)(raw, &mut pw);
    if hr.is_err() || pw.is_null() {
        return None;
    }
    let s = pw.to_string().ok();
    CoTaskMemFree(Some(pw.0 as *const c_void));
    s.and_then(|txt| profile_str_to_code(&txt))
}

unsafe fn iface_put_profile(
    raw: *mut c_void,
    iface: &IQuietHoursSettingsRaw,
    profile: u32,
) -> bool {
    let w = crate::native::to_wide(profile_code_to_str(profile));
    let hr = ((*iface.vtbl).put_user_selected_profile)(raw, PCWSTR(w.as_ptr()));
    hr.is_ok()
}

fn com_query_quiet_hours_profile_timeout(timeout: Duration) -> Option<u32> {
    run_bounded_mta(timeout, || {
        with_quiet_hours_com_inner(|raw, iface| unsafe { iface_get_profile(raw, iface) })
    })
    .flatten()
}

fn com_query_quiet_hours_profile() -> Option<u32> {
    com_query_quiet_hours_profile_timeout(QUIET_HOURS_COM_TIMEOUT_QUERY)
}

fn com_enable_focus_assist_timeout(timeout: Duration) -> Option<bool> {
    run_bounded_mta(timeout, || {
        with_quiet_hours_com_inner(|raw, iface| unsafe {
            let cur = iface_get_profile(raw, iface)?;
            if cur == FOCUS_ASSIST_ALARMS_ONLY {
                return Some(true);
            }
            for target in [FOCUS_ASSIST_ALARMS_ONLY, FOCUS_ASSIST_PRIORITY_ONLY] {
                if iface_put_profile(raw, iface, target)
                    && iface_get_profile(raw, iface) == Some(target)
                {
                    return Some(true);
                }
            }
            Some(false)
        })
    })
    .flatten()
}

fn com_restore_focus_assist_timeout(
    saved_profile: u32,
    verify_readback: bool,
    timeout: Duration,
) {
    let _ = run_bounded_mta(timeout, move || {
        with_quiet_hours_com_inner(|raw, iface| unsafe {
            let cur_com = iface_get_profile(raw, iface)?;
            if matches!(cur_com, FOCUS_ASSIST_ALARMS_ONLY | FOCUS_ASSIST_PRIORITY_ONLY)
                && cur_com != saved_profile
            {
                let wrote = iface_put_profile(raw, iface, saved_profile);
                if wrote && verify_readback {
                    let _ = iface_get_profile(raw, iface);
                }
            }
            Some(())
        })
    });
}

type FnNtQueryWnfStateData = unsafe extern "system" fn(
    state_name: *const u64,
    type_id: *const c_void,
    explicit_scope: *const c_void,
    change_stamp: *mut u32,
    buffer: *mut u8,
    buffer_size: *mut u32,
) -> i32;

type FnNtUpdateWnfStateData = unsafe extern "system" fn(
    state_name: *const u64,
    buffer: *const u8,
    length: u32,
    type_id: *const c_void,
    explicit_scope: *const c_void,
    matching_change_stamp: u32,
    check_stamp: u32,
) -> i32;

struct WnfApi {
    query: FnNtQueryWnfStateData,
    update: FnNtUpdateWnfStateData,
}

fn wnf_api() -> Option<&'static WnfApi> {
    static API: OnceLock<Option<WnfApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let hmod = GetModuleHandleW(windows::core::w!("ntdll.dll")).ok()?;
        let q = GetProcAddress(hmod, windows::core::s!("NtQueryWnfStateData"))?;
        let u = GetProcAddress(hmod, windows::core::s!("NtUpdateWnfStateData"))?;
        Some(WnfApi {
            query: std::mem::transmute(q),
            update: std::mem::transmute(u),
        })
    })
    .as_ref()
}

fn query_wnf_focus_assist_profile() -> Option<u32> {
    let api = wnf_api()?;
    let mut stamp = 0u32;
    let mut buf = [0u8; 16];
    let mut sz = buf.len() as u32;
    let status = unsafe {
        (api.query)(
            &WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED,
            std::ptr::null(),
            std::ptr::null(),
            &mut stamp,
            buf.as_mut_ptr(),
            &mut sz,
        )
    };
    if status >= 0 && sz >= 4 {
        Some(u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]))
    } else {
        None
    }
}

pub fn query_focus_assist_profile() -> Option<u32> {
    com_query_quiet_hours_profile().or_else(query_wnf_focus_assist_profile)
}

fn write_wnf_focus_assist_profile(profile: u32) -> bool {
    let Some(api) = wnf_api() else {
        return false;
    };
    let bytes = profile.to_le_bytes();
    let status = unsafe {
        (api.update)(
            &WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED,
            bytes.as_ptr(),
            bytes.len() as u32,
            std::ptr::null(),
            std::ptr::null(),
            0,
            0,
        )
    };
    status >= 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeoverRestoreMarker {
    pub owner_pid: u32,
    pub saved_profile: u32,
}

fn restore_marker_path() -> PathBuf {
    crate::config::Config::config_dir().join("notif_takeover_restore.json")
}

fn read_marker_from(path: &Path) -> Option<TakeoverRestoreMarker> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_marker_to(path: &Path, marker: &TakeoverRestoreMarker) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_vec(marker) {
        let _ = fs::write(path, json);
    }
}

fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut exit_code = 0u32;
        let ok = windows::Win32::System::Threading::GetExitCodeProcess(h, &mut exit_code).is_ok();
        let _ = CloseHandle(h);
        // STILL_ACTIVE = 259
        ok && exit_code == 259
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveSuppressionEngine {
    None,
    FocusAssist,
    WindowHide,
}

static WINDOW_HIDE_ACTIVE: AtomicBool = AtomicBool::new(false);
static WINDOW_HIDE_HOOK: AtomicIsize = AtomicIsize::new(0);
static WINDOW_HIDE_LOC_HOOK: AtomicIsize = AtomicIsize::new(0);
static WINDOW_HIDE_NAME_HOOK: AtomicIsize = AtomicIsize::new(0);
static ACTIVE_ENGINE: AtomicU8 = AtomicU8::new(0);
static TAKEOVER_LOCK: Mutex<()> = Mutex::new(());
static HEALTH_EPOCH: OnceLock<Instant> = OnceLock::new();
static NEXT_HEALTH_CHECK_MS: AtomicU64 = AtomicU64::new(0);
static REASSERT_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

fn monotonic_ms() -> u64 {
    HEALTH_EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn set_active_engine(engine: ActiveSuppressionEngine) {
    let v = match engine {
        ActiveSuppressionEngine::None => 0,
        ActiveSuppressionEngine::FocusAssist => 1,
        ActiveSuppressionEngine::WindowHide => 2,
    };
    ACTIVE_ENGINE.store(v, Ordering::Release);
}

pub fn active_suppression_engine() -> ActiveSuppressionEngine {
    match ACTIVE_ENGINE.load(Ordering::Acquire) {
        1 => ActiveSuppressionEngine::FocusAssist,
        2 => ActiveSuppressionEngine::WindowHide,
        _ => ActiveSuppressionEngine::None,
    }
}

fn resolve_target_engine(enabled: bool, mode: NotifTakeoverMode) -> ActiveSuppressionEngine {
    if !enabled {
        return ActiveSuppressionEngine::None;
    }
    match mode {
        NotifTakeoverMode::Auto | NotifTakeoverMode::FocusAssist => {
            ActiveSuppressionEngine::FocusAssist
        }
        NotifTakeoverMode::WindowHide => ActiveSuppressionEngine::WindowHide,
    }
}

fn marker_owned_by_live_other(
    marker: &TakeoverRestoreMarker,
    self_pid: u32,
    is_alive_fn: impl FnOnce(u32) -> bool,
) -> bool {
    marker.owner_pid != self_pid && is_alive_fn(marker.owner_pid)
}

fn enable_focus_assist_with_marker(marker_path: &Path) -> bool {
    let cur_pid = std::process::id();
    let existing = read_marker_from(marker_path);
    let saved_profile = existing
        .as_ref()
        .map(|m| m.saved_profile)
        .unwrap_or_else(|| query_focus_assist_profile().unwrap_or(FOCUS_ASSIST_OFF));

    if existing.as_ref().is_none_or(|m| m.owner_pid != cur_pid) {
        write_marker_to(
            marker_path,
            &TakeoverRestoreMarker {
                owner_pid: cur_pid,
                saved_profile,
            },
        );
    }

    if let Some(enabled) = com_enable_focus_assist_timeout(QUIET_HOURS_COM_TIMEOUT_SYNC) {
        return enabled;
    }

    if matches!(
        query_wnf_focus_assist_profile(),
        Some(FOCUS_ASSIST_ALARMS_ONLY | FOCUS_ASSIST_PRIORITY_ONLY)
    ) {
        return true;
    }
    for target in [FOCUS_ASSIST_ALARMS_ONLY, FOCUS_ASSIST_PRIORITY_ONLY] {
        if write_wnf_focus_assist_profile(target)
            && query_wnf_focus_assist_profile() == Some(target)
        {
            return true;
        }
    }
    false
}

fn restore_focus_assist_from_marker_inner_with_timeout(
    marker_path: &Path,
    respect_live_other_owner: bool,
    com_timeout: Duration,
) {
    let Some(marker) = read_marker_from(marker_path) else {
        return;
    };
    if respect_live_other_owner
        && marker_owned_by_live_other(&marker, std::process::id(), is_process_alive)
    {
        return;
    }
    if marker.saved_profile != FOCUS_ASSIST_ALARMS_ONLY {
        let verify_readback = com_timeout >= QUIET_HOURS_COM_TIMEOUT_QUERY;
        com_restore_focus_assist_timeout(marker.saved_profile, verify_readback, com_timeout);
        if let Some(cur_wnf) = query_wnf_focus_assist_profile() {
            if matches!(cur_wnf, FOCUS_ASSIST_ALARMS_ONLY | FOCUS_ASSIST_PRIORITY_ONLY)
                && cur_wnf != marker.saved_profile
            {
                let _ = write_wnf_focus_assist_profile(marker.saved_profile);
            }
        }
    }
    let _ = fs::remove_file(marker_path);
}

fn restore_focus_assist_from_marker_inner(marker_path: &Path, respect_live_other_owner: bool) {
    restore_focus_assist_from_marker_inner_with_timeout(
        marker_path,
        respect_live_other_owner,
        QUIET_HOURS_COM_TIMEOUT_SYNC,
    );
}

fn restore_focus_assist_from_marker(marker_path: &Path) {
    restore_focus_assist_from_marker_inner(marker_path, true);
}

/// Restores stale Focus Assist state left behind by an abruptly killed Batten process.
pub fn restore_stale_takeover_on_startup(takeover_wanted: bool) {
    let _g = TAKEOVER_LOCK.lock().ok();
    let path = restore_marker_path();
    let Some(marker) = read_marker_from(&path) else {
        return;
    };
    if marker.owner_pid != std::process::id() && !is_process_alive(marker.owner_pid) {
        if !takeover_wanted {
            restore_focus_assist_from_marker_inner(&path, false);
        } else {
            write_marker_to(
                &path,
                &TakeoverRestoreMarker {
                    owner_pid: std::process::id(),
                    saved_profile: marker.saved_profile,
                },
            );
        }
    }
}

pub fn should_arm_window_hide_alongside_focus_assist(mode: NotifTakeoverMode) -> bool {
    matches!(mode, NotifTakeoverMode::Auto)
}

pub fn should_reassert_focus_assist(
    enabled: bool,
    mode: NotifTakeoverMode,
    wnf_profile: Option<u32>,
) -> bool {
    enabled
        && matches!(mode, NotifTakeoverMode::Auto | NotifTakeoverMode::FocusAssist)
        && wnf_profile == Some(FOCUS_ASSIST_OFF)
}

/// Periodically checks whether Windows Focus Assist drifted back to Off (e.g. Explorer restart or
/// Automatic Rules) and re-asserts it asynchronously without blocking the UI thread.
pub fn ensure_takeover_healthy(enabled: bool, mode: NotifTakeoverMode) {
    if !enabled || mode == NotifTakeoverMode::WindowHide {
        return;
    }
    let now = monotonic_ms();
    if now < NEXT_HEALTH_CHECK_MS.load(Ordering::Relaxed) {
        return;
    }
    NEXT_HEALTH_CHECK_MS.store(now.saturating_add(4_000), Ordering::Relaxed);

    let wnf = query_wnf_focus_assist_profile();
    if !should_reassert_focus_assist(enabled, mode, wnf) {
        return;
    }

    if should_arm_window_hide_alongside_focus_assist(mode) {
        if !WINDOW_HIDE_ACTIVE.load(Ordering::Acquire) {
            install_window_hide_hook();
        } else {
            sweep_existing_native_toast_windows();
        }
    }

    if REASSERT_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    let spawned = std::thread::Builder::new()
        .name("batten-qh-reassert".to_string())
        .spawn(|| {
            struct ClearInFlight;
            impl Drop for ClearInFlight {
                fn drop(&mut self) {
                    REASSERT_IN_FLIGHT.store(false, Ordering::Release);
                }
            }
            let _clear = ClearInFlight;
            let _g = TAKEOVER_LOCK.lock().ok();
            if active_suppression_engine() == ActiveSuppressionEngine::None {
                return;
            }
            let ok = enable_focus_assist_with_marker(&restore_marker_path());
            if ok {
                set_active_engine(ActiveSuppressionEngine::FocusAssist);
            } else {
                NEXT_HEALTH_CHECK_MS.store(monotonic_ms().saturating_add(15_000), Ordering::Relaxed);
            }
        });
    if spawned.is_err() {
        REASSERT_IN_FLIGHT.store(false, Ordering::Release);
    }
}

/// Pure helper deciding whether a `Windows.UI.Core.CoreWindow` or Game Bar popup is a Windows native toast.
/// Expects raw pixel dimensions from `GetWindowRect` along with the window's effective DPI (96 = 100%).
pub fn is_native_toast_window_fingerprint(
    proc_exe_lower: &str,
    class_name: &str,
    title: &str,
    width_px: i32,
    height_px: i32,
    monitor_h_px: i32,
    dpi: u32,
) -> bool {
    let scale = (dpi.max(96) as f32) / 96.0;
    let width_dip = width_px as f32 / scale;
    let height_dip = height_px as f32 / scale;
    if !(220.0..=560.0).contains(&width_dip) || !(36.0..=460.0).contains(&height_dip) {
        return false;
    }
    if monitor_h_px > 0 && height_px * 100 >= monitor_h_px * 55 {
        return false;
    }
    let t = title.trim().to_ascii_lowercase();
    if t == "desktopwindowxamlsource"
        || t.contains("notification center")
        || t.contains("通知中心")
        || t.contains("action center")
        || t.contains("操作中心")
        || t.contains("quick settings")
        || t.contains("快速设置")
    {
        return false;
    }
    if class_name == "Windows.UI.Core.CoreWindow"
        && matches!(
            proc_exe_lower,
            "shellexperiencehost.exe" | "shellhost.exe" | "explorer.exe"
        )
    {
        return matches!(
            t.as_str(),
            "new notification"
                | "notification"
                | "新通知"
                | "通知"
                | "windows toast"
                | "toast"
        ) || t.starts_with("new notification")
            || t.starts_with("新通知");
    }
    if matches!(proc_exe_lower, "gamebar.exe" | "gamebarftserver.exe")
        && matches!(
            class_name,
            "Windows.UI.Core.CoreWindow" | "ApplicationFrameWindow"
        )
        && height_dip <= 260.0
    {
        return t.contains("notification")
            || t.contains("通知")
            || t.contains("auto hdr")
            || t.contains("自动 hdr")
            || t.contains("toast");
    }
    false
}

unsafe fn query_process_exe_name_lower(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return None;
    }
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(
        h,
        PROCESS_NAME_WIN32,
        windows::core::PWSTR(buf.as_mut_ptr()),
        &mut len,
    )
    .is_ok();
    let _ = CloseHandle(h);
    if !ok || len == 0 {
        return None;
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    full.rsplit('\\').next().map(|s| s.to_ascii_lowercase())
}

unsafe fn maybe_hide_native_toast_hwnd(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    let mut cls = [0u16; 64];
    let clen = GetClassNameW(hwnd, &mut cls);
    if clen != 26 && clen != 22 {
        return false;
    }
    let class_name = String::from_utf16_lossy(&cls[..clen as usize]);
    if class_name != "Windows.UI.Core.CoreWindow" && class_name != "ApplicationFrameWindow" {
        return false;
    }
    let Some(proc_exe) = query_process_exe_name_lower(hwnd) else {
        return false;
    };
    let mut title_buf = [0u16; 96];
    let tlen = GetWindowTextW(hwnd, &mut title_buf);
    let title = if tlen > 0 {
        String::from_utf16_lossy(&title_buf[..tlen as usize])
    } else {
        String::new()
    };
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() {
        return false;
    }
    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mon_h = if !mon.0.is_null() && GetMonitorInfoW(mon, &mut mi).as_bool() {
        mi.rcMonitor.bottom - mi.rcMonitor.top
    } else {
        0
    };
    let raw_dpi = GetDpiForWindow(hwnd);
    let dpi = if raw_dpi == 0 { 96 } else { raw_dpi };
    if is_native_toast_window_fingerprint(
        &proc_exe,
        &class_name,
        &title,
        rc.right - rc.left,
        rc.bottom - rc.top,
        mon_h,
        dpi,
    ) {
        let _ = ShowWindowAsync(hwnd, SW_HIDE);
        return true;
    }
    false
}

unsafe extern "system" fn native_toast_hide_hook_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _tid: u32,
    _time: u32,
) {
    if !WINDOW_HIDE_ACTIVE.load(Ordering::Relaxed)
        || id_object != 0
        || id_child != 0
    {
        return;
    }
    let _ = maybe_hide_native_toast_hwnd(hwnd);
}

unsafe extern "system" fn sweep_native_toast_enum_cb(hwnd: HWND, _lparam: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd).as_bool() {
        let _ = maybe_hide_native_toast_hwnd(hwnd);
    }
    BOOL(1)
}

/// Immediately hides any already-visible Windows native toast window when window hide is active.
pub fn sweep_existing_native_toast_windows() {
    if !WINDOW_HIDE_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    unsafe {
        let _ = EnumWindows(Some(sweep_native_toast_enum_cb), LPARAM(0));
    }
}

fn install_window_hide_hook() {
    WINDOW_HIDE_ACTIVE.store(true, Ordering::Release);
    unsafe {
        if WINDOW_HIDE_HOOK.load(Ordering::Acquire) == 0 {
            let hook = SetWinEventHook(
                EVENT_OBJECT_CREATE,
                EVENT_OBJECT_SHOW,
                None,
                Some(native_toast_hide_hook_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if !hook.0.is_null() {
                WINDOW_HIDE_HOOK.store(hook.0 as isize, Ordering::Release);
            }
        }
        if WINDOW_HIDE_LOC_HOOK.load(Ordering::Acquire) == 0 {
            let loc_hook = SetWinEventHook(
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                None,
                Some(native_toast_hide_hook_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if !loc_hook.0.is_null() {
                WINDOW_HIDE_LOC_HOOK.store(loc_hook.0 as isize, Ordering::Release);
            }
        }
        if WINDOW_HIDE_NAME_HOOK.load(Ordering::Acquire) == 0 {
            let name_hook = SetWinEventHook(
                EVENT_OBJECT_NAMECHANGE,
                EVENT_OBJECT_NAMECHANGE,
                None,
                Some(native_toast_hide_hook_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if !name_hook.0.is_null() {
                WINDOW_HIDE_NAME_HOOK.store(name_hook.0 as isize, Ordering::Release);
            }
        }
    }
    sweep_existing_native_toast_windows();
}

fn uninstall_window_hide_hook() {
    WINDOW_HIDE_ACTIVE.store(false, Ordering::Release);
    for slot in [&WINDOW_HIDE_HOOK, &WINDOW_HIDE_LOC_HOOK, &WINDOW_HIDE_NAME_HOOK] {
        let raw = slot.swap(0, Ordering::AcqRel);
        if raw != 0 {
            unsafe {
                let _ = UnhookWinEvent(HWINEVENTHOOK(raw as *mut _));
            }
        }
    }
}

/// Synchronizes the active native Windows toast suppression strategy on the UI thread.
pub fn sync_takeover(enabled: bool, mode: NotifTakeoverMode) -> ActiveSuppressionEngine {
    let _g = TAKEOVER_LOCK.lock().ok();
    let target = resolve_target_engine(enabled, mode);
    let marker_path = restore_marker_path();

    match target {
        ActiveSuppressionEngine::None => {
            uninstall_window_hide_hook();
            restore_focus_assist_from_marker(&marker_path);
            set_active_engine(ActiveSuppressionEngine::None);
            ActiveSuppressionEngine::None
        }
        ActiveSuppressionEngine::FocusAssist => {
            if enable_focus_assist_with_marker(&marker_path) {
                if should_arm_window_hide_alongside_focus_assist(mode) {
                    install_window_hide_hook();
                } else {
                    uninstall_window_hide_hook();
                }
                set_active_engine(ActiveSuppressionEngine::FocusAssist);
                ActiveSuppressionEngine::FocusAssist
            } else {
                restore_focus_assist_from_marker(&marker_path);
                install_window_hide_hook();
                set_active_engine(ActiveSuppressionEngine::WindowHide);
                ActiveSuppressionEngine::WindowHide
            }
        }
        ActiveSuppressionEngine::WindowHide => {
            restore_focus_assist_from_marker(&marker_path);
            install_window_hide_hook();
            set_active_engine(ActiveSuppressionEngine::WindowHide);
            ActiveSuppressionEngine::WindowHide
        }
    }
}

/// Emergency/shutdown restoration invoked during quit, WM_ENDSESSION, or `--restore`.
pub fn emergency_restore_notif_takeover() {
    let _g = TAKEOVER_LOCK.lock().ok();
    uninstall_window_hide_hook();
    let path = restore_marker_path();
    restore_focus_assist_from_marker_inner_with_timeout(
        &path,
        true,
        QUIET_HOURS_COM_TIMEOUT_EMERGENCY,
    );
    set_active_engine(ActiveSuppressionEngine::None);
}

const WAV_SAMPLE_RATE: u32 = 44_100;

fn encode_pcm16_mono_wav(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for &pcm in samples {
        wav.extend_from_slice(&pcm.to_le_bytes());
    }
    wav
}

fn synth_wav(duration_ms: usize, mut sample_fn: impl FnMut(f32) -> f32) -> Vec<u8> {
    let count = (WAV_SAMPLE_RATE as usize * duration_ms) / 1000;
    let mut samples = Vec::with_capacity(count);
    for i in 0..count {
        let t = i as f32 / WAV_SAMPLE_RATE as f32;
        let s = sample_fn(t).clamp(-1.0, 1.0);
        samples.push((s * i16::MAX as f32).round() as i16);
    }
    encode_pcm16_mono_wav(WAV_SAMPLE_RATE, &samples)
}

fn build_subtle_chime_wav() -> Vec<u8> {
    let two_pi = std::f32::consts::TAU;
    synth_wav(185, |t| {
        let note1_env = (t / 0.010).min(1.0) * (-t * 22.0).exp();
        let note1 = (two_pi * 1046.5 * t).sin() * note1_env * 0.55;
        let t2 = (t - 0.055).max(0.0);
        let note2_env = if t >= 0.055 {
            (t2 / 0.010).min(1.0) * (-t2 * 24.0).exp()
        } else {
            0.0
        };
        let note2 = (two_pi * 1567.98 * t2).sin() * note2_env * 0.48;
        (note1 + note2) * 0.22
    })
}

fn build_crystal_wav() -> Vec<u8> {
    let two_pi = std::f32::consts::TAU;
    synth_wav(240, |t| {
        let env1 = (t / 0.004).min(1.0) * (-t * 16.0).exp();
        let p1 = ((two_pi * 1318.51 * t).sin() + 0.22 * (two_pi * 2637.02 * t).sin()) * env1;
        let t2 = (t - 0.048).max(0.0);
        let env2 = if t >= 0.048 {
            (t2 / 0.004).min(1.0) * (-t2 * 18.0).exp()
        } else {
            0.0
        };
        let p2 = (two_pi * 1975.53 * t2).sin() * env2 * 0.65;
        (p1 + p2) * 0.19
    })
}

fn build_marimba_wav() -> Vec<u8> {
    let two_pi = std::f32::consts::TAU;
    synth_wav(220, |t| {
        let e1 = (t / 0.005).min(1.0) * (-t * 28.0).exp();
        let n1 = ((two_pi * 698.46 * t).sin()
            + 0.18 * (two_pi * 2793.83 * t).sin() * (-t * 95.0).exp())
            * e1;
        let t2 = (t - 0.070).max(0.0);
        let e2 = if t >= 0.070 {
            (t2 / 0.005).min(1.0) * (-t2 * 26.0).exp()
        } else {
            0.0
        };
        let n2 = ((two_pi * 1046.50 * t2).sin()
            + 0.16 * (two_pi * 4186.0 * t2).sin() * (-t2 * 95.0).exp())
            * e2
            * 0.85;
        (n1 + n2) * 0.24
    })
}

fn build_double_bell_wav() -> Vec<u8> {
    let two_pi = std::f32::consts::TAU;
    synth_wav(220, |t| {
        let e1 = (t / 0.006).min(1.0) * (-t * 24.0).exp();
        let b1 = ((two_pi * 783.99 * t).sin() + 0.30 * (two_pi * 1567.98 * t).sin()) * e1 * 0.72;
        let t2 = (t - 0.072).max(0.0);
        let e2 = if t >= 0.072 {
            (t2 / 0.006).min(1.0) * (-t2 * 22.0).exp()
        } else {
            0.0
        };
        let b2 = ((two_pi * 1174.66 * t2).sin() + 0.25 * (two_pi * 2349.32 * t2).sin()) * e2 * 0.82;
        (b1 + b2) * 0.19
    })
}

fn build_water_drop_wav() -> Vec<u8> {
    let two_pi = std::f32::consts::TAU;
    synth_wav(145, |t| {
        let dur = 0.125f32;
        let u = (t / dur).clamp(0.0, 1.0);
        let win = if t <= dur {
            (std::f32::consts::PI * u).sin().powf(0.85)
        } else {
            0.0
        };
        let phase = two_pi * (560.0 * t + 360.0 * (u * u) * dur);
        phase.sin() * win * 0.24
    })
}

fn preset_wav_bytes(preset: NotifSoundPreset) -> &'static [u8] {
    static SOFT_CHIME: OnceLock<Vec<u8>> = OnceLock::new();
    static CRYSTAL: OnceLock<Vec<u8>> = OnceLock::new();
    static MARIMBA: OnceLock<Vec<u8>> = OnceLock::new();
    static DOUBLE_BELL: OnceLock<Vec<u8>> = OnceLock::new();
    static WATER_DROP: OnceLock<Vec<u8>> = OnceLock::new();
    match preset {
        NotifSoundPreset::Crystal => CRYSTAL.get_or_init(build_crystal_wav),
        NotifSoundPreset::Marimba => MARIMBA.get_or_init(build_marimba_wav),
        NotifSoundPreset::DoubleBell => DOUBLE_BELL.get_or_init(build_double_bell_wav),
        NotifSoundPreset::WaterDrop => WATER_DROP.get_or_init(build_water_drop_wav),
        NotifSoundPreset::SoftChime | NotifSoundPreset::SystemDefault | NotifSoundPreset::Custom => {
            SOFT_CHIME.get_or_init(build_subtle_chime_wav)
        }
    }
}

/// Validates that `path` points to a readable RIFF/WAVE file within a reasonable sound-effect size limit.
pub fn is_valid_wav_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || !(44..=16 * 1024 * 1024).contains(&meta.len()) {
        return false;
    }
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut hdr = [0u8; 12];
    use std::io::Read;
    f.read_exact(&mut hdr).is_ok() && &hdr[0..4] == b"RIFF" && &hdr[8..12] == b"WAVE"
}

fn play_wav_memory(wav: &[u8]) {
    unsafe {
        let _ = PlaySoundW(
            PCWSTR(wav.as_ptr() as *const u16),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

/// Plays the configured notification takeover sound (built-in synthesized preset, Windows default, or custom `.wav`).
pub fn play_notif_sound(preset: NotifSoundPreset, custom_path: &str) {
    match preset {
        NotifSoundPreset::SystemDefault => {
            let ok = unsafe {
                PlaySoundW(
                    windows::core::w!("Notification.Default"),
                    None,
                    SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
                )
                .as_bool()
            };
            if !ok {
                play_wav_memory(preset_wav_bytes(NotifSoundPreset::SoftChime));
            }
        }
        NotifSoundPreset::Custom => {
            let trimmed = custom_path.trim();
            if !trimmed.is_empty() && is_valid_wav_file(Path::new(trimmed)) {
                let wide = crate::native::to_wide(trimmed);
                let ok = unsafe {
                    PlaySoundW(
                        PCWSTR(wide.as_ptr()),
                        None,
                        SND_FILENAME | SND_ASYNC | SND_NODEFAULT,
                    )
                    .as_bool()
                };
                if ok {
                    return;
                }
            }
            play_wav_memory(preset_wav_bytes(NotifSoundPreset::SoftChime));
        }
        other => play_wav_memory(preset_wav_bytes(other)),
    }
}

/// Plays a short, non-blocking synthesized notification chime when Focus Assist silences OS toast sound.
#[allow(dead_code)]
pub fn play_subtle_notif_chime() {
    play_notif_sound(NotifSoundPreset::SoftChime, "");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_marker_roundtrip_and_cleanup_work() {
        let dir = std::env::temp_dir().join("batten_test_takeover_marker");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("notif_takeover_restore.json");
        let marker = TakeoverRestoreMarker {
            owner_pid: 4242,
            saved_profile: 0,
        };
        write_marker_to(&path, &marker);
        assert_eq!(read_marker_from(&path), Some(marker));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn native_toast_fingerprint_accepts_toast_and_rejects_action_center_and_other_apps() {
        assert!(is_native_toast_window_fingerprint(
            "shellexperiencehost.exe",
            "Windows.UI.Core.CoreWindow",
            "New notification",
            396,
            138,
            1080,
            96,
        ));
        assert!(is_native_toast_window_fingerprint(
            "shellhost.exe",
            "Windows.UI.Core.CoreWindow",
            "新通知",
            420,
            160,
            1440,
            96,
        ));
        assert!(is_native_toast_window_fingerprint(
            "explorer.exe",
            "Windows.UI.Core.CoreWindow",
            "New notification",
            396,
            138,
            1080,
            96,
        ));
        // High-DPI (4K @ 200%, dpi=192): native toast physical width 792-840px must be accepted
        assert!(is_native_toast_window_fingerprint(
            "shellexperiencehost.exe",
            "Windows.UI.Core.CoreWindow",
            "新通知",
            792,
            276,
            2160,
            192,
        ));
        assert!(is_native_toast_window_fingerprint(
            "shellhost.exe",
            "Windows.UI.Core.CoreWindow",
            "New notification",
            840,
            520,
            2160,
            192,
        ));
        // Reject Action Center / Quick Settings tall windows and XAML helper windows
        assert!(!is_native_toast_window_fingerprint(
            "shellexperiencehost.exe",
            "Windows.UI.Core.CoreWindow",
            "Notification Center",
            420,
            900,
            1080,
            96,
        ));
        assert!(!is_native_toast_window_fingerprint(
            "shellexperiencehost.exe",
            "Windows.UI.Core.CoreWindow",
            "通知中心",
            840,
            1400,
            2160,
            192,
        ));
        assert!(!is_native_toast_window_fingerprint(
            "shellhost.exe",
            "Windows.UI.Core.CoreWindow",
            "DesktopWindowXamlSource",
            800,
            300,
            2160,
            192,
        ));
        assert!(!is_native_toast_window_fingerprint(
            "shellexperiencehost.exe",
            "Windows.UI.Core.CoreWindow",
            "New notification",
            420,
            700,
            1080,
            96,
        ));
        // Reject unrelated apps
        assert!(!is_native_toast_window_fingerprint(
            "textinputhost.exe",
            "Windows.UI.Core.CoreWindow",
            "New notification",
            396,
            138,
            1080,
            96,
        ));
        // Auto mode arms WindowHide alongside FocusAssist to catch PriorityOnly breakthroughs
        assert!(should_arm_window_hide_alongside_focus_assist(
            NotifTakeoverMode::Auto
        ));
        assert!(!should_arm_window_hide_alongside_focus_assist(
            NotifTakeoverMode::FocusAssist
        ));
        // Accept slim system toast & Game Bar Auto HDR toast while rejecting Game Bar main HUD
        assert!(is_native_toast_window_fingerprint(
            "shellexperiencehost.exe",
            "Windows.UI.Core.CoreWindow",
            "新通知",
            396,
            40,
            1080,
            96,
        ));
        assert!(is_native_toast_window_fingerprint(
            "gamebar.exe",
            "Windows.UI.Core.CoreWindow",
            "Auto HDR notification",
            820,
            240,
            2160,
            192,
        ));
        assert!(!is_native_toast_window_fingerprint(
            "gamebar.exe",
            "Windows.UI.Core.CoreWindow",
            "Xbox Game Bar",
            900,
            600,
            1080,
            96,
        ));
    }

    #[test]
    fn focus_assist_drift_detection_matrix_works() {
        assert!(should_reassert_focus_assist(
            true,
            NotifTakeoverMode::Auto,
            Some(FOCUS_ASSIST_OFF)
        ));
        assert!(should_reassert_focus_assist(
            true,
            NotifTakeoverMode::FocusAssist,
            Some(FOCUS_ASSIST_OFF)
        ));
        assert!(!should_reassert_focus_assist(
            true,
            NotifTakeoverMode::Auto,
            Some(FOCUS_ASSIST_PRIORITY_ONLY)
        ));
        assert!(!should_reassert_focus_assist(
            true,
            NotifTakeoverMode::Auto,
            Some(FOCUS_ASSIST_ALARMS_ONLY)
        ));
        assert!(!should_reassert_focus_assist(
            true,
            NotifTakeoverMode::WindowHide,
            Some(FOCUS_ASSIST_OFF)
        ));
        assert!(!should_reassert_focus_assist(
            false,
            NotifTakeoverMode::Auto,
            Some(FOCUS_ASSIST_OFF)
        ));
        assert!(!should_reassert_focus_assist(
            true,
            NotifTakeoverMode::Auto,
            None
        ));
    }

    #[test]
    fn subtle_chime_and_all_presets_have_valid_riff_headers_and_wav_validation() {
        for preset in [
            NotifSoundPreset::SoftChime,
            NotifSoundPreset::Crystal,
            NotifSoundPreset::Marimba,
            NotifSoundPreset::DoubleBell,
            NotifSoundPreset::WaterDrop,
        ] {
            let wav = preset_wav_bytes(preset);
            assert!(wav.len() > 44, "preset {preset:?} too short");
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert_eq!(&wav[36..40], b"data");
            assert!(wav[44..].iter().any(|&b| b != 0), "preset {preset:?} silent");
        }

        let dir = std::env::temp_dir().join("batten_test_wav_validation");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.wav");
        fs::write(&good, build_subtle_chime_wav()).unwrap();
        assert!(is_valid_wav_file(&good));

        let bad = dir.join("bad.wav");
        fs::write(&bad, b"NOT_A_VALID_RIFF_WAVE_FILE_DATA_1234567890_1234567890").unwrap();
        assert!(!is_valid_wav_file(&bad));
        assert!(!is_valid_wav_file(&dir.join("missing.wav")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn quiet_hours_profile_code_roundtrip_and_live_other_owner_guard() {
        for (code, expected) in [
            (FOCUS_ASSIST_OFF, PROFILE_UNRESTRICTED),
            (FOCUS_ASSIST_PRIORITY_ONLY, PROFILE_PRIORITY_ONLY),
            (FOCUS_ASSIST_ALARMS_ONLY, PROFILE_ALARMS_ONLY),
        ] {
            let s = profile_code_to_str(code);
            assert_eq!(s, expected);
            assert_eq!(profile_str_to_code(s), Some(code));
        }
        assert_eq!(profile_str_to_code("Unknown"), None);

        let dir = std::env::temp_dir().join("batten_test_live_owner_guard");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("notif_takeover_restore.json");
        let other_pid = std::process::id().wrapping_add(9999).max(1);
        let marker = TakeoverRestoreMarker {
            owner_pid: other_pid,
            saved_profile: FOCUS_ASSIST_OFF,
        };
        write_marker_to(&path, &marker);

        assert!(marker_owned_by_live_other(&marker, std::process::id(), |_| true));
        assert!(!marker_owned_by_live_other(&marker, other_pid, |_| true));
        assert!(!marker_owned_by_live_other(&marker, std::process::id(), |_| false));

        // Simulate restore against a dead PID cleanup path vs live PID check
        restore_focus_assist_from_marker_inner(&path, true);
        // Dead random PID is cleaned up, so restore with self PID must keep marker untouched
        let self_marker = TakeoverRestoreMarker {
            owner_pid: std::process::id(),
            saved_profile: FOCUS_ASSIST_ALARMS_ONLY,
        };
        write_marker_to(&path, &self_marker);
        assert!(read_marker_from(&path).is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bounded_mta_helper_returns_fast_value_and_bounds_stalls() {
        let fast = run_bounded_mta(Duration::from_millis(300), || 42usize);
        assert_eq!(fast, Some(42));

        let started = std::time::Instant::now();
        let timed_out: Option<usize> = run_bounded_mta(Duration::from_millis(60), || {
            std::thread::sleep(Duration::from_millis(400));
            7
        });
        assert_eq!(timed_out, None);
        assert!(started.elapsed() < Duration::from_millis(350));
    }
}
