use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use windows::core::{implement, GUID, HRESULT, Interface, PCWSTR, PROPVARIANT, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateActive,
    AudioSessionStateExpired, IAudioSessionControl, IAudioSessionControl2, IAudioSessionManager2,
    IMMDevice, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
    ISimpleAudioVolume, MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE,
    KEY_READ, REG_DWORD, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

use crate::native::to_wide;
use crate::services::{AppAudioSession, AudioEndpointInfo, ServiceCmd, SystemState};

// PKEY_Device_ContainerId: {8c7ed206-3f8a-4827-b3ab-ae9e1faefc6c}, pid 2
const PKEY_CONTAINER_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c),
    pid: 2,
};

const BATTEN_AUDIO_CTX_GUID: GUID = GUID::from_u128(0x9b5a14d2_8e31_4f7a_9c62_0d8a5e7b31c4);

// Undocumented PolicyConfig COM class & interface used by EarTrumpet / SoundSwitch
const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

#[repr(C)]
struct IPolicyConfigVtbl {
    // IUnknown
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    // IPolicyConfig (slots 3..13)
    get_mix_format: *const c_void,
    get_device_format: *const c_void,
    reset_device_format: *const c_void,
    set_device_format: *const c_void,
    get_processing_period: *const c_void,
    set_processing_period: *const c_void,
    get_share_mode: *const c_void,
    set_share_mode: *const c_void,
    get_property_value: *const c_void,
    set_property_value: *const c_void,
    set_default_endpoint: unsafe extern "system" fn(*mut c_void, PCWSTR, u32) -> HRESULT,
    set_endpoint_visibility: *const c_void,
}

#[repr(C)]
struct RawComObj {
    vtbl: *const IPolicyConfigVtbl,
}

#[implement(IMMNotificationClient)]
struct AudioNotifClient {
    tx: Sender<ServiceCmd>,
}

impl IMMNotificationClient_Impl for AudioNotifClient_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> windows::core::Result<()> {
        let _ = self.tx.send(ServiceCmd::RefreshAudio);
        let _ = self.tx.send(ServiceCmd::RefreshBluetooth);
        Ok(())
    }
    fn OnDeviceAdded(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.tx.send(ServiceCmd::RefreshAudio);
        let _ = self.tx.send(ServiceCmd::RefreshBluetooth);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.tx.send(ServiceCmd::RefreshAudio);
        let _ = self.tx.send(ServiceCmd::RefreshBluetooth);
        Ok(())
    }
    fn OnDefaultDeviceChanged(
        &self,
        _flow: windows::Win32::Media::Audio::EDataFlow,
        _role: windows::Win32::Media::Audio::ERole,
        _id: &PCWSTR,
    ) -> windows::core::Result<()> {
        let _ = self.tx.send(ServiceCmd::RefreshAudio);
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _id: &PCWSTR, _key: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

pub struct NotificationRegistration {
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
}

impl Drop for NotificationRegistration {
    fn drop(&mut self) {
        unsafe {
            let _ = self.enumerator.UnregisterEndpointNotificationCallback(&self.client);
        }
    }
}

pub fn register_notifications(tx: Sender<ServiceCmd>) -> Option<NotificationRegistration> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let client: IMMNotificationClient = AudioNotifClient { tx }.into();
        enumerator.RegisterEndpointNotificationCallback(&client).ok()?;
        Some(NotificationRegistration { enumerator, client })
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct MasterVolCallback {
    state: Arc<Mutex<SystemState>>,
    notify_raw: Arc<AtomicIsize>,
    shutdown_flag: Arc<AtomicBool>,
    last_synced_muted: AtomicU8,
}

impl IAudioEndpointVolumeCallback_Impl for MasterVolCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if pnotify.is_null() || self.shutdown_flag.load(Ordering::Acquire) {
            return Ok(());
        }
        let (vol, muted, from_self) = unsafe {
            (
                (*pnotify).fMasterVolume.clamp(0.0, 1.0),
                (*pnotify).bMuted.as_bool(),
                (*pnotify).guidEventContext == BATTEN_AUDIO_CTX_GUID,
            )
        };
        if let Ok(mut g) = self.state.lock() {
            g.master_volume = vol;
            g.master_muted = muted;
            g.audio_available = true;
            for s in &mut g.app_sessions {
                if s.is_default_device {
                    s.device_volume = vol;
                    s.device_muted = muted;
                }
            }
        }
        let prev = self.last_synced_muted.swap(u8::from(muted), Ordering::AcqRel);
        if !from_self && prev != u8::from(muted) && !self.shutdown_flag.load(Ordering::Acquire) {
            let _ = std::thread::Builder::new()
                .name("batten-bt-mute-sync".into())
                .spawn(move || unsafe {
                    let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                    if let Ok(enumerator) =
                        CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    {
                        sync_companion_render_endpoints(&enumerator, None, Some(muted));
                    }
                    if hr.is_ok() {
                        CoUninitialize();
                    }
                });
        }
        let hwnd_raw = self.notify_raw.load(Ordering::Acquire);
        if hwnd_raw != 0 && !self.shutdown_flag.load(Ordering::Acquire) {
            crate::services::post_update_hwnd(hwnd_raw);
        }
        Ok(())
    }
}

