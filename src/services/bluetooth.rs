use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{GUID, Interface, PCWSTR};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Devices::Bluetooth::{
    BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BLUETOOTH_FIND_RADIO_PARAMS,
};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Devices::Properties::DEVPROPKEY;
use windows::Win32::Foundation::{BOOL, CloseHandle, HANDLE, HMODULE, MAX_PATH};
use windows::Win32::Media::Audio::{
    eAll, DEVICE_STATE_ACTIVE, DEVICE_STATE_UNPLUGGED, IConnector, IDeviceTopology, IMMDevice,
    IMMDeviceEnumerator, IPart, MMDeviceEnumerator,
};
use windows::Win32::Media::KernelStreaming::IKsControl;
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

use crate::services::{AudioEndpointInfo, BluetoothDeviceInfo, SystemState};

// Bluetooth audio service GUIDs
const A2DP_SINK_UUID: GUID = GUID::from_u128(0x0000110b_0000_1000_8000_00805f9b34fb);
const HANDSFREE_UUID: GUID = GUID::from_u128(0x0000111e_0000_1000_8000_00805f9b34fb);

// KSPROPSETID_BtAudio: {7fa06c40-b8f6-4c7e-8556-e8c33a12e54d}
const KSPROPSETID_BT_AUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
const KSPROPERTY_ONESHOT_RECONNECT: u32 = 0;
const KSPROPERTY_ONESHOT_DISCONNECT: u32 = 1;
const KSPROPERTY_TYPE_GET: u32 = 0x00000001;

// Win32 Bluetooth ACL disconnect IOCTL
const IOCTL_BTH_DISCONNECT_DEVICE: u32 = 0x0041000C;

// DEVPKEY_Bluetooth_Battery: {104EA319-6EE2-4701-BD47-8DDBF425BBE5}, pid 2
const DEVPKEY_BT_BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
// DEVPKEY_Bluetooth_DeviceAddress: {2BD67D8B-8BEB-48D5-87E0-6CDA3428040A}, pid 1
const DEVPKEY_BT_ADDR: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a),
    pid: 1,
};
// DEVPKEY_Device_ContainerId: {8C7ED206-3F8A-4827-B3AB-AE9E1FAEFC6C}, pid 2
const DEVPKEY_CONTAINER_ID: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c),
    pid: 2,
};

const PKEY_CONTAINER_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c),
    pid: 2,
};

#[repr(C)]
struct KsProperty {
    set: GUID,
    id: u32,
    flags: u32,
}

#[derive(Default)]
struct BtDevMeta {
    battery: Option<u8>,
    container_id: String,
}

type FnBtFindFirstRadio =
    unsafe extern "system" fn(*const BLUETOOTH_FIND_RADIO_PARAMS, *mut HANDLE) -> HANDLE;
type FnBtFindRadioClose = unsafe extern "system" fn(HANDLE) -> BOOL;
type FnBtFindFirstDevice =
    unsafe extern "system" fn(*const BLUETOOTH_DEVICE_SEARCH_PARAMS, *mut BLUETOOTH_DEVICE_INFO) -> HANDLE;
type FnBtFindNextDevice =
    unsafe extern "system" fn(HANDLE, *mut BLUETOOTH_DEVICE_INFO) -> BOOL;
type FnBtFindDeviceClose = unsafe extern "system" fn(HANDLE) -> BOOL;
type FnBtSetServiceState =
    unsafe extern "system" fn(HANDLE, *const BLUETOOTH_DEVICE_INFO, *const GUID, u32) -> u32;
type FnDeviceIoControl = unsafe extern "system" fn(
    HANDLE,
    u32,
    *const c_void,
    u32,
    *mut c_void,
    u32,
    *mut u32,
    *mut c_void,
) -> BOOL;

struct BtApi {
    find_first_radio: FnBtFindFirstRadio,
    find_radio_close: FnBtFindRadioClose,
    find_first_device: FnBtFindFirstDevice,
    find_next_device: FnBtFindNextDevice,
    find_device_close: FnBtFindDeviceClose,
    set_service_state: Option<FnBtSetServiceState>,
    device_io_control: Option<FnDeviceIoControl>,
}

