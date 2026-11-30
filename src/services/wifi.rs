use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{GUID, PCWSTR};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Foundation::{HANDLE, HMODULE, HWND};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use crate::native::to_wide;
use crate::services::{
    BatteryInfo, PowerMode, SystemState, WifiNetworkInfo, WifiSavedProfile,
};

// Dynamic wlanapi.dll bindings for clean GNU linking
#[repr(C)]
struct WlanInterfaceInfoList {
    number_of_items: u32,
    index: u32,
    interface_info: [WlanInterfaceInfo; 1],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WlanInterfaceInfo {
    interface_guid: GUID,
    description: [u16; 256],
    state: u32, // 1 = connected
}

#[repr(C)]
struct Dot11Ssid {
    ssid_length: u32,
    ssid: [u8; 32],
}

#[repr(C)]
struct WlanAvailableNetwork {
    profile_name: [u16; 256],
    dot11_ssid: Dot11Ssid,
    dot11_bss_type: u32,
    number_of_bssids: u32,
    network_connectable: i32,
    wlan_not_connectable_reason: u32,
    number_of_phy_types: u32,
    dot11_phy_types: [u32; 8],
    more_phy_types: i32,
    wlan_signal_quality: u32,
    security_enabled: i32,
    dot11_default_auth_algorithm: u32,
    dot11_default_cipher_algorithm: u32,
    flags: u32,
    reserved: u32,
}

#[repr(C)]
struct WlanAvailableNetworkList {
    number_of_items: u32,
    index: u32,
    network: [WlanAvailableNetwork; 1],
}

#[repr(C)]
struct WlanProfileInfo {
    str_profile_name: [u16; 256],
    dw_flags: u32,
}

#[repr(C)]
struct WlanProfileInfoList {
    number_of_items: u32,
    index: u32,
    profile_info: [WlanProfileInfo; 1],
}

#[repr(C)]
struct WlanConnectionParameters {
    wlan_connection_mode: u32,
    str_profile: PCWSTR,
    dot11_ssid: *const Dot11Ssid,
    desired_bssid_list: *const c_void,
    dot11_bss_type: u32,
    flags: u32,
}

type FnWlanOpenHandle = unsafe extern "system" fn(u32, *mut c_void, *mut u32, *mut HANDLE) -> u32;
type FnWlanCloseHandle = unsafe extern "system" fn(HANDLE, *mut c_void) -> u32;
type FnWlanEnumInterfaces = unsafe extern "system" fn(HANDLE, *mut c_void, *mut *mut WlanInterfaceInfoList) -> u32;
type FnWlanFreeMemory = unsafe extern "system" fn(*mut c_void);
type FnWlanGetAvailableNetworkList = unsafe extern "system" fn(HANDLE, *const GUID, u32, *mut c_void, *mut *mut WlanAvailableNetworkList) -> u32;
type FnWlanConnect = unsafe extern "system" fn(HANDLE, *const GUID, *const WlanConnectionParameters, *mut c_void) -> u32;
type FnWlanDisconnect = unsafe extern "system" fn(HANDLE, *const GUID, *mut c_void) -> u32;
type FnWlanScan = unsafe extern "system" fn(HANDLE, *const GUID, *const Dot11Ssid, *const c_void, *mut c_void) -> u32;
type FnWlanGetProfileList = unsafe extern "system" fn(HANDLE, *const GUID, *mut c_void, *mut *mut WlanProfileInfoList) -> u32;

struct WlanApi {
    open: FnWlanOpenHandle,
    close: FnWlanCloseHandle,
    enum_if: FnWlanEnumInterfaces,
    free_mem: FnWlanFreeMemory,
    avail_nets: FnWlanGetAvailableNetworkList,
    connect: FnWlanConnect,
    disconnect: FnWlanDisconnect,
    scan: Option<FnWlanScan>,
    get_profile_list: Option<FnWlanGetProfileList>,
}

fn wlan_api() -> Option<&'static WlanApi> {
    static API: OnceLock<Option<WlanApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let name = to_wide("wlanapi.dll");
        let hmod: HMODULE = LoadLibraryW(PCWSTR(name.as_ptr())).ok()?;
        macro_rules! load {
            ($sym:expr, $ty:ty) => {{
                let p = GetProcAddress(hmod, windows::core::PCSTR(concat!($sym, "\0").as_ptr()));
                p.map(|f| std::mem::transmute::<_, $ty>(f))
            }};
        }
        Some(WlanApi {
            open: load!("WlanOpenHandle", FnWlanOpenHandle)?,
            close: load!("WlanCloseHandle", FnWlanCloseHandle)?,
            enum_if: load!("WlanEnumInterfaces", FnWlanEnumInterfaces)?,
            free_mem: load!("WlanFreeMemory", FnWlanFreeMemory)?,
            avail_nets: load!("WlanGetAvailableNetworkList", FnWlanGetAvailableNetworkList)?,
            connect: load!("WlanConnect", FnWlanConnect)?,
            disconnect: load!("WlanDisconnect", FnWlanDisconnect)?,
            scan: load!("WlanScan", FnWlanScan),
            get_profile_list: load!("WlanGetProfileList", FnWlanGetProfileList),
        })
    })
    .as_ref()
}