pub struct MasterVolumeSubscription {
    ep: IAudioEndpointVolume,
    cb: IAudioEndpointVolumeCallback,
    pub device_id: String,
}

impl Drop for MasterVolumeSubscription {
    fn drop(&mut self) {
        unsafe {
            let _ = self.ep.UnregisterControlChangeNotify(&self.cb);
        }
    }
}

thread_local! {
    static AUDIO_ENUMERATOR_CACHE: std::cell::RefCell<Option<IMMDeviceEnumerator>> =
        const { std::cell::RefCell::new(None) };
}

unsafe fn cached_device_enumerator() -> Result<IMMDeviceEnumerator, windows::core::Error> {
    if let Some(hit) =
        AUDIO_ENUMERATOR_CACHE.with(|c| c.try_borrow().ok().and_then(|g| g.clone()))
    {
        return Ok(hit);
    }
    let created: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    AUDIO_ENUMERATOR_CACHE.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            *g = Some(created.clone());
        }
    });
    Ok(created)
}

unsafe fn invalidate_cached_device_enumerator() {
    AUDIO_ENUMERATOR_CACHE.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            *g = None;
        }
    });
}

pub(crate) fn clear_thread_cache() {
    AUDIO_ENUMERATOR_CACHE.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            *g = None;
        }
    });
}

pub fn current_default_render_id() -> String {
    unsafe {
        let Ok(enumerator) = cached_device_enumerator() else {
            return String::new();
        };
        match enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
            Ok(d) => get_device_id(&d),
            Err(_) => {
                invalidate_cached_device_enumerator();
                cached_device_enumerator()
                    .ok()
                    .and_then(|e| e.GetDefaultAudioEndpoint(eRender, eConsole).ok())
                    .map(|d| get_device_id(&d))
                    .unwrap_or_default()
            }
        }
    }
}

pub fn subscribe_master_volume(
    state: Arc<Mutex<SystemState>>,
    notify_raw: Arc<AtomicIsize>,
    shutdown_flag: Arc<AtomicBool>,
) -> Option<MasterVolumeSubscription> {
    if shutdown_flag.load(Ordering::Acquire) {
        return None;
    }
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let device_id = get_device_id(&dev);
        let ep: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).ok()?;
        if shutdown_flag.load(Ordering::Acquire) {
            return None;
        }
        let init_muted = ep.GetMute().map(|b| u8::from(b.as_bool())).unwrap_or(2);
        let cb: IAudioEndpointVolumeCallback = MasterVolCallback {
            state,
            notify_raw,
            shutdown_flag: Arc::clone(&shutdown_flag),
            last_synced_muted: AtomicU8::new(init_muted),
        }
        .into();
        ep.RegisterControlChangeNotify(&cb).ok()?;
        let sub = MasterVolumeSubscription { ep, cb, device_id };
        if shutdown_flag.load(Ordering::Acquire) {
            drop(sub);
            return None;
        }
        Some(sub)
    }
}

unsafe fn get_device_id(dev: &IMMDevice) -> String {
    if let Ok(pwstr) = dev.GetId() {
        let s = pwstr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        s
    } else {
        String::new()
    }
}