fn bt_api() -> Option<&'static BtApi> {
    static API: OnceLock<Option<BtApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let hmod: HMODULE = LoadLibraryExW(
            windows::core::w!("bthprops.cpl"),
            None,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .ok()?;
        let hk: Option<HMODULE> = LoadLibraryExW(
            windows::core::w!("kernel32.dll"),
            None,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .ok();
        macro_rules! load {
            ($mod:expr, $sym:expr, $ty:ty) => {{
                let p = GetProcAddress($mod, windows::core::PCSTR(concat!($sym, "\0").as_ptr()));
                p.map(|f| std::mem::transmute::<_, $ty>(f))
            }};
        }
        Some(BtApi {
            find_first_radio: load!(hmod, "BluetoothFindFirstRadio", FnBtFindFirstRadio)?,
            find_radio_close: load!(hmod, "BluetoothFindRadioClose", FnBtFindRadioClose)?,
            find_first_device: load!(hmod, "BluetoothFindFirstDevice", FnBtFindFirstDevice)?,
            find_next_device: load!(hmod, "BluetoothFindNextDevice", FnBtFindNextDevice)?,
            find_device_close: load!(hmod, "BluetoothFindDeviceClose", FnBtFindDeviceClose)?,
            set_service_state: load!(hmod, "BluetoothSetServiceState", FnBtSetServiceState),
            device_io_control: hk.and_then(|k| load!(k, "DeviceIoControl", FnDeviceIoControl)),
        })
    })
    .as_ref()
}

type FnCmGetDeviceIdListSize = unsafe extern "system" fn(*mut u32, PCWSTR, u32) -> u32;
type FnCmGetDeviceIdList = unsafe extern "system" fn(PCWSTR, *mut u16, u32, u32) -> u32;
type FnCmLocateDevNode = unsafe extern "system" fn(*mut u32, PCWSTR, u32) -> u32;
type FnCmGetDevNodeProperty =
    unsafe extern "system" fn(u32, *const DEVPROPKEY, *mut u32, *mut u8, *mut u32, u32) -> u32;

const CM_GETIDLIST_FILTER_ENUMERATOR: u32 = 0x0000_0001;
const CM_GETIDLIST_FILTER_PRESENT: u32 = 0x0000_0100;

struct CfgMgrApi {
    get_list_size: FnCmGetDeviceIdListSize,
    get_list: FnCmGetDeviceIdList,
    locate: FnCmLocateDevNode,
    get_prop: FnCmGetDevNodeProperty,
}

fn cfgmgr_api() -> Option<&'static CfgMgrApi> {
    static API: OnceLock<Option<CfgMgrApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let hmod = LoadLibraryExW(
            windows::core::w!("cfgmgr32.dll"),
            None,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .ok()?;
        macro_rules! load {
            ($sym:expr, $ty:ty) => {{
                let p = GetProcAddress(hmod, windows::core::PCSTR(concat!($sym, "\0").as_ptr()));
                p.map(|f| std::mem::transmute::<_, $ty>(f))
            }};
        }
        Some(CfgMgrApi {
            get_list_size: load!("CM_Get_Device_ID_List_SizeW", FnCmGetDeviceIdListSize)?,
            get_list: load!("CM_Get_Device_ID_ListW", FnCmGetDeviceIdList)?,
            locate: load!("CM_Locate_DevNodeW", FnCmLocateDevNode)?,
            get_prop: load!("CM_Get_DevNode_PropertyW", FnCmGetDevNodeProperty)?,
        })
    })
    .as_ref()
}

static WINRT_RADIO_OK: AtomicBool = AtomicBool::new(true);

fn query_radio_state_winrt() -> Option<bool> {
    if !WINRT_RADIO_OK.load(Ordering::Relaxed) {
        return None;
    }
    let Ok(op) = Radio::GetRadiosAsync() else {
        WINRT_RADIO_OK.store(false, Ordering::Relaxed);
        return None;
    };
    let Ok(radios) = op.get() else {
        WINRT_RADIO_OK.store(false, Ordering::Relaxed);
        return None;
    };
    for r in radios {
        if r.Kind().ok() == Some(RadioKind::Bluetooth) {
            return Some(r.State().ok() == Some(RadioState::On));
        }
    }
    None
}