// Dynamic powrprof.dll for Power Mode
const GUID_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
const GUID_BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const GUID_PERF: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

type FnPowerGetActiveScheme = unsafe extern "system" fn(*mut c_void, *mut *mut GUID) -> u32;
type FnPowerSetActiveScheme = unsafe extern "system" fn(*mut c_void, *const GUID) -> u32;
type FnLocalFree = unsafe extern "system" fn(*mut c_void) -> *mut c_void;

struct PowerApi {
    get_scheme: FnPowerGetActiveScheme,
    set_scheme: FnPowerSetActiveScheme,
    local_free: FnLocalFree,
}

fn power_api() -> Option<&'static PowerApi> {
    static API: OnceLock<Option<PowerApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let p_name = to_wide("powrprof.dll");
        let k_name = to_wide("kernel32.dll");
        let hp = LoadLibraryW(PCWSTR(p_name.as_ptr())).ok()?;
        let hk = LoadLibraryW(PCWSTR(k_name.as_ptr())).ok()?;
        let get_s = GetProcAddress(hp, windows::core::PCSTR(b"PowerGetActiveScheme\0".as_ptr()))?;
        let set_s = GetProcAddress(hp, windows::core::PCSTR(b"PowerSetActiveScheme\0".as_ptr()))?;
        let lf = GetProcAddress(hk, windows::core::PCSTR(b"LocalFree\0".as_ptr()))?;
        Some(PowerApi {
            get_scheme: std::mem::transmute(get_s),
            set_scheme: std::mem::transmute(set_s),
            local_free: std::mem::transmute(lf),
        })
    })
    .as_ref()
}

fn query_wifi_radio_winrt() -> Option<bool> {
    let op = Radio::GetRadiosAsync().ok()?;
    let radios = op.get().ok()?;
    for r in radios {
        if r.Kind().ok() == Some(RadioKind::WiFi) {
            return Some(r.State().ok() == Some(RadioState::On));
        }
    }
    None
}

pub fn set_radio_power(on: bool) {
    if let Ok(op) = Radio::GetRadiosAsync() {
        if let Ok(radios) = op.get() {
            for r in radios {
                if r.Kind().ok() == Some(RadioKind::WiFi) {
                    let target = if on { RadioState::On } else { RadioState::Off };
                    if let Ok(set_op) = r.SetStateAsync(target) {
                        let _ = set_op.get();
                    }
                }
            }
        }
    }
}

pub fn trigger_scan() {
    let Some(api) = wlan_api() else {
        return;
    };
    let Some(scan_fn) = api.scan else {
        return;
    };
    unsafe {
        let mut ver = 0u32;
        let mut client = HANDLE::default();
        if (api.open)(2, std::ptr::null_mut(), &mut ver, &mut client) != 0 {
            return;
        }
        let mut if_list: *mut WlanInterfaceInfoList = std::ptr::null_mut();
        if (api.enum_if)(client, std::ptr::null_mut(), &mut if_list) == 0 && !if_list.is_null() {
            let count = (*if_list).number_of_items as usize;
            let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
            for iface in infos {
                let _ = scan_fn(
                    client,
                    &iface.interface_guid,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                );
            }
            (api.free_mem)(if_list as *mut _);
        }
        let _ = (api.close)(client, std::ptr::null_mut());
    }
}