unsafe fn get_device_name_and_container(dev: &IMMDevice) -> (String, String) {
    let mut name = String::from("Audio Device");
    let mut container = String::new();
    if let Ok(store) = dev.OpenPropertyStore(STGM_READ) {
        if let Ok(mut pv) = store.GetValue(&PKEY_Device_FriendlyName) {
            let s = propvariant_to_string(&pv);
            if !s.is_empty() {
                name = s;
            }
            let _ = PropVariantClear(&mut pv);
        }
        if let Ok(mut pv) = store.GetValue(&PKEY_CONTAINER_ID) {
            container = propvariant_to_guid_string(&pv);
            let _ = PropVariantClear(&mut pv);
        }
    }
    (name, container)
}

unsafe fn propvariant_to_string(pv: &PROPVARIANT) -> String {
    if let Ok(s) = windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc(pv) {
        let out = s.to_string().unwrap_or_default();
        CoTaskMemFree(Some(s.0 as *const _));
        out
    } else {
        String::new()
    }
}

unsafe fn propvariant_to_guid_string(pv: &PROPVARIANT) -> String {
    if let Ok(g) = windows::Win32::System::Com::StructuredStorage::PropVariantToGUID(pv) {
        format!("{:?}", g).to_lowercase()
    } else {
        propvariant_to_string(pv).to_lowercase()
    }
}

pub fn refresh(state: &Arc<Mutex<SystemState>>) {
    unsafe {
        let Ok(mut enumerator) = cached_device_enumerator() else {
            return;
        };
        if enumerator.GetDefaultAudioEndpoint(eRender, eConsole).is_err() {
            invalidate_cached_device_enumerator();
            if let Ok(fresh) = cached_device_enumerator() {
                enumerator = fresh;
            }
        }

        let default_render_id = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .ok()
            .map(|d| get_device_id(&d))
            .unwrap_or_default();

        let default_capture_id = enumerator
            .GetDefaultAudioEndpoint(eCapture, eConsole)
            .ok()
            .map(|d| get_device_id(&d))
            .unwrap_or_default();

        let (master_vol, master_muted, audio_ok) = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .ok()
            .and_then(|dev| dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok())
            .map(|ep| {
                let v = ep.GetMasterVolumeLevelScalar().unwrap_or(0.5);
                let m = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                (v, m, true)
            })
            .unwrap_or((0.5, false, false));

        let (input_vol, input_muted, input_ok) = enumerator
            .GetDefaultAudioEndpoint(eCapture, eConsole)
            .ok()
            .and_then(|dev| dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok())
            .map(|ep| {
                let v = ep.GetMasterVolumeLevelScalar().unwrap_or(0.5);
                let m = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                (v, m, true)
            })
            .unwrap_or((0.5, false, false));

        let outputs = enumerate_endpoints(&enumerator, eRender, &default_render_id, false);
        let inputs = enumerate_endpoints(&enumerator, eCapture, &default_capture_id, true);
        let sessions = enumerate_sessions(&enumerator);

        if let Ok(mut g) = state.lock() {
            g.master_volume = master_vol;
            g.master_muted = master_muted;
            g.audio_available = audio_ok;
            g.input_volume = input_vol;
            g.input_muted = input_muted;
            g.input_available = input_ok;
            g.audio_outputs = outputs;
            g.audio_inputs = inputs;
            g.app_sessions = sessions;
        }
    }
}

pub fn refresh_sessions_only(state: &Arc<Mutex<SystemState>>) {
    unsafe {
        let Ok(enumerator) = cached_device_enumerator() else {
            return;
        };
        let sessions = enumerate_sessions(&enumerator);
        if let Ok(mut g) = state.lock() {
            g.app_sessions = sessions;
        }
    }
}

unsafe fn enumerate_endpoints(
    enumerator: &IMMDeviceEnumerator,
    flow: windows::Win32::Media::Audio::EDataFlow,
    default_id: &str,
    is_input: bool,
) -> Vec<AudioEndpointInfo> {
    let mut out = Vec::new();
    let Ok(col) = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
        return out;
    };
    let count = col.GetCount().unwrap_or(0);
    for i in 0..count {
        if let Ok(dev) = col.Item(i) {
            let id = get_device_id(&dev);
            let (name, container_id) = get_device_name_and_container(&dev);
            out.push(AudioEndpointInfo {
                is_default: id == default_id,
                id,
                name,
                is_input,
                container_id,
            });
        }
    }
    out.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.name.cmp(&b.name)));
    out
}