pub fn set_radio_power(on: bool) {
    if let Ok(op) = Radio::GetRadiosAsync() {
        if let Ok(radios) = op.get() {
            for r in radios {
                if r.Kind().ok() == Some(RadioKind::Bluetooth) {
                    let target = if on { RadioState::On } else { RadioState::Off };
                    if let Ok(set_op) = r.SetStateAsync(target) {
                        let _ = set_op.get();
                    }
                }
            }
        }
    }
}

fn utf16_starts_with_ascii_ignore_case(slice: &[u16], prefix: &[u8]) -> bool {
    slice.get(..prefix.len()).is_some_and(|units| {
        units.iter().zip(prefix).all(|(&unit, byte)| {
            u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(byte))
        })
    })
}

fn is_bt_devnode_id_utf16(slice: &[u16]) -> bool {
    [b"BTHENUM\\".as_slice(), b"BTHLE\\", b"BTHLEDevice\\", b"BTH\\"]
        .into_iter()
        .any(|prefix| utf16_starts_with_ascii_ignore_case(slice, prefix))
}

fn parse_bt_addr_utf16(slice: &[u16]) -> Option<u64> {
    let mut addr = None;
    for unit in slice.iter().copied().take_while(|&unit| unit != 0) {
        if unit == u16::from(b':') {
            continue;
        }
        let digit = char::from(u8::try_from(unit).ok()?).to_digit(16)?;
        addr = Some(u64::checked_mul(addr.unwrap_or(0), 16)?.checked_add(u64::from(digit))?);
    }
    addr
}

fn parse_dev_addr_from_id_utf16(slice: &[u16]) -> Option<u64> {
    let start = slice
        .windows(4)
        .rposition(|window| utf16_starts_with_ascii_ignore_case(window, b"DEV_"))?
        + 4;
    let mut addr = None;
    for unit in slice[start..].iter().copied().take(12).take_while(|&unit| unit != 0) {
        let digit = char::from(u8::try_from(unit).ok()?).to_digit(16)?;
        addr = Some((addr.unwrap_or(0) << 4) | u64::from(digit));
    }
    addr
}

unsafe fn collect_devnode_meta(cm: &CfgMgrApi, buf: &[u16], map: &mut HashMap<u64, BtDevMeta>) {
    for terminated_id in buf.split_inclusive(|&unit| unit == 0) {
        let Some(id_slice) = terminated_id.strip_suffix(&[0]) else {
            break;
        };
        if id_slice.is_empty() {
            break;
        }
        if !is_bt_devnode_id_utf16(id_slice) {
            continue;
        }
        let mut devnode = 0u32;
        let id = PCWSTR(terminated_id.as_ptr());
        if (cm.locate)(&mut devnode, id, 0) != 0 {
            continue;
        }

        let mut ptype = 0u32;
        let mut addr_buf = [0u16; 64];
        let mut addr_sz = (addr_buf.len() * 2) as u32;
        let mut parsed_addr: Option<u64> = None;
        if (cm.get_prop)(
            devnode,
            &DEVPKEY_BT_ADDR,
            &mut ptype,
            addr_buf.as_mut_ptr() as *mut u8,
            &mut addr_sz,
            0,
        ) == 0
        {
            parsed_addr = parse_bt_addr_utf16(&addr_buf);
        }
        let Some(addr) = parsed_addr.or_else(|| parse_dev_addr_from_id_utf16(id_slice)) else {
            continue;
        };

        let mut bat_val: Option<u8> = None;
        let mut bat = 0u8;
        let mut bat_sz = 1u32;
        if (cm.get_prop)(devnode, &DEVPKEY_BT_BATTERY, &mut ptype, &mut bat, &mut bat_sz, 0) == 0
        {
            bat_val = Some(bat.min(100));
        }

        let mut cid_str = String::new();
        let mut cid_guid = GUID::zeroed();
        let mut cid_sz = std::mem::size_of::<GUID>() as u32;
        if (cm.get_prop)(
            devnode,
            &DEVPKEY_CONTAINER_ID,
            &mut ptype,
            &mut cid_guid as *mut _ as *mut u8,
            &mut cid_sz,
            0,
        ) == 0
            && cid_guid != GUID::zeroed()
        {
            cid_str = format!("{:?}", cid_guid).to_lowercase();
        }

        let entry = map.entry(addr).or_default();
        if entry.battery.is_none() && bat_val.is_some() {
            entry.battery = bat_val;
        }
        if entry.container_id.is_empty() && !cid_str.is_empty() {
            entry.container_id = cid_str;
        }
    }
}