unsafe fn read_saved_profiles(api: &WlanApi, client: HANDLE, iface_guid: &GUID) -> Vec<String> {
    let mut out = Vec::new();
    let Some(get_prof) = api.get_profile_list else {
        return out;
    };
    let mut prof_list: *mut WlanProfileInfoList = std::ptr::null_mut();
    if get_prof(client, iface_guid, std::ptr::null_mut(), &mut prof_list) == 0 && !prof_list.is_null() {
        let count = (*prof_list).number_of_items as usize;
        let items = std::slice::from_raw_parts((*prof_list).profile_info.as_ptr(), count);
        let mut seen = HashSet::new();
        for p in items {
            let len = p
                .str_profile_name
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(p.str_profile_name.len());
            let name = String::from_utf16_lossy(&p.str_profile_name[..len]);
            if !name.is_empty() && seen.insert(name.clone()) {
                out.push(name);
            }
        }
        (api.free_mem)(prof_list as *mut _);
    }
    out
}

pub fn refresh(state: &Arc<Mutex<SystemState>>) {
    refresh_wifi_internal(state, true);
    refresh_battery(state);
    refresh_power_mode(state);
}

pub fn refresh_status_only(state: &Arc<Mutex<SystemState>>) {
    refresh_wifi_internal(state, false);
}

fn refresh_wifi_internal(state: &Arc<Mutex<SystemState>>, include_networks: bool) {
    let radio_on = query_wifi_radio_winrt();
    let Some(api) = wlan_api() else {
        if let Ok(mut g) = state.lock() {
            g.wifi_available = radio_on.is_some();
            if let Some(r) = radio_on {
                g.wifi_enabled = r;
            }
        }
        return;
    };

    unsafe {
        let mut ver = 0u32;
        let mut client = HANDLE::default();
        if (api.open)(2, std::ptr::null_mut(), &mut ver, &mut client) != 0 {
            if let Ok(mut g) = state.lock() {
                g.wifi_available = radio_on.is_some();
                if let Some(r) = radio_on {
                    g.wifi_enabled = r;
                }
            }
            return;
        }
        let mut if_list: *mut WlanInterfaceInfoList = std::ptr::null_mut();
        let mut avail = false;
        let mut enabled = false;
        let mut current_ssid = String::new();
        let mut current_signal = 0u32;
        let mut nets_out = Vec::new();
        let mut saved_names = Vec::new();

        if (api.enum_if)(client, std::ptr::null_mut(), &mut if_list) == 0 && !if_list.is_null() {
            let count = (*if_list).number_of_items as usize;
            if count > 0 {
                avail = true;
                let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
                let first = &infos[0];
                enabled = first.state != 0;

                if include_networks {
                    saved_names = read_saved_profiles(api, client, &first.interface_guid);
                }
                let saved_set: HashSet<&str> = saved_names.iter().map(|s| s.as_str()).collect();

                let mut net_list: *mut WlanAvailableNetworkList = std::ptr::null_mut();
                if (api.avail_nets)(client, &first.interface_guid, 0, std::ptr::null_mut(), &mut net_list) == 0
                    && !net_list.is_null()
                {
                    let ncount = (*net_list).number_of_items as usize;
                    let nets = std::slice::from_raw_parts((*net_list).network.as_ptr(), ncount);
                    let mut seen = HashSet::new();
                    for n in nets {
                        let slen = (n.dot11_ssid.ssid_length as usize).min(32);
                        let ssid = String::from_utf8_lossy(&n.dot11_ssid.ssid[..slen]).to_string();
                        if ssid.is_empty() || !seen.insert(ssid.clone()) {
                            continue;
                        }
                        let is_conn = (n.flags & 0x1) != 0;
                        let plen = n
                            .profile_name
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(n.profile_name.len());
                        let prof = String::from_utf16_lossy(&n.profile_name[..plen]);
                        if is_conn {
                            current_ssid = ssid.clone();
                            current_signal = n.wlan_signal_quality;
                        }
                        if include_networks {
                            let is_saved = !prof.is_empty()
                                || saved_set.contains(ssid.as_str())
                                || (!prof.is_empty() && saved_set.contains(prof.as_str()));
                            nets_out.push(WifiNetworkInfo {
                                ssid,
                                signal: n.wlan_signal_quality,
                                secured: n.security_enabled != 0,
                                connected: is_conn,
                                is_saved,
                                profile_name: prof,
                            });
                        }
                    }
                    (api.free_mem)(net_list as *mut _);
                }
            }
            (api.free_mem)(if_list as *mut _);
        }
        let _ = (api.close)(client, std::ptr::null_mut());

        nets_out.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal.cmp(&a.signal)));

        let mut saved_profiles_out = Vec::new();
        if include_networks {
            for name in saved_names {
                let in_range = nets_out
                    .iter()
                    .any(|n| n.ssid == name || n.profile_name == name);
                let connected = !current_ssid.is_empty()
                    && (name == current_ssid
                        || nets_out
                            .iter()
                            .any(|n| n.connected && (n.ssid == name || n.profile_name == name)));
                saved_profiles_out.push(WifiSavedProfile {
                    name,
                    in_range,
                    connected,
                });
            }
            saved_profiles_out.sort_by(|a, b| {
                b.connected
                    .cmp(&a.connected)
                    .then(b.in_range.cmp(&a.in_range))
                    .then(a.name.cmp(&b.name))
            });
        }

        let final_enabled = match radio_on {
            Some(r) => r || !current_ssid.is_empty(),
            None => enabled || !current_ssid.is_empty(),
        };

        if let Ok(mut g) = state.lock() {
            g.wifi_available = avail || radio_on.is_some();
            g.wifi_enabled = final_enabled;
            g.wifi_ssid = current_ssid;
            g.wifi_signal = current_signal;
            if include_networks {
                g.wifi_networks = nets_out;
                g.wifi_saved_profiles = saved_profiles_out;
            }
        }
    }
}