const LINKED_RENDER_PARENT_PROP: &str = "{b3f8fa53-0004-438e-9003-51a46e139bfc},41";
const MMDEV_RENDER_REG_ROOT: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";

unsafe fn read_reg_dword(hkey: HKEY, name: &str) -> Option<u32> {
    let name_w = to_wide(name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut buf = [0u8; 4];
    let mut len = buf.len() as u32;
    if RegQueryValueExW(
        hkey,
        PCWSTR(name_w.as_ptr()),
        None,
        Some(&mut ty),
        Some(buf.as_mut_ptr()),
        Some(&mut len),
    )
    .is_ok()
        && ty == REG_DWORD
        && len == 4
    {
        Some(u32::from_le_bytes(buf))
    } else {
        None
    }
}

unsafe fn read_reg_sz(hkey: HKEY, name: &str) -> Option<String> {
    let name_w = to_wide(name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut len = 0u32;
    if RegQueryValueExW(
        hkey,
        PCWSTR(name_w.as_ptr()),
        None,
        Some(&mut ty),
        None,
        Some(&mut len),
    )
    .is_err()
        || ty != REG_SZ
        || len < 2
    {
        return None;
    }
    let mut buf = vec![0u16; (len as usize).div_ceil(2)];
    let mut actual = (buf.len() * 2) as u32;
    if RegQueryValueExW(
        hkey,
        PCWSTR(name_w.as_ptr()),
        None,
        Some(&mut ty),
        Some(buf.as_mut_ptr() as *mut u8),
        Some(&mut actual),
    )
    .is_err()
    {
        return None;
    }
    let used = (actual as usize / 2).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..used]);
    Some(s.trim_end_matches('\0').trim().to_string())
}

/// Discovers active hidden Bluetooth Hands-Free render endpoints linked to `primary_id`
/// (same physical hardware `ContainerId` and Windows 11 unified-audio parent link property).
unsafe fn find_linked_hidden_render_endpoints(
    enumerator: &IMMDeviceEnumerator,
    primary_id: &str,
    primary_container_id: &str,
) -> Vec<IMMDevice> {
    let mut out = Vec::new();
    if primary_id.is_empty() {
        return out;
    }
    let root_w = to_wide(MMDEV_RENDER_REG_ROOT);
    let mut root_key = HKEY::default();
    if RegOpenKeyExW(
        HKEY_LOCAL_MACHINE,
        PCWSTR(root_w.as_ptr()),
        0,
        KEY_READ,
        &mut root_key,
    )
    .is_err()
    {
        return out;
    }
    let mut idx = 0u32;
    loop {
        let mut sub_buf = [0u16; 128];
        let mut sub_len = sub_buf.len() as u32;
        if RegEnumKeyExW(
            root_key,
            idx,
            PWSTR(sub_buf.as_mut_ptr()),
            &mut sub_len,
            None,
            PWSTR::null(),
            None,
            None,
        )
        .is_err()
        {
            break;
        }
        idx += 1;
        let sub = String::from_utf16_lossy(&sub_buf[..sub_len as usize]);
        let full_id = format!("{{0.0.0.00000000}}.{sub}");
        if full_id.eq_ignore_ascii_case(primary_id) {
            continue;
        }
        let sub_w = to_wide(&sub);
        let mut dev_key = HKEY::default();
        if RegOpenKeyExW(root_key, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut dev_key).is_err() {
            continue;
        }
        let state = read_reg_dword(dev_key, "DeviceState").unwrap_or(0);
        let linked_to_primary = if state == DEVICE_STATE_ACTIVE.0 {
            let props_w = to_wide("Properties");
            let mut props_key = HKEY::default();
            let hit = if RegOpenKeyExW(dev_key, PCWSTR(props_w.as_ptr()), 0, KEY_READ, &mut props_key).is_ok() {
                let val = read_reg_sz(props_key, LINKED_RENDER_PARENT_PROP).unwrap_or_default();
                let _ = RegCloseKey(props_key);
                val.eq_ignore_ascii_case(primary_id)
            } else {
                false
            };
            hit
        } else {
            false
        };
        let _ = RegCloseKey(dev_key);
        if !linked_to_primary {
            continue;
        }
        let id_w = to_wide(&full_id);
        if let Ok(dev) = enumerator.GetDevice(PCWSTR(id_w.as_ptr())) {
            let (_, cid) = get_device_name_and_container(&dev);
            if primary_container_id.is_empty() || cid.is_empty() || cid == primary_container_id {
                out.push(dev);
            }
        }
    }
    let _ = RegCloseKey(root_key);
    out
}