fn read_devnode_meta() -> HashMap<u64, BtDevMeta> {
    let mut map = HashMap::new();
    let Some(cm) = cfgmgr_api() else {
        return map;
    };
    let mut buf = Vec::new();
    let mut read_list = |filter: PCWSTR, flags: u32| unsafe {
        let mut size = 0u32;
        if (cm.get_list_size)(&mut size, filter, flags) != 0 {
            return false;
        }
        if size != 0 {
            buf.clear();
            buf.resize(size as usize, 0u16);
            if (cm.get_list)(filter, buf.as_mut_ptr(), size, flags) == 0 {
                collect_devnode_meta(cm, &buf, &mut map);
            }
        }
        true
    };

    let mut any_filter_supported = false;
    for filter in [
        windows::core::w!("BTHENUM"),
        windows::core::w!("BTHLE"),
        windows::core::w!("BTHLEDevice"),
    ] {
        any_filter_supported |= read_list(
            filter,
            CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT,
        );
    }
    if !any_filter_supported {
        read_list(PCWSTR::null(), CM_GETIDLIST_FILTER_PRESENT);
    }
    map
}

fn is_audio_class(cod: u32) -> bool {
    let major = (cod >> 8) & 0x1F;
    major == 0x04 // Audio/Video major device class
}

fn endpoint_matches_bt(ep: &AudioEndpointInfo, dev: &BluetoothDeviceInfo) -> bool {
    if !dev.container_id.is_empty() && !ep.container_id.is_empty() && dev.container_id == ep.container_id {
        return true;
    }
    if !dev.name.is_empty() && dev.name.chars().count() >= 3 {
        let dn = dev.name.to_lowercase();
        let en = ep.name.to_lowercase();
        if en.contains(&dn) {
            return true;
        }
    }
    false
}

/// Reconciles Bluetooth device states against active Core Audio endpoints so headsets
/// with an ACL-only link do not falsely claim active audio readiness.
pub fn reconcile_bt_audio_endpoints(
    bt_devices: &mut [BluetoothDeviceInfo],
    outputs: &[AudioEndpointInfo],
    inputs: &[AudioEndpointInfo],
) {
    for dev in bt_devices.iter_mut() {
        let has_music = outputs.iter().any(|ep| endpoint_matches_bt(ep, dev));
        let has_voice = inputs.iter().any(|ep| endpoint_matches_bt(ep, dev));
        dev.has_music = has_music;
        dev.has_voice = has_voice;
        dev.audio_connected = has_music || has_voice;
        if dev.audio_connected {
            dev.connected = true;
        }
    }
    bt_devices.sort_by(|a, b| {
        b.audio_connected
            .cmp(&a.audio_connected)
            .then(b.connected.cmp(&a.connected))
            .then(b.is_audio.cmp(&a.is_audio))
            .then(a.name.cmp(&b.name))
    });
}

pub fn reconcile_state_audio(state: &Arc<Mutex<SystemState>>) {
    if let Ok(mut g) = state.lock() {
        let s = &mut *g;
        reconcile_bt_audio_endpoints(&mut s.bt_devices, &s.audio_outputs, &s.audio_inputs);
    }
}

pub fn refresh(state: &Arc<Mutex<SystemState>>) {
    refresh_internal(state, false);
}

pub fn refresh_with_scan(state: &Arc<Mutex<SystemState>>) {
    let start = Instant::now();
    refresh_internal(state, true);
    let elapsed = start.elapsed();
    if elapsed < Duration::from_millis(900) {
        std::thread::sleep(Duration::from_millis(900) - elapsed);
        refresh_internal(state, false);
    }
}