pub fn connect_ssid(ssid: &str) -> bool {
    let Some(api) = wlan_api() else {
        return false;
    };
    unsafe {
        let mut ver = 0u32;
        let mut client = HANDLE::default();
        if (api.open)(2, std::ptr::null_mut(), &mut ver, &mut client) != 0 {
            return false;
        }
        let mut initiated = false;
        let mut if_list: *mut WlanInterfaceInfoList = std::ptr::null_mut();
        if (api.enum_if)(client, std::ptr::null_mut(), &mut if_list) == 0 && !if_list.is_null() {
            let count = (*if_list).number_of_items as usize;
            if count > 0 {
                let first = &(*if_list).interface_info[0];
                let saved = read_saved_profiles(api, client, &first.interface_guid);

                let mut matched_profile: Option<String> = None;
                let mut open_ssid: Option<Dot11Ssid> = None;

                let mut net_list: *mut WlanAvailableNetworkList = std::ptr::null_mut();
                if (api.avail_nets)(client, &first.interface_guid, 0, std::ptr::null_mut(), &mut net_list) == 0
                    && !net_list.is_null()
                {
                    let ncount = (*net_list).number_of_items as usize;
                    let nets = std::slice::from_raw_parts((*net_list).network.as_ptr(), ncount);
                    for n in nets {
                        let slen = (n.dot11_ssid.ssid_length as usize).min(32);
                        let net_ssid = String::from_utf8_lossy(&n.dot11_ssid.ssid[..slen]).to_string();
                        let plen = n
                            .profile_name
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(n.profile_name.len());
                        let prof = String::from_utf16_lossy(&n.profile_name[..plen]);
                        if net_ssid == ssid || (!prof.is_empty() && prof == ssid) {
                            if !prof.is_empty() {
                                matched_profile = Some(prof);
                                break;
                            } else if n.security_enabled == 0 && open_ssid.is_none() {
                                open_ssid = Some(Dot11Ssid {
                                    ssid_length: n.dot11_ssid.ssid_length,
                                    ssid: n.dot11_ssid.ssid,
                                });
                            }
                        }
                    }
                    (api.free_mem)(net_list as *mut _);
                }

                if matched_profile.is_none() {
                    if let Some(p) = saved.into_iter().find(|p| p == ssid) {
                        matched_profile = Some(p);
                    }
                }

                if let Some(prof_name) = matched_profile {
                    let wide = to_wide(&prof_name);
                    let params = WlanConnectionParameters {
                        wlan_connection_mode: 0, // wlan_connection_mode_profile
                        str_profile: PCWSTR(wide.as_ptr()),
                        dot11_ssid: std::ptr::null(),
                        desired_bssid_list: std::ptr::null(),
                        dot11_bss_type: 1, // dot11_BSS_type_infrastructure
                        flags: 0,
                    };
                    initiated = (api.connect)(client, &first.interface_guid, &params, std::ptr::null_mut()) == 0;
                } else if let Some(raw_ssid) = open_ssid {
                    let params = WlanConnectionParameters {
                        wlan_connection_mode: 3, // wlan_connection_mode_discovery_unsecure
                        str_profile: PCWSTR::null(),
                        dot11_ssid: &raw_ssid,
                        desired_bssid_list: std::ptr::null(),
                        dot11_bss_type: 1,
                        flags: 0,
                    };
                    initiated = (api.connect)(client, &first.interface_guid, &params, std::ptr::null_mut()) == 0;
                }
            }
            (api.free_mem)(if_list as *mut _);
        }
        let _ = (api.close)(client, std::ptr::null_mut());
        initiated
    }
}