unsafe fn collect_companion_endpoints_for_default(
    enumerator: &IMMDeviceEnumerator,
    primary_dev: &IMMDevice,
) -> Vec<IMMDevice> {
    let mut comps = Vec::new();
    let mut seen = HashSet::new();
    let primary_id = get_device_id(primary_dev);
    let (_, primary_cid) = get_device_name_and_container(primary_dev);
    if !primary_id.is_empty() {
        seen.insert(primary_id.to_ascii_lowercase());
    }
    if let Ok(comm_dev) = enumerator.GetDefaultAudioEndpoint(eRender, eCommunications) {
        let cid_id = get_device_id(&comm_dev);
        let (_, comm_cid) = get_device_name_and_container(&comm_dev);
        if !cid_id.is_empty()
            && !cid_id.eq_ignore_ascii_case(&primary_id)
            && !primary_cid.is_empty()
            && comm_cid == primary_cid
            && seen.insert(cid_id.to_ascii_lowercase())
        {
            comps.push(comm_dev);
        }
    }
    for linked in find_linked_hidden_render_endpoints(enumerator, &primary_id, &primary_cid) {
        let lid = get_device_id(&linked);
        if !lid.is_empty() && seen.insert(lid.to_ascii_lowercase()) {
            comps.push(linked);
        }
    }
    comps
}

unsafe fn sync_companion_render_endpoints(
    enumerator: &IMMDeviceEnumerator,
    level: Option<f32>,
    mute: Option<bool>,
) {
    let Ok(primary_dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
        return;
    };
    for comp in collect_companion_endpoints_for_default(enumerator, &primary_dev) {
        if let Ok(ep) = comp.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
            if let Some(target_vol) = level {
                let cur = ep.GetMasterVolumeLevelScalar().unwrap_or(target_vol);
                if (cur - target_vol).abs() > 0.005 {
                    let _ = ep.SetMasterVolumeLevelScalar(target_vol, &BATTEN_AUDIO_CTX_GUID);
                }
            }
            if let Some(target_mute) = mute {
                let cur_m = ep.GetMute().map(|b| b.as_bool()).unwrap_or(!target_mute);
                if cur_m != target_mute {
                    let _ = ep.SetMute(target_mute, &BATTEN_AUDIO_CTX_GUID);
                }
            }
        }
    }
}

unsafe fn collect_render_devices(enumerator: &IMMDeviceEnumerator) -> Vec<IMMDevice> {
    let mut devs = Vec::new();
    let mut seen = HashSet::new();
    let mut console_dev: Option<IMMDevice> = None;
    for role in [eConsole, eMultimedia, eCommunications] {
        if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eRender, role) {
            let id = get_device_id(&dev).to_ascii_lowercase();
            if role == eConsole {
                if let Ok(cdev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                    console_dev = Some(cdev);
                }
            }
            if seen.insert(id) {
                devs.push(dev);
            }
        }
    }
    if let Some(cdev) = console_dev.as_ref() {
        for linked in find_linked_hidden_render_endpoints(
            enumerator,
            &get_device_id(cdev),
            &get_device_name_and_container(cdev).1,
        ) {
            let id = get_device_id(&linked).to_ascii_lowercase();
            if seen.insert(id) {
                devs.push(linked);
            }
        }
    }
    if let Ok(col) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
        let count = col.GetCount().unwrap_or(0);
        for i in 0..count {
            if let Ok(dev) = col.Item(i) {
                let id = get_device_id(&dev).to_ascii_lowercase();
                if seen.insert(id) {
                    devs.push(dev);
                }
            }
        }
    }
    devs
}

pub fn resolve_app_mixer_display(
    sess_vol: f32,
    sess_muted: bool,
    ep_vol: f32,
    ep_muted: bool,
) -> (f32, bool, bool) {
    let icon_muted = sess_muted || ep_muted;
    let silenced_by_master = !sess_muted && (ep_muted || ep_vol <= 0.005);
    let slider_frac = if sess_muted {
        0.0
    } else {
        sess_vol.clamp(0.0, 1.0)
    };
    (slider_frac, icon_muted, silenced_by_master)
}