fn refresh_internal(state: &Arc<Mutex<SystemState>>, issue_inquiry: bool) {
    let mut bt_avail = false;
    let mut bt_on = false;
    let mut devices = Vec::new();
    let mut winrt_queried = false;

    if let Some(winrt_on) = query_radio_state_winrt() {
        winrt_queried = true;
        bt_avail = true;
        bt_on = winrt_on;
    }

    if let Some(api) = bt_api() {
        unsafe {
            let radio_params = BLUETOOTH_FIND_RADIO_PARAMS {
                dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
            };
            let mut hradio = HANDLE::default();
            let hfind = (api.find_first_radio)(&radio_params, &mut hradio);
            if !hfind.is_invalid() && !hfind.0.is_null() {
                bt_avail = true;
                if !winrt_queried {
                    bt_on = true;
                }
                let _ = CloseHandle(hradio);
                let _ = (api.find_radio_close)(hfind);
            }

            let meta_map = if bt_on { read_devnode_meta() } else { HashMap::new() };

            let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
                dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
                fReturnAuthenticated: BOOL(1),
                fReturnRemembered: BOOL(1),
                fReturnUnknown: BOOL(0),
                fReturnConnected: BOOL(1),
                fIssueInquiry: BOOL(if issue_inquiry { 1 } else { 0 }),
                cTimeoutMultiplier: if issue_inquiry { 1 } else { 0 },
                hRadio: HANDLE::default(),
            };
            let mut info = BLUETOOTH_DEVICE_INFO {
                dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
                ..Default::default()
            };
            let hdev = (api.find_first_device)(&search, &mut info);
            if !hdev.is_invalid() && !hdev.0.is_null() {
                loop {
                    let len = info
                        .szName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(info.szName.len());
                    let name = String::from_utf16_lossy(&info.szName[..len]);
                    let addr = info.Address.Anonymous.ullLong;
                    let connected = info.fConnected.as_bool();
                    let cod = info.ulClassofDevice;
                    let meta = meta_map.get(&addr);
                    if !name.is_empty() {
                        devices.push(BluetoothDeviceInfo {
                            address: addr,
                            name,
                            connected,
                            is_audio: is_audio_class(cod),
                            device_class: cod,
                            battery: meta.and_then(|m| m.battery),
                            busy: false,
                            container_id: meta.map(|m| m.container_id.clone()).unwrap_or_default(),
                            audio_connected: false,
                            has_music: false,
                            has_voice: false,
                            busy_connecting: false,
                        });
                    }
                    info = BLUETOOTH_DEVICE_INFO {
                        dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
                        ..Default::default()
                    };
                    if !(api.find_next_device)(hdev, &mut info).as_bool() {
                        break;
                    }
                }
                let _ = (api.find_device_close)(hdev);
            }
        }
    }

    if let Ok(mut g) = state.lock() {
        let prev_busy: HashMap<u64, bool> = g
            .bt_devices
            .iter()
            .filter(|d| d.busy)
            .map(|d| (d.address, d.busy_connecting))
            .collect();
        for d in &mut devices {
            if let Some(&bc) = prev_busy.get(&d.address) {
                d.busy = true;
                d.busy_connecting = bc;
            }
        }
        g.bt_available = bt_avail;
        g.bt_enabled = bt_on;
        g.bt_devices = devices;
        let s = &mut *g;
        reconcile_bt_audio_endpoints(&mut s.bt_devices, &s.audio_outputs, &s.audio_inputs);
    }
}

/// Performs non-destructive audio profile connect/reconnect or clean ACL/audio disconnect.
pub fn perform_connection_toggle(
    address: u64,
    device_name: &str,
    container_id: &str,
    is_audio: bool,
    connect: bool,
) -> bool {
    if connect {
        let (found, mut ok) = unsafe { try_iks_audio_oneshot(device_name, container_id, true) };
        if is_audio && (found == 0 || !ok) {
            // Re-enable A2DP / Hands-Free audio services if they were disabled on this device.
            let enabled = enable_audio_services_only(address);
            if enabled {
                std::thread::sleep(Duration::from_millis(850));
                let (_f2, ok2) = unsafe { try_iks_audio_oneshot(device_name, container_id, true) };
                ok = ok || ok2;
            }
        }
        ok
    } else {
        let mut ok = false;
        if is_audio {
            let (_found, iks_ok) =
                unsafe { try_iks_audio_oneshot(device_name, container_id, false) };
            ok = iks_ok;
        }
        // Cleanly close ACL radio link when audio oneshot had no endpoint or for non-audio devices;
        // never call BluetoothSetServiceState(..., 0) which uninstalls PnP audio drivers.
        if !ok || !is_audio {
            if disconnect_acl_ioctl(address) {
                ok = true;
            }
        }
        ok
    }
}