pub fn disconnect() {
    let Some(api) = wlan_api() else {
        return;
    };
    unsafe {
        let mut ver = 0u32;
        let mut client = HANDLE::default();
        if (api.open)(2, std::ptr::null_mut(), &mut ver, &mut client) != 0 {
            return;
        }
        let mut if_list: *mut WlanInterfaceInfoList = std::ptr::null_mut();
        if (api.enum_if)(client, std::ptr::null_mut(), &mut if_list) == 0 && !if_list.is_null() {
            let count = (*if_list).number_of_items as usize;
            if count > 0 {
                let first = &(*if_list).interface_info[0];
                let _ = (api.disconnect)(client, &first.interface_guid, std::ptr::null_mut());
            }
            (api.free_mem)(if_list as *mut _);
        }
        let _ = (api.close)(client, std::ptr::null_mut());
    }
}

pub fn refresh_battery(state: &Arc<Mutex<SystemState>>) {
    unsafe {
        let mut sps = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut sps).is_ok() {
            let present = (sps.BatteryFlag & 128) == 0 && sps.BatteryLifePercent <= 100;
            let info = BatteryInfo {
                present,
                percent: if sps.BatteryLifePercent <= 100 {
                    sps.BatteryLifePercent
                } else {
                    100
                },
                charging: (sps.BatteryFlag & 8) != 0,
                ac_online: sps.ACLineStatus == 1,
            };
            if let Ok(mut g) = state.lock() {
                g.battery = info;
            }
        }
    }
}

pub fn refresh_power_mode(state: &Arc<Mutex<SystemState>>) {
    let Some(api) = power_api() else {
        return;
    };
    unsafe {
        let mut pguid: *mut GUID = std::ptr::null_mut();
        if (api.get_scheme)(std::ptr::null_mut(), &mut pguid) == 0 && !pguid.is_null() {
            let g = *pguid;
            let _ = (api.local_free)(pguid as *mut _);
            let mode = if g == GUID_SAVER {
                PowerMode::Saver
            } else if g == GUID_PERF {
                PowerMode::Performance
            } else {
                PowerMode::Balanced
            };
            if let Ok(mut s) = state.lock() {
                s.power_mode = mode;
            }
        }
    }
}

pub fn cycle_power_mode(state: &Arc<Mutex<SystemState>>) {
    let next = {
        let cur = state.lock().map(|g| g.power_mode).unwrap_or_default();
        match cur {
            PowerMode::Balanced => PowerMode::Performance,
            PowerMode::Performance => PowerMode::Saver,
            PowerMode::Saver => PowerMode::Balanced,
        }
    };
    if let Some(api) = power_api() {
        let guid = match next {
            PowerMode::Saver => &GUID_SAVER,
            PowerMode::Balanced => &GUID_BALANCED,
            PowerMode::Performance => &GUID_PERF,
        };
        unsafe {
            let _ = (api.set_scheme)(std::ptr::null_mut(), guid);
        }
    }
    if let Ok(mut g) = state.lock() {
        g.power_mode = next;
    }
}

#[allow(dead_code)]
const _KEEP_HWND: Option<HWND> = None;