unsafe fn enumerate_sessions(enumerator: &IMMDeviceEnumerator) -> Vec<AppAudioSession> {
    let mut out: Vec<AppAudioSession> = Vec::new();
    let mut group_idx: HashMap<String, usize> = HashMap::new();
    let mut seen_sids = HashSet::new();
    let default_render_id = enumerator
        .GetDefaultAudioEndpoint(eRender, eConsole)
        .ok()
        .map(|d| get_device_id(&d))
        .unwrap_or_default();

    for dev in collect_render_devices(enumerator) {
        let dev_id = get_device_id(&dev);
        let (dev_name, _) = get_device_name_and_container(&dev);
        let is_default_device = !default_render_id.is_empty()
            && dev_id.eq_ignore_ascii_case(&default_render_id);
        let (dev_vol, dev_muted) = dev
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()
            .map(|ep| {
                let v = ep.GetMasterVolumeLevelScalar().unwrap_or(1.0);
                let m = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                (v, m)
            })
            .unwrap_or((1.0, false));

        let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            continue;
        };
        let Ok(list) = mgr.GetSessionEnumerator() else {
            continue;
        };
        let count = list.GetCount().unwrap_or(0);
        for i in 0..count {
            let Ok(ctrl): Result<IAudioSessionControl, _> = list.GetSession(i) else {
                continue;
            };
            let state = ctrl.GetState().ok();
            if state == Some(AudioSessionStateExpired) {
                continue;
            }
            let is_active = state == Some(AudioSessionStateActive);

            let Ok(ctrl2): Result<IAudioSessionControl2, _> = ctrl.cast() else {
                continue;
            };
            if ctrl2.IsSystemSoundsSession() == S_OK {
                continue;
            }
            let pid = ctrl2.GetProcessId().unwrap_or(0);
            if pid == 0 {
                continue;
            }
            let sid = ctrl2
                .GetSessionInstanceIdentifier()
                .ok()
                .map(|p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const _));
                    s
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("pid:{pid}"));
            if !seen_sids.insert(sid.clone()) {
                continue;
            }

            let proc_info = process_info_from_pid(pid);
            let (proc_name, exe_path) = proc_info.unwrap_or_default();

            let mut name = ctrl
                .GetDisplayName()
                .ok()
                .map(|p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const _));
                    s
                })
                .unwrap_or_default();
            if name.is_empty() || name.starts_with('@') {
                if !proc_name.is_empty() {
                    name = proc_name;
                } else {
                    name = format!("PID {pid}");
                }
            }

            let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            let v = vol.GetMasterVolume().unwrap_or(1.0);
            let m = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);

            let app_key = if !exe_path.is_empty() {
                exe_path.to_lowercase()
            } else {
                format!("pid:{pid}")
            };
            let group_key = format!("{}|{}", dev_id.to_ascii_lowercase(), app_key);

            if let Some(&idx) = group_idx.get(&group_key) {
                let existing = &mut out[idx];
                if !existing.session_ids.contains(&sid) {
                    existing.session_ids.push(sid);
                }
                if is_active && !existing.is_active {
                    existing.is_active = true;
                    existing.volume = v;
                    existing.muted = m;
                }
            } else {
                group_idx.insert(group_key, out.len());
                out.push(AppAudioSession {
                    pid,
                    id: sid.clone(),
                    name,
                    exe_path,
                    is_active,
                    volume: v,
                    muted: m,
                    session_ids: vec![sid],
                    device_id: dev_id.clone(),
                    device_name: dev_name.clone(),
                    device_volume: dev_vol,
                    device_muted: dev_muted,
                    is_default_device,
                });
            }
        }
    }

    out.sort_by(|a, b| {
        b.is_default_device
            .cmp(&a.is_default_device)
            .then_with(|| b.is_active.cmp(&a.is_active))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

unsafe fn process_info_from_pid(pid: u32) -> Option<(String, String)> {
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
    let _ = CloseHandle(h);
    if !ok || len == 0 {
        return None;
    }
    let full_path = String::from_utf16_lossy(&buf[..len as usize]);
    let stem = Path::new(&full_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim();
    if stem.is_empty() {
        return None;
    }
    let friendly = match stem.to_ascii_lowercase().as_str() {
        "chrome" => "Google Chrome".to_string(),
        "msedge" => "Microsoft Edge".to_string(),
        "firefox" => "Firefox".to_string(),
        "cloudmusic" => "网易云音乐".to_string(),
        "qqmusic" => "QQ 音乐".to_string(),
        "potplayermini64" | "potplayermini" => "PotPlayer".to_string(),
        _ => stem.to_string(),
    };
    Some((friendly, full_path))
}

pub fn set_master_volume(state: &Arc<Mutex<SystemState>>, level: f32) {
    let clamped = level.clamp(0.0, 1.0);
    let unmute = clamped > 0.01;
    unsafe {
        if let Ok(enumerator) = cached_device_enumerator() {
            if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                if let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let _ = ep.SetMasterVolumeLevelScalar(clamped, &BATTEN_AUDIO_CTX_GUID);
                    if unmute {
                        let _ = ep.SetMute(false, &BATTEN_AUDIO_CTX_GUID);
                    }
                }
            }
            sync_companion_render_endpoints(
                &enumerator,
                Some(clamped),
                if unmute { Some(false) } else { None },
            );
        }
    }
    if let Ok(mut g) = state.lock() {
        g.master_volume = clamped;
        if unmute {
            g.master_muted = false;
        }
        for s in &mut g.app_sessions {
            if s.is_default_device {
                s.device_volume = clamped;
                if unmute {
                    s.device_muted = false;
                }
            }
        }
    }
}

pub fn toggle_mute(state: &Arc<Mutex<SystemState>>) {
    unsafe {
        if let Ok(enumerator) = cached_device_enumerator() {
            if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                if let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let cur = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    let target = !cur;
                    let _ = ep.SetMute(target, &BATTEN_AUDIO_CTX_GUID);
                    sync_companion_render_endpoints(&enumerator, None, Some(target));
                    if let Ok(mut g) = state.lock() {
                        g.master_muted = target;
                        for s in &mut g.app_sessions {
                            if s.is_default_device {
                                s.device_muted = target;
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn set_input_volume(state: &Arc<Mutex<SystemState>>, level: f32) {
    let clamped = level.clamp(0.0, 1.0);
    let unmute = clamped > 0.01;
    unsafe {
        if let Ok(enumerator) = cached_device_enumerator() {
            if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) {
                if let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let _ = ep.SetMasterVolumeLevelScalar(clamped, &BATTEN_AUDIO_CTX_GUID);
                    if unmute {
                        let _ = ep.SetMute(false, &BATTEN_AUDIO_CTX_GUID);
                    }
                }
            }
        }
    }
    if let Ok(mut g) = state.lock() {
        g.input_volume = clamped;
        if unmute {
            g.input_muted = false;
        }
    }
}

pub fn toggle_input_mute(state: &Arc<Mutex<SystemState>>) {
    unsafe {
        if let Ok(enumerator) = cached_device_enumerator() {
            if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) {
                if let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let cur = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    let target = !cur;
                    let _ = ep.SetMute(target, &BATTEN_AUDIO_CTX_GUID);
                    if let Ok(mut g) = state.lock() {
                        g.input_muted = target;
                    }
                }
            }
        }
    }
}

pub fn set_default_device(device_id: &str, _is_input: bool) {
    unsafe {
        let mut raw: *mut c_void = std::ptr::null_mut();
        // Use raw CoCreateInstance via FFI signature for custom IID
        #[link(name = "ole32")]
        extern "system" {
            fn CoCreateInstance(
                rclsid: *const GUID,
                punkouter: *mut c_void,
                dwclscontext: u32,
                riid: *const GUID,
                ppv: *mut *mut c_void,
            ) -> HRESULT;
        }
        let res = CoCreateInstance(
            &CLSID_POLICY_CONFIG,
            std::ptr::null_mut(),
            CLSCTX_ALL.0,
            &IID_IPOLICY_CONFIG,
            &mut raw,
        );
        if res.is_ok() && !raw.is_null() {
            let obj = raw as *mut RawComObj;
            let vtbl = &*(*obj).vtbl;
            let wide = to_wide(device_id);
            let pc = PCWSTR(wide.as_ptr());
            let _ = (vtbl.set_default_endpoint)(raw, pc, eConsole.0 as u32);
            let _ = (vtbl.set_default_endpoint)(raw, pc, eMultimedia.0 as u32);
            let _ = (vtbl.set_default_endpoint)(raw, pc, eCommunications.0 as u32);
            let _ = (vtbl.release)(raw);
        }
    }
}

fn collect_target_session_ids(state: &Arc<Mutex<SystemState>>, session_id: &str) -> HashSet<String> {
    let mut ids = HashSet::new();
    ids.insert(session_id.to_string());
    if let Ok(g) = state.lock() {
        if let Some(s) = g
            .app_sessions
            .iter()
            .find(|s| s.id == session_id || s.session_ids.iter().any(|x| x == session_id))
        {
            for sid in &s.session_ids {
                ids.insert(sid.clone());
            }
        }
    }
    ids
}

pub fn set_app_volume(state: &Arc<Mutex<SystemState>>, session_id: &str, level: f32) {
    let clamped = level.clamp(0.0, 1.0);
    let unmute = clamped > 0.01;
    let target_ids = collect_target_session_ids(state, session_id);
    modify_session(&target_ids, |vol| unsafe {
        let _ = vol.SetMasterVolume(clamped, std::ptr::null());
        if unmute {
            let _ = vol.SetMute(false, std::ptr::null());
        }
    });
    if let Ok(mut g) = state.lock() {
        if let Some(s) = g
            .app_sessions
            .iter_mut()
            .find(|s| s.id == session_id || s.session_ids.iter().any(|x| x == session_id))
        {
            s.volume = clamped;
            if unmute {
                s.muted = false;
            }
        }
    }
}

pub fn toggle_app_mute(state: &Arc<Mutex<SystemState>>, session_id: &str) {
    let target_ids = collect_target_session_ids(state, session_id);
    let mut new_mute: Option<bool> = None;
    modify_session(&target_ids, |vol| unsafe {
        let target = *new_mute.get_or_insert_with(|| {
            let cur = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            !cur
        });
        let _ = vol.SetMute(target, std::ptr::null());
    });
    if let Some(m) = new_mute {
        if let Ok(mut g) = state.lock() {
            if let Some(s) = g
                .app_sessions
                .iter_mut()
                .find(|s| s.id == session_id || s.session_ids.iter().any(|x| x == session_id))
            {
                s.muted = m;
            }
        }
    }
}

fn modify_session(target_ids: &HashSet<String>, mut f: impl FnMut(&ISimpleAudioVolume)) {
    unsafe {
        let Ok(enumerator) = cached_device_enumerator() else {
            return;
        };
        for dev in collect_render_devices(&enumerator) {
            let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(list) = mgr.GetSessionEnumerator() else {
                continue;
            };
            let count = list.GetCount().unwrap_or(0);
            for i in 0..count {
                let Ok(ctrl) = list.GetSession(i) else {
                    continue;
                };
                let Ok(ctrl2): Result<IAudioSessionControl2, _> = ctrl.cast() else {
                    continue;
                };
                let sid = ctrl2
                    .GetSessionInstanceIdentifier()
                    .ok()
                    .map(|p| {
                        let s = p.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(p.0 as *const _));
                        s
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("pid:{}", ctrl2.GetProcessId().unwrap_or(0)));
                if target_ids.contains(&sid) {
                    if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                        f(&vol);
                    }
                }
            }
        }
    }
}

pub fn find_all_audio_container_ids_and_connect(target_name_or_addr: &str, connect: bool) -> bool {
    let _ = (target_name_or_addr, connect);
    false
}

#[cfg(test)]
mod tests {
    use super::resolve_app_mixer_display;

    #[test]
    fn app_mixer_display_reflects_master_mute_while_preserving_relative_ratio() {
        // Master muted, app (e.g. wemeetapp) unmuted at 16%: shows muted icon & master-silenced flag while preserving 16% ratio
        assert_eq!(
            resolve_app_mixer_display(0.16, false, 0.0, true),
            (0.16, true, true)
        );
        // Master unmuted at 0%: effective output silenced by master
        assert_eq!(
            resolve_app_mixer_display(0.5, false, 0.0, false),
            (0.5, false, true)
        );
        // App itself muted while master unmuted: slider shows 0% and not silenced-by-master
        assert_eq!(
            resolve_app_mixer_display(0.8, true, 0.4, false),
            (0.0, true, false)
        );
        // Normal playback: master 50%, app 40%
        assert_eq!(
            resolve_app_mixer_display(0.4, false, 0.5, false),
            (0.4, false, false)
        );
    }
}