fn enable_audio_services_only(address: u64) -> bool {
    let Some(api) = bt_api() else {
        return false;
    };
    let Some(set_svc) = api.set_service_state else {
        return false;
    };
    unsafe {
        let radio_params = BLUETOOTH_FIND_RADIO_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
        };
        let mut hradio = HANDLE::default();
        let hfind = (api.find_first_radio)(&radio_params, &mut hradio);
        if hfind.is_invalid() || hfind.0.is_null() {
            return false;
        }
        let mut bdi = BLUETOOTH_DEVICE_INFO {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
            ..Default::default()
        };
        bdi.Address.Anonymous.ullLong = address;
        let r1 = set_svc(hradio, &bdi, &A2DP_SINK_UUID, 1);
        let r2 = set_svc(hradio, &bdi, &HANDSFREE_UUID, 1);
        let _ = CloseHandle(hradio);
        let _ = (api.find_radio_close)(hfind);
        r1 == 0 || r2 == 0
    }
}

fn disconnect_acl_ioctl(address: u64) -> bool {
    let Some(api) = bt_api() else {
        return false;
    };
    let Some(ioctl) = api.device_io_control else {
        return false;
    };
    unsafe {
        let radio_params = BLUETOOTH_FIND_RADIO_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
        };
        let mut hradio = HANDLE::default();
        let hfind = (api.find_first_radio)(&radio_params, &mut hradio);
        if hfind.is_invalid() || hfind.0.is_null() {
            return false;
        }
        let mut addr_le = address;
        let mut bytes_ret = 0u32;
        let res = ioctl(
            hradio,
            IOCTL_BTH_DISCONNECT_DEVICE,
            &mut addr_le as *mut u64 as *const c_void,
            std::mem::size_of::<u64>() as u32,
            std::ptr::null_mut(),
            0,
            &mut bytes_ret,
            std::ptr::null_mut(),
        );
        let _ = CloseHandle(hradio);
        let _ = (api.find_radio_close)(hfind);
        res.as_bool()
    }
}

/// Traverses `IDeviceTopology` from matched Core Audio endpoints to the Bluetooth KS audio
/// adapter device and issues `KSPROPSETID_BtAudio` `ONESHOT_RECONNECT` / `ONESHOT_DISCONNECT`.
unsafe fn try_iks_audio_oneshot(
    device_name: &str,
    target_cid: &str,
    connect: bool,
) -> (usize, bool) {
    if device_name.is_empty() && target_cid.is_empty() {
        return (0, false);
    }
    let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    else {
        return (0, false);
    };
    let Ok(col) = enumerator.EnumAudioEndpoints(
        eAll,
        windows::Win32::Media::Audio::DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0),
    ) else {
        return (0, false);
    };
    let count = col.GetCount().unwrap_or(0);
    let mut target_containers: Vec<String> = Vec::new();
    if !target_cid.is_empty() {
        target_containers.push(target_cid.to_lowercase());
    }
    let mut matched_devices: Vec<IMMDevice> = Vec::new();
    let name_low = device_name.to_lowercase();

    for i in 0..count {
        let Ok(dev) = col.Item(i) else {
            continue;
        };
        if let Ok(store) = dev.OpenPropertyStore(STGM_READ) {
            let mut fname = String::new();
            let mut cid = String::new();
            if let Ok(mut pv) = store.GetValue(&PKEY_Device_FriendlyName) {
                if let Ok(s) =
                    windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc(&pv)
                {
                    fname = s.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(s.0 as *const _));
                }
                let _ = PropVariantClear(&mut pv);
            }
            if let Ok(mut pv) = store.GetValue(&PKEY_CONTAINER_ID) {
                if let Ok(g) =
                    windows::Win32::System::Com::StructuredStorage::PropVariantToGUID(&pv)
                {
                    cid = format!("{:?}", g).to_lowercase();
                }
                let _ = PropVariantClear(&mut pv);
            }
            let cid_match = !cid.is_empty() && target_containers.contains(&cid);
            let name_match = !name_low.is_empty() && fname.to_lowercase().contains(&name_low);
            if cid_match || name_match {
                if !cid.is_empty() && !target_containers.contains(&cid) {
                    target_containers.push(cid);
                }
                matched_devices.push(dev);
            }
        }
    }

    if !target_containers.is_empty() {
        matched_devices.clear();
        for i in 0..count {
            let Ok(dev) = col.Item(i) else {
                continue;
            };
            if let Ok(store) = dev.OpenPropertyStore(STGM_READ) {
                if let Ok(mut pv) = store.GetValue(&PKEY_CONTAINER_ID) {
                    if let Ok(g) =
                        windows::Win32::System::Com::StructuredStorage::PropVariantToGUID(&pv)
                    {
                        let cid = format!("{:?}", g).to_lowercase();
                        if target_containers.contains(&cid) {
                            matched_devices.push(dev);
                        }
                    }
                    let _ = PropVariantClear(&mut pv);
                }
            }
        }
    }

    let found_count = matched_devices.len();
    let mut seen_adapters = HashSet::new();
    let mut any_sent = false;

    for dev in matched_devices {
        if let Ok(topo) = dev.Activate::<IDeviceTopology>(CLSCTX_ALL, None) {
            let conn_cnt = topo.GetConnectorCount().unwrap_or(0);
            for ci in 0..conn_cnt {
                let Ok(conn): Result<IConnector, _> = topo.GetConnector(ci) else {
                    continue;
                };
                let Ok(peer) = conn.GetConnectedTo() else {
                    continue;
                };
                let Ok(part) = peer.cast::<IPart>() else {
                    continue;
                };
                let Ok(adapter_topo) = part.GetTopologyObject() else {
                    continue;
                };
                let Ok(pwstr) = adapter_topo.GetDeviceId() else {
                    continue;
                };
                let adapter_id = pwstr.to_string().unwrap_or_default();
                if !adapter_id.is_empty() && seen_adapters.insert(adapter_id) {
                    if let Ok(adapter_dev) = enumerator.GetDevice(PCWSTR(pwstr.0)) {
                        if let Ok(ks) = adapter_dev.Activate::<IKsControl>(CLSCTX_ALL, None) {
                            let mut prop = KsProperty {
                                set: KSPROPSETID_BT_AUDIO,
                                id: if connect {
                                    KSPROPERTY_ONESHOT_RECONNECT
                                } else {
                                    KSPROPERTY_ONESHOT_DISCONNECT
                                },
                                flags: KSPROPERTY_TYPE_GET,
                            };
                            let mut bytes_returned = 0u32;
                            if ks
                                .KsProperty(
                                    &mut prop as *mut _ as *mut _,
                                    std::mem::size_of::<KsProperty>() as u32,
                                    std::ptr::null_mut(),
                                    0,
                                    &mut bytes_returned,
                                )
                                .is_ok()
                            {
                                any_sent = true;
                            }
                        }
                    }
                }
                CoTaskMemFree(Some(pwstr.0 as *const _));
            }
        }
    }
    (found_count, any_sent)
}

#[allow(dead_code)]
const _KEEP_MAX_PATH: u32 = MAX_PATH;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::to_wide;

    #[test]
    fn filters_bluetooth_devnode_enumerators() {
        for id in ["BTHENUM\\Dev_A", "bthle\\Dev_A", "BthLeDevice\\Dev_A", "BTH\\Dev_A"] {
            assert!(is_bt_devnode_id_utf16(&to_wide(id)));
        }
        for id in ["USB\\Dev_A", "BTHLEDeviceExtra\\Dev_A", "BTHENUM", "łTH\\Dev_A"] {
            assert!(!is_bt_devnode_id_utf16(&to_wide(id)));
        }
    }

    #[test]
    fn parses_bluetooth_address_property_as_utf16() {
        assert_eq!(parse_bt_addr_utf16(&to_wide("01:23:45:aB:Cd:Ef\0ignored")), Some(0x0123_45ab_cdef));
        assert_eq!(parse_bt_addr_utf16(&to_wide("012345ABCDEF")), Some(0x0123_45ab_cdef));
        assert_eq!(parse_bt_addr_utf16(&to_wide("::")), None);
        assert_eq!(parse_bt_addr_utf16(&to_wide("01:GG")), None);
        assert_eq!(parse_bt_addr_utf16(&to_wide("FFFFFFFFFFFFFFFFF")), None);
    }

    #[test]
    fn parses_last_bluetooth_dev_address_from_id() {
        assert_eq!(
            parse_dev_addr_from_id_utf16(&to_wide("BTHENUM\\DEV_000000000001\\dev_012345abCDef&0")),
            Some(0x0123_45ab_cdef)
        );
        assert_eq!(parse_dev_addr_from_id_utf16(&to_wide("BTHLE\\DEV_12")), Some(0x12));
        assert_eq!(parse_dev_addr_from_id_utf16(&to_wide("BTHLE\\DEV_12G")), None);
        assert_eq!(parse_dev_addr_from_id_utf16(&to_wide("BTHLE\\DEV_")), None);
        assert_eq!(parse_dev_addr_from_id_utf16(&to_wide("BTHLE\\NONE")), None);
    }

    fn mk_bt(addr: u64, name: &str, connected: bool, is_audio: bool, cid: &str) -> BluetoothDeviceInfo {
        BluetoothDeviceInfo {
            address: addr,
            name: name.to_string(),
            connected,
            is_audio,
            device_class: if is_audio { 0x240404 } else { 0x000540 },
            battery: None,
            busy: false,
            container_id: cid.to_string(),
            audio_connected: false,
            has_music: false,
            has_voice: false,
            busy_connecting: false,
        }
    }

    fn mk_ep(name: &str, is_input: bool, cid: &str) -> AudioEndpointInfo {
        AudioEndpointInfo {
            id: format!("id:{name}"),
            name: name.to_string(),
            is_default: false,
            is_input,
            container_id: cid.to_string(),
        }
    }

    #[test]
    fn acl_only_device_never_marked_audio_connected_until_endpoint_exists() {
        let mut devs = vec![
            mk_bt(1, "HUAWEI FreeClip 2", true, true, "{aa76f945-83eb-59df-8f20-7f5d4a66df09}"),
            mk_bt(2, "OPPO Enco X3", false, true, "{1b221ab1-eeff-5bd6-8e35-74a2867b514d}"),
        ];
        reconcile_bt_audio_endpoints(&mut devs, &[], &[]);
        assert!(devs[0].connected);
        assert!(!devs[0].audio_connected);
        assert!(!devs[0].has_music);
        assert!(!devs[0].has_voice);

        let outs = vec![mk_ep(
            "耳机 (OPPO Enco X3)",
            false,
            "{1b221ab1-eeff-5bd6-8e35-74a2867b514d}",
        )];
        let ins = vec![mk_ep(
            "耳麦 (OPPO Enco X3 Hands-Free)",
            true,
            "{1b221ab1-eeff-5bd6-8e35-74a2867b514d}",
        )];
        reconcile_bt_audio_endpoints(&mut devs, &outs, &ins);
        assert_eq!(devs[0].name, "OPPO Enco X3");
        assert!(devs[0].audio_connected);
        assert!(devs[0].has_music);
        assert!(devs[0].has_voice);
        assert_eq!(devs[1].name, "HUAWEI FreeClip 2");
        assert!(!devs[1].audio_connected);
    }

    #[test]
    fn name_fallback_reconciles_audio_when_container_id_missing() {
        let mut devs = vec![mk_bt(10, "HUAWEI FreeClip 2", false, true, "")];
        let outs = vec![mk_ep("耳机 (HUAWEI FreeClip 2 Stereo)", false, "{other}")];
        reconcile_bt_audio_endpoints(&mut devs, &outs, &[]);
        assert!(devs[0].audio_connected);
        assert!(devs[0].connected);
        assert!(devs[0].has_music);
        assert!(!devs[0].has_voice);
    }
}
