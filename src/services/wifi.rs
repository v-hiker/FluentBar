use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{Interface, GUID, PCWSTR};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Foundation::{CO_E_NOTINITIALIZED, HANDLE, HMODULE, HWND};
use windows::Win32::Networking::NetworkListManager::{
    INetworkListManager, NetworkListManager, NA_InternetConnectivityV4, NA_InternetConnectivityV6,
    NLM_CONNECTIVITY_IPV4_INTERNET, NLM_CONNECTIVITY_IPV6_INTERNET,
    NLM_INTERNET_CONNECTIVITY_WEBHIJACK,
};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use crate::native::to_wide;
use crate::services::{
    BatteryInfo, PowerMode, SystemState, WifiConnectError, WifiConnectivity, WifiHiddenSecurity,
    WifiNetworkInfo, WifiSavedProfile,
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
struct WlanAssociationAttributes {
    dot11_ssid: Dot11Ssid,
    dot11_bss_type: u32,
    dot11_bssid: [u8; 6],
    dot11_phy_type: u32,
    u_dot11_phy_index: u32,
    wlan_signal_quality: u32,
    ul_rx_rate: u32,
    ul_tx_rate: u32,
}

#[repr(C)]
struct WlanSecurityAttributes {
    security_enabled: i32,
    onex_enabled: i32,
    dot11_auth_algorithm: u32,
    dot11_cipher_algorithm: u32,
}

#[repr(C)]
struct WlanConnectionAttributes {
    is_state: u32,
    wlan_connection_mode: u32,
    str_profile_name: [u16; 256],
    wlan_association_attributes: WlanAssociationAttributes,
    wlan_security_attributes: WlanSecurityAttributes,
}

const _: () = assert!(std::mem::size_of::<WlanConnectionAttributes>() == 604);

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
type FnWlanQueryInterface = unsafe extern "system" fn(
    HANDLE,
    *const GUID,
    u32,
    *mut c_void,
    *mut u32,
    *mut *mut c_void,
    *mut u32,
) -> u32;
type FnWlanGetAvailableNetworkList = unsafe extern "system" fn(HANDLE, *const GUID, u32, *mut c_void, *mut *mut WlanAvailableNetworkList) -> u32;
type FnWlanConnect = unsafe extern "system" fn(HANDLE, *const GUID, *const WlanConnectionParameters, *mut c_void) -> u32;
type FnWlanDisconnect = unsafe extern "system" fn(HANDLE, *const GUID, *mut c_void) -> u32;
type FnWlanScan = unsafe extern "system" fn(HANDLE, *const GUID, *const Dot11Ssid, *const c_void, *mut c_void) -> u32;
type FnWlanGetProfileList = unsafe extern "system" fn(HANDLE, *const GUID, *mut c_void, *mut *mut WlanProfileInfoList) -> u32;
type FnWlanGetProfile = unsafe extern "system" fn(HANDLE, *const GUID, PCWSTR, *mut c_void, *mut *mut u16, *mut u32, *mut u32) -> u32;
type FnWlanSetProfile = unsafe extern "system" fn(HANDLE, *const GUID, u32, PCWSTR, PCWSTR, i32, *mut c_void, *mut u32) -> u32;
type FnWlanSetProfileEapXmlUserData = unsafe extern "system" fn(HANDLE, *const GUID, PCWSTR, u32, PCWSTR, *mut c_void) -> u32;
type FnWlanDeleteProfile = unsafe extern "system" fn(HANDLE, *const GUID, PCWSTR, *mut c_void) -> u32;

const WLAN_PROFILE_USER: u32 = 2;
const WLAN_INTF_OPCODE_CURRENT_CONNECTION: u32 = 7;
const WLAN_ERROR_INVALID_STATE: u32 = 5023;

const AUTH_OPEN: u32 = 1;
const AUTH_SHARED_KEY: u32 = 2;
const AUTH_WPA_ENT: u32 = 3;
const AUTH_WPA_PSK: u32 = 4;
const AUTH_RSNA_ENT: u32 = 6;
const AUTH_RSNA_PSK: u32 = 7;
const AUTH_WPA3_ENT_192_LEGACY: u32 = 8;
const AUTH_WPA3_SAE: u32 = 9;
const AUTH_OWE: u32 = 10;
const AUTH_WPA3_ENT_192: u32 = 11;
const AUTH_WPA3_ENT: u32 = 12;

fn is_wep_cipher(cipher_algo: u32) -> bool {
    matches!(cipher_algo, 1 | 5 | 0x101)
}

fn is_enterprise_auth(auth_algo: u32) -> bool {
    matches!(
        auth_algo,
        AUTH_WPA_ENT | AUTH_RSNA_ENT | AUTH_WPA3_ENT_192_LEGACY | AUTH_WPA3_ENT_192 | AUTH_WPA3_ENT
    )
}

struct WlanApi {
    open: FnWlanOpenHandle,
    close: FnWlanCloseHandle,
    enum_if: FnWlanEnumInterfaces,
    free_mem: FnWlanFreeMemory,
    query_interface: Option<FnWlanQueryInterface>,
    avail_nets: FnWlanGetAvailableNetworkList,
    connect: FnWlanConnect,
    disconnect: FnWlanDisconnect,
    scan: Option<FnWlanScan>,
    get_profile_list: Option<FnWlanGetProfileList>,
    get_profile: Option<FnWlanGetProfile>,
    set_profile: Option<FnWlanSetProfile>,
    set_eap_user_data: Option<FnWlanSetProfileEapXmlUserData>,
    delete_profile: Option<FnWlanDeleteProfile>,
}

fn wlan_api() -> Option<&'static WlanApi> {
    static API: OnceLock<Option<WlanApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let hmod: HMODULE =
            LoadLibraryExW(windows::core::w!("wlanapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
                .ok()?;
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
            query_interface: load!("WlanQueryInterface", FnWlanQueryInterface),
            avail_nets: load!("WlanGetAvailableNetworkList", FnWlanGetAvailableNetworkList)?,
            connect: load!("WlanConnect", FnWlanConnect)?,
            disconnect: load!("WlanDisconnect", FnWlanDisconnect)?,
            scan: load!("WlanScan", FnWlanScan),
            get_profile_list: load!("WlanGetProfileList", FnWlanGetProfileList),
            get_profile: load!("WlanGetProfile", FnWlanGetProfile),
            set_profile: load!("WlanSetProfile", FnWlanSetProfile),
            set_eap_user_data: load!("WlanSetProfileEapXmlUserData", FnWlanSetProfileEapXmlUserData),
            delete_profile: load!("WlanDeleteProfile", FnWlanDeleteProfile),
        })
    })
    .as_ref()
}

fn pick_primary_interface(infos: &[WlanInterfaceInfo]) -> &WlanInterfaceInfo {
    infos
        .iter()
        .find(|i| i.state == 1)
        .or_else(|| infos.iter().find(|i| i.state != 0))
        .unwrap_or(&infos[0])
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
        let hp = LoadLibraryExW(
            windows::core::w!("powrprof.dll"),
            None,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .ok()?;
        let hk = LoadLibraryExW(
            windows::core::w!("kernel32.dll"),
            None,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .ok()?;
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

pub fn parse_profile_auto_connect(xml: &str) -> bool {
    let Some(start) = xml.find("<connectionMode>") else {
        return true;
    };
    let rest = &xml[start + "<connectionMode>".len()..];
    let Some(end) = rest.find("</connectionMode>") else {
        return true;
    };
    rest[..end].trim().eq_ignore_ascii_case("auto")
}

pub fn patch_profile_auto_connect(xml: &str, auto_connect: bool) -> String {
    let target = if auto_connect { "auto" } else { "manual" };
    if let Some(start) = xml.find("<connectionMode>") {
        let content_start = start + "<connectionMode>".len();
        if let Some(rel_end) = xml[content_start..].find("</connectionMode>") {
            let content_end = content_start + rel_end;
            let mut out = String::with_capacity(xml.len() + 8);
            out.push_str(&xml[..content_start]);
            out.push_str(target);
            out.push_str(&xml[content_end..]);
            return out;
        }
    }
    if let Some(pos) = xml.find("</connectionType>") {
        let insert_at = pos + "</connectionType>".len();
        let mut out = String::with_capacity(xml.len() + 48);
        out.push_str(&xml[..insert_at]);
        out.push_str("\r\n\t<connectionMode>");
        out.push_str(target);
        out.push_str("</connectionMode>");
        out.push_str(&xml[insert_at..]);
        return out;
    }
    xml.to_string()
}

unsafe fn read_utf16_ptr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
}

unsafe fn read_profile_xml(
    api: &WlanApi,
    client: HANDLE,
    iface_guid: &GUID,
    profile_name: &str,
) -> Option<(String, u32)> {
    let get_prof = api.get_profile?;
    let wide = to_wide(profile_name);
    let mut xml_ptr: *mut u16 = std::ptr::null_mut();
    let mut flags = 0u32;
    let rc = get_prof(
        client,
        iface_guid,
        PCWSTR(wide.as_ptr()),
        std::ptr::null_mut(),
        &mut xml_ptr,
        &mut flags,
        std::ptr::null_mut(),
    );
    if rc != 0 || xml_ptr.is_null() {
        if !xml_ptr.is_null() {
            (api.free_mem)(xml_ptr.cast());
        }
        return None;
    }
    let xml = read_utf16_ptr_to_string(xml_ptr);
    (api.free_mem)(xml_ptr.cast());
    Some((xml, flags))
}

unsafe fn read_saved_profiles(
    api: &WlanApi,
    client: HANDLE,
    iface_guid: &GUID,
    read_auto_connect: bool,
) -> Vec<(String, bool)> {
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
                let auto_connect = if read_auto_connect {
                    read_profile_xml(api, client, iface_guid, &name)
                        .map(|(xml, _)| parse_profile_auto_connect(&xml))
                        .unwrap_or(true)
                } else {
                    true
                };
                out.push((name, auto_connect));
            }
        }
        (api.free_mem)(prof_list as *mut _);
    }
    out
}

fn read_property_bag_u32(bag: &IPropertyBag, name: PCWSTR) -> Option<u32> {
    let mut var = windows::core::VARIANT::default();
    unsafe {
        if bag.Read(name, &mut var, None).is_err() {
            return None;
        }
    }
    u32::try_from(&var)
        .ok()
        .or_else(|| i32::try_from(&var).ok().map(|v| v as u32))
}

unsafe fn query_with_nlm(nlm: &INetworkListManager, iface_guid: &GUID) -> WifiConnectivity {
    let Ok(conns) = nlm.GetNetworkConnections() else {
        return WifiConnectivity::Unknown;
    };
    let mut slot = [None];
    while conns.Next(&mut slot, None).is_ok() {
        let Some(conn) = slot[0].take() else {
            break;
        };
        if conn.GetAdapterId().ok().as_ref() != Some(iface_guid) {
            continue;
        }
        let mut captive = false;
        if let Ok(net) = conn.GetNetwork() {
            if let Ok(bag) = net.cast::<IPropertyBag>() {
                let hijack_mask = NLM_INTERNET_CONNECTIVITY_WEBHIJACK.0 as u32;
                let v4 = read_property_bag_u32(&bag, NA_InternetConnectivityV4).unwrap_or(0);
                let v6 = read_property_bag_u32(&bag, NA_InternetConnectivityV6).unwrap_or(0);
                captive = ((v4 | v6) & hijack_mask) != 0;
            }
        }
        if captive {
            return WifiConnectivity::CaptivePortal;
        }
        if let Ok(c) = conn.GetConnectivity() {
            let has_internet = (c.0 & NLM_CONNECTIVITY_IPV4_INTERNET.0) != 0
                || (c.0 & NLM_CONNECTIVITY_IPV6_INTERNET.0) != 0;
            return if has_internet {
                WifiConnectivity::Internet
            } else {
                WifiConnectivity::NoInternet
            };
        }
        return WifiConnectivity::NoInternet;
    }
    WifiConnectivity::Unknown
}

fn query_interface_connectivity(iface_guid: &GUID) -> WifiConnectivity {
    unsafe {
        let (nlm, did_init) =
            match CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL)
            {
                Ok(nlm) => (nlm, false),
                Err(e) if e.code() == CO_E_NOTINITIALIZED => {
                    let ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
                    match CoCreateInstance::<_, INetworkListManager>(
                        &NetworkListManager,
                        None,
                        CLSCTX_ALL,
                    ) {
                        Ok(nlm) => (nlm, ok),
                        Err(_) => {
                            if ok {
                                CoUninitialize();
                            }
                            return WifiConnectivity::Unknown;
                        }
                    }
                }
                Err(_) => return WifiConnectivity::Unknown,
            };
        let out = query_with_nlm(&nlm, iface_guid);
        drop(nlm);
        if did_init {
            CoUninitialize();
        }
        out
    }
}

fn extract_current_connection(attrs: &WlanConnectionAttributes) -> (String, u32) {
    if attrs.is_state != 1 {
        return (String::new(), 0);
    }
    let association = &attrs.wlan_association_attributes;
    let ssid = &association.dot11_ssid;
    let len = (ssid.ssid_length as usize).min(ssid.ssid.len());
    (
        String::from_utf8_lossy(&ssid.ssid[..len]).into_owned(),
        association.wlan_signal_quality,
    )
}

unsafe fn query_current_connection(
    api: &WlanApi,
    client: HANDLE,
    iface_guid: &GUID,
) -> Option<(String, u32)> {
    let query = api.query_interface?;
    let mut data_size = 0;
    let mut data_ptr = std::ptr::null_mut();
    let rc = query(
        client,
        iface_guid,
        WLAN_INTF_OPCODE_CURRENT_CONNECTION,
        std::ptr::null_mut(),
        &mut data_size,
        &mut data_ptr,
        std::ptr::null_mut(),
    );
    let connection = if rc == 0
        && !data_ptr.is_null()
        && data_size as usize >= std::mem::size_of::<WlanConnectionAttributes>()
    {
        Some(extract_current_connection(
            &*data_ptr.cast::<WlanConnectionAttributes>(),
        ))
    } else if rc == WLAN_ERROR_INVALID_STATE {
        Some((String::new(), 0))
    } else {
        None
    };
    if !data_ptr.is_null() {
        (api.free_mem)(data_ptr);
    }
    connection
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
        let mut nets_out: Vec<WifiNetworkInfo> = Vec::new();
        let mut saved_entries: Vec<(String, bool)> = Vec::new();
        let mut active_iface_guid: Option<GUID> = None;

        if (api.enum_if)(client, std::ptr::null_mut(), &mut if_list) == 0 && !if_list.is_null() {
            let count = (*if_list).number_of_items as usize;
            if count > 0 {
                avail = true;
                let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
                let first = pick_primary_interface(infos);
                active_iface_guid = Some(first.interface_guid);
                enabled = first.state != 0;

                let current_connection = if include_networks {
                    saved_entries = read_saved_profiles(api, client, &first.interface_guid, true);
                    None
                } else {
                    query_current_connection(api, client, &first.interface_guid)
                };
                if let Some((ssid, signal)) = current_connection {
                    current_ssid = ssid;
                    current_signal = signal;
                } else {
                    let saved_map: HashMap<&str, bool> =
                        saved_entries.iter().map(|(s, a)| (s.as_str(), *a)).collect();

                    let mut net_list: *mut WlanAvailableNetworkList = std::ptr::null_mut();
                    let mut net_rc =
                        (api.avail_nets)(client, &first.interface_guid, 2, std::ptr::null_mut(), &mut net_list);
                    if net_rc != 0 || net_list.is_null() {
                        if !net_list.is_null() {
                            (api.free_mem)(net_list.cast());
                        }
                        net_list = std::ptr::null_mut();
                        net_rc = (api.avail_nets)(
                            client,
                            &first.interface_guid,
                            0,
                            std::ptr::null_mut(),
                            &mut net_list,
                        );
                    }
                    if net_rc == 0 && !net_list.is_null() {
                        let ncount = (*net_list).number_of_items as usize;
                        let nets = std::slice::from_raw_parts((*net_list).network.as_ptr(), ncount);
                        let mut idx_by_ssid: HashMap<String, usize> = HashMap::new();
                        for n in nets {
                            let slen = (n.dot11_ssid.ssid_length as usize).min(32);
                            let ssid = String::from_utf8_lossy(&n.dot11_ssid.ssid[..slen]).to_string();
                            if ssid.is_empty() {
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
                                current_signal = current_signal.max(n.wlan_signal_quality);
                            }
                            if include_networks {
                                let is_saved_entry = !prof.is_empty()
                                    || saved_map.contains_key(ssid.as_str())
                                    || (!prof.is_empty() && saved_map.contains_key(prof.as_str()));
                                let entry_auto = if is_saved_entry {
                                    (!prof.is_empty())
                                        .then(|| saved_map.get(prof.as_str()).copied())
                                        .flatten()
                                        .or_else(|| saved_map.get(ssid.as_str()).copied())
                                        .unwrap_or(true)
                                } else {
                                    n.security_enabled != 0 && n.dot11_default_auth_algorithm != AUTH_OWE
                                };
                                if let Some(&existing_idx) = idx_by_ssid.get(&ssid) {
                                    let entry = &mut nets_out[existing_idx];
                                    entry.signal = entry.signal.max(n.wlan_signal_quality);
                                    entry.connected |= is_conn;
                                    entry.secured |= n.security_enabled != 0;
                                    if !entry.is_saved && is_saved_entry {
                                        entry.auto_connect = entry_auto;
                                    }
                                    entry.is_saved |= is_saved_entry;
                                    if entry.profile_name.is_empty() && !prof.is_empty() {
                                        entry.profile_name = prof;
                                    }
                                    if entry.auth_algo == 0 && n.dot11_default_auth_algorithm != 0 {
                                        entry.auth_algo = n.dot11_default_auth_algorithm;
                                    }
                                    if entry.cipher_algo == 0 && n.dot11_default_cipher_algorithm != 0 {
                                        entry.cipher_algo = n.dot11_default_cipher_algorithm;
                                    }
                                } else {
                                    idx_by_ssid.insert(ssid.clone(), nets_out.len());
                                    nets_out.push(WifiNetworkInfo {
                                        ssid,
                                        signal: n.wlan_signal_quality,
                                        secured: n.security_enabled != 0,
                                        connected: is_conn,
                                        is_saved: is_saved_entry,
                                        auto_connect: entry_auto,
                                        profile_name: prof,
                                        auth_algo: n.dot11_default_auth_algorithm,
                                        cipher_algo: n.dot11_default_cipher_algorithm,
                                    });
                                }
                            }
                        }
                    }
                    if !net_list.is_null() {
                        (api.free_mem)(net_list.cast());
                    }
                }
            }
            (api.free_mem)(if_list as *mut _);
        }
        let _ = (api.close)(client, std::ptr::null_mut());

        nets_out.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal.cmp(&a.signal)));

        let mut saved_profiles_out = Vec::new();
        if include_networks {
            for (name, auto_connect) in saved_entries {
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
                    auto_connect,
                });
            }
            saved_profiles_out.sort_by(|a, b| {
                b.connected
                    .cmp(&a.connected)
                    .then(b.in_range.cmp(&a.in_range))
                    .then(a.name.cmp(&b.name))
            });
        }

        let connectivity = if !current_ssid.is_empty() {
            active_iface_guid
                .as_ref()
                .map(query_interface_connectivity)
                .unwrap_or(WifiConnectivity::Unknown)
        } else {
            WifiConnectivity::Unknown
        };

        let final_enabled = match radio_on {
            Some(r) => r || !current_ssid.is_empty(),
            None => enabled || !current_ssid.is_empty(),
        };

        if let Ok(mut g) = state.lock() {
            g.wifi_available = avail || radio_on.is_some();
            g.wifi_enabled = final_enabled;
            g.wifi_ssid = current_ssid;
            g.wifi_signal = current_signal;
            g.wifi_connectivity = connectivity;
            if include_networks {
                g.wifi_networks = nets_out;
                g.wifi_saved_profiles = saved_profiles_out;
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WifiConnectOutcome {
    Initiated { created_profile: Option<String> },
    NeedsPassword,
    NeedsEnterpriseSettings,
    Failed(WifiConnectError),
}

pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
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

pub fn ssid_to_hex(ssid: &str) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(ssid.len() * 2);
    for b in ssid.as_bytes() {
        let _ = write!(hex, "{:02X}", b);
    }
    hex
}

pub fn validate_wifi_passphrase(auth_algo: u32, cipher_algo: u32, pass: &str) -> bool {
    let len = pass.len();
    if auth_algo == AUTH_SHARED_KEY || (auth_algo == AUTH_OPEN && is_wep_cipher(cipher_algo)) {
        // WEP: 5 or 13 ASCII chars, or 10 or 26 hex digits
        len == 5
            || len == 13
            || ((len == 10 || len == 26) && pass.bytes().all(|b| b.is_ascii_hexdigit()))
    } else {
        // WPA/WPA2/WPA3-PSK/SAE: 8..=63 ASCII chars (or 64 hex PSK for WPA2)
        (8..=63).contains(&len) || (len == 64 && pass.bytes().all(|b| b.is_ascii_hexdigit()))
    }
}

pub fn build_wlan_profile_xml(
    ssid: &str,
    auth_algo: u32,
    cipher_algo: u32,
    password: Option<&str>,
    auto_connect: bool,
) -> String {
    build_wlan_profile_xml_ex(ssid, auth_algo, cipher_algo, password, auto_connect, false)
}

pub fn build_wlan_profile_xml_ex(
    ssid: &str,
    auth_algo: u32,
    cipher_algo: u32,
    password: Option<&str>,
    auto_connect: bool,
    non_broadcast: bool,
) -> String {
    let esc_ssid = xml_escape(ssid);
    let hex_ssid = ssid_to_hex(ssid);
    let conn_mode = if auto_connect { "auto" } else { "manual" };
    let non_broadcast_xml = if non_broadcast {
        "\r\n\t\t<nonBroadcast>true</nonBroadcast>"
    } else {
        ""
    };

    let security_xml = if let Some(pass) = password {
        let esc_pass = xml_escape(pass);
        let enc = if cipher_algo == 2 { "TKIP" } else { "AES" };
        match auth_algo {
            AUTH_WPA3_SAE => format!(
                "\t\t<security>\r\n\
                 \t\t\t<authEncryption>\r\n\
                 \t\t\t\t<authentication>WPA3SAE</authentication>\r\n\
                 \t\t\t\t<encryption>AES</encryption>\r\n\
                 \t\t\t\t<useOneX>false</useOneX>\r\n\
                 \t\t\t\t<transitionMode xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v4\">true</transitionMode>\r\n\
                 \t\t\t</authEncryption>\r\n\
                 \t\t\t<sharedKey>\r\n\
                 \t\t\t\t<keyType>passPhrase</keyType>\r\n\
                 \t\t\t\t<protected>false</protected>\r\n\
                 \t\t\t\t<keyMaterial>{esc_pass}</keyMaterial>\r\n\
                 \t\t\t</sharedKey>\r\n\
                 \t\t</security>"
            ),
            AUTH_WPA_PSK => format!(
                "\t\t<security>\r\n\
                 \t\t\t<authEncryption>\r\n\
                 \t\t\t\t<authentication>WPAPSK</authentication>\r\n\
                 \t\t\t\t<encryption>{enc}</encryption>\r\n\
                 \t\t\t\t<useOneX>false</useOneX>\r\n\
                 \t\t\t</authEncryption>\r\n\
                 \t\t\t<sharedKey>\r\n\
                 \t\t\t\t<keyType>passPhrase</keyType>\r\n\
                 \t\t\t\t<protected>false</protected>\r\n\
                 \t\t\t\t<keyMaterial>{esc_pass}</keyMaterial>\r\n\
                 \t\t\t</sharedKey>\r\n\
                 \t\t</security>"
            ),
            AUTH_SHARED_KEY | AUTH_OPEN if auth_algo == AUTH_SHARED_KEY || is_wep_cipher(cipher_algo) => {
                let auth_tag = if auth_algo == AUTH_OPEN { "open" } else { "shared" };
                format!(
                    "\t\t<security>\r\n\
                     \t\t\t<authEncryption>\r\n\
                     \t\t\t\t<authentication>{auth_tag}</authentication>\r\n\
                     \t\t\t\t<encryption>WEP</encryption>\r\n\
                     \t\t\t\t<useOneX>false</useOneX>\r\n\
                     \t\t\t</authEncryption>\r\n\
                     \t\t\t<sharedKey>\r\n\
                     \t\t\t\t<keyType>networkKey</keyType>\r\n\
                     \t\t\t\t<protected>false</protected>\r\n\
                     \t\t\t\t<keyMaterial>{esc_pass}</keyMaterial>\r\n\
                     \t\t\t</sharedKey>\r\n\
                     \t\t</security>"
                )
            }
            _ => format!(
                "\t\t<security>\r\n\
                 \t\t\t<authEncryption>\r\n\
                 \t\t\t\t<authentication>WPA2PSK</authentication>\r\n\
                 \t\t\t\t<encryption>{enc}</encryption>\r\n\
                 \t\t\t\t<useOneX>false</useOneX>\r\n\
                 \t\t\t</authEncryption>\r\n\
                 \t\t\t<sharedKey>\r\n\
                 \t\t\t\t<keyType>passPhrase</keyType>\r\n\
                 \t\t\t\t<protected>false</protected>\r\n\
                 \t\t\t\t<keyMaterial>{esc_pass}</keyMaterial>\r\n\
                 \t\t\t</sharedKey>\r\n\
                 \t\t</security>"
            ),
        }
    } else if auth_algo == AUTH_OWE {
        "\t\t<security>\r\n\
         \t\t\t<authEncryption>\r\n\
         \t\t\t\t<authentication>OWE</authentication>\r\n\
         \t\t\t\t<encryption>AES</encryption>\r\n\
         \t\t\t\t<useOneX>false</useOneX>\r\n\
         \t\t\t</authEncryption>\r\n\
         \t\t</security>"
            .to_string()
    } else {
        "\t\t<security>\r\n\
         \t\t\t<authEncryption>\r\n\
         \t\t\t\t<authentication>open</authentication>\r\n\
         \t\t\t\t<encryption>none</encryption>\r\n\
         \t\t\t\t<useOneX>false</useOneX>\r\n\
         \t\t\t</authEncryption>\r\n\
         \t\t</security>"
            .to_string()
    };

    format!(
        "<?xml version=\"1.0\"?>\r\n\
         <WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\r\n\
         \t<name>{esc_ssid}</name>\r\n\
         \t<SSIDConfig>\r\n\
         \t\t<SSID>\r\n\
         \t\t\t<hex>{hex_ssid}</hex>\r\n\
         \t\t\t<name>{esc_ssid}</name>\r\n\
         \t\t</SSID>{non_broadcast_xml}\r\n\
         \t</SSIDConfig>\r\n\
         \t<connectionType>ESS</connectionType>\r\n\
         \t<connectionMode>{conn_mode}</connectionMode>\r\n\
         \t<MSM>\r\n\
         {security_xml}\r\n\
         \t</MSM>\r\n\
         </WLANProfile>\r\n"
    )
}

pub fn build_enterprise_peap_profile_xml(ssid: &str, auth_algo: u32, auto_connect: bool) -> String {
    let esc_ssid = xml_escape(ssid);
    let hex_ssid = ssid_to_hex(ssid);
    let conn_mode = if auto_connect { "auto" } else { "manual" };
    let (auth_tag, enc_tag) = match auth_algo {
        AUTH_WPA_ENT => ("WPA", "AES"),
        AUTH_WPA3_ENT_192_LEGACY | AUTH_WPA3_ENT_192 => ("WPA3ENT192", "GCMP256"),
        AUTH_WPA3_ENT => ("WPA3ENT", "AES"),
        _ => ("WPA2", "AES"),
    };
    format!(
        "<?xml version=\"1.0\"?>\r\n\
         <WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\r\n\
         \t<name>{esc_ssid}</name>\r\n\
         \t<SSIDConfig>\r\n\
         \t\t<SSID>\r\n\
         \t\t\t<hex>{hex_ssid}</hex>\r\n\
         \t\t\t<name>{esc_ssid}</name>\r\n\
         \t\t</SSID>\r\n\
         \t</SSIDConfig>\r\n\
         \t<connectionType>ESS</connectionType>\r\n\
         \t<connectionMode>{conn_mode}</connectionMode>\r\n\
         \t<MSM>\r\n\
         \t\t<security>\r\n\
         \t\t\t<authEncryption>\r\n\
         \t\t\t\t<authentication>{auth_tag}</authentication>\r\n\
         \t\t\t\t<encryption>{enc_tag}</encryption>\r\n\
         \t\t\t\t<useOneX>true</useOneX>\r\n\
         \t\t\t</authEncryption>\r\n\
         \t\t\t<OneX xmlns=\"http://www.microsoft.com/networking/OneX/v1\">\r\n\
         \t\t\t\t<cacheUserData>true</cacheUserData>\r\n\
         \t\t\t\t<authMode>user</authMode>\r\n\
         \t\t\t\t<EAPConfig>\r\n\
         \t\t\t\t\t<EapHostConfig xmlns=\"http://www.microsoft.com/provisioning/EapHostConfig\">\r\n\
         \t\t\t\t\t\t<EapMethod>\r\n\
         \t\t\t\t\t\t\t<Type xmlns=\"http://www.microsoft.com/provisioning/EapCommon\">25</Type>\r\n\
         \t\t\t\t\t\t\t<VendorId xmlns=\"http://www.microsoft.com/provisioning/EapCommon\">0</VendorId>\r\n\
         \t\t\t\t\t\t\t<VendorType xmlns=\"http://www.microsoft.com/provisioning/EapCommon\">0</VendorType>\r\n\
         \t\t\t\t\t\t\t<AuthorId xmlns=\"http://www.microsoft.com/provisioning/EapCommon\">0</AuthorId>\r\n\
         \t\t\t\t\t\t</EapMethod>\r\n\
         \t\t\t\t\t\t<Config xmlns=\"http://www.microsoft.com/provisioning/EapHostConfig\">\r\n\
         \t\t\t\t\t\t\t<Eap xmlns=\"http://www.microsoft.com/provisioning/BaseEapConnectionPropertiesV1\">\r\n\
         \t\t\t\t\t\t\t\t<Type>25</Type>\r\n\
         \t\t\t\t\t\t\t\t<EapType xmlns=\"http://www.microsoft.com/provisioning/MsPeapConnectionPropertiesV1\">\r\n\
         \t\t\t\t\t\t\t\t\t<ServerValidation>\r\n\
         \t\t\t\t\t\t\t\t\t\t<DisableUserPromptForServerValidation>false</DisableUserPromptForServerValidation>\r\n\
         \t\t\t\t\t\t\t\t\t\t<ServerNames></ServerNames>\r\n\
         \t\t\t\t\t\t\t\t\t</ServerValidation>\r\n\
         \t\t\t\t\t\t\t\t\t<FastReconnect>true</FastReconnect>\r\n\
         \t\t\t\t\t\t\t\t\t<InnerEapOptional>false</InnerEapOptional>\r\n\
         \t\t\t\t\t\t\t\t\t<Eap xmlns=\"http://www.microsoft.com/provisioning/BaseEapConnectionPropertiesV1\">\r\n\
         \t\t\t\t\t\t\t\t\t\t<Type>26</Type>\r\n\
         \t\t\t\t\t\t\t\t\t\t<EapType xmlns=\"http://www.microsoft.com/provisioning/MsChapV2ConnectionPropertiesV1\">\r\n\
         \t\t\t\t\t\t\t\t\t\t\t<UseWinLogonCredentials>false</UseWinLogonCredentials>\r\n\
         \t\t\t\t\t\t\t\t\t\t</EapType>\r\n\
         \t\t\t\t\t\t\t\t\t</Eap>\r\n\
         \t\t\t\t\t\t\t\t\t<EnableQuarantineChecks>false</EnableQuarantineChecks>\r\n\
         \t\t\t\t\t\t\t\t\t<RequireCryptoBinding>false</RequireCryptoBinding>\r\n\
         \t\t\t\t\t\t\t\t\t<PeapExtensions>\r\n\
         \t\t\t\t\t\t\t\t\t\t<PerformServerValidation xmlns=\"http://www.microsoft.com/provisioning/MsPeapConnectionPropertiesV2\">false</PerformServerValidation>\r\n\
         \t\t\t\t\t\t\t\t\t\t<AcceptServerName xmlns=\"http://www.microsoft.com/provisioning/MsPeapConnectionPropertiesV2\">false</AcceptServerName>\r\n\
         \t\t\t\t\t\t\t\t\t</PeapExtensions>\r\n\
         \t\t\t\t\t\t\t\t</EapType>\r\n\
         \t\t\t\t\t\t\t</Eap>\r\n\
         \t\t\t\t\t\t</Config>\r\n\
         \t\t\t\t\t</EapHostConfig>\r\n\
         \t\t\t\t</EAPConfig>\r\n\
         \t\t\t</OneX>\r\n\
         \t\t</security>\r\n\
         \t</MSM>\r\n\
         </WLANProfile>\r\n"
    )
}

pub fn build_peap_user_data_xml(username: &str, password: &str) -> String {
    let (domain, user) = match username.split_once('\\') {
        Some((d, u)) if !d.is_empty() && !u.is_empty() => (d, u),
        _ => ("", username),
    };
    let esc_user = xml_escape(user);
    let esc_pass = xml_escape(password);
    let esc_dom = xml_escape(domain);
    format!(
        "<?xml version=\"1.0\"?>\r\n\
         <EapHostUserCredentials xmlns=\"http://www.microsoft.com/provisioning/EapHostUserCredentials\" \
         xmlns:eapCommon=\"http://www.microsoft.com/provisioning/EapCommon\" \
         xmlns:baseEap=\"http://www.microsoft.com/provisioning/BaseEapMethodUserCredentials\">\r\n\
         \t<EapMethod>\r\n\
         \t\t<eapCommon:Type>25</eapCommon:Type>\r\n\
         \t\t<eapCommon:AuthorId>0</eapCommon:AuthorId>\r\n\
         \t</EapMethod>\r\n\
         \t<Credentials xmlns:eapUser=\"http://www.microsoft.com/provisioning/EapUserPropertiesV1\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xmlns:baseEap=\"http://www.microsoft.com/provisioning/BaseEapUserPropertiesV1\" \
         xmlns:MsPeap=\"http://www.microsoft.com/provisioning/MsPeapUserPropertiesV1\" \
         xmlns:MsChapV2=\"http://www.microsoft.com/provisioning/MsChapV2UserPropertiesV1\">\r\n\
         \t\t<baseEap:Eap>\r\n\
         \t\t\t<baseEap:Type>25</baseEap:Type>\r\n\
         \t\t\t<MsPeap:EapType>\r\n\
         \t\t\t\t<MsPeap:RoutingIdentity>{esc_user}</MsPeap:RoutingIdentity>\r\n\
         \t\t\t\t<baseEap:Eap>\r\n\
         \t\t\t\t\t<baseEap:Type>26</baseEap:Type>\r\n\
         \t\t\t\t\t<MsChapV2:EapType>\r\n\
         \t\t\t\t\t\t<MsChapV2:Username>{esc_user}</MsChapV2:Username>\r\n\
         \t\t\t\t\t\t<MsChapV2:Password>{esc_pass}</MsChapV2:Password>\r\n\
         \t\t\t\t\t\t<MsChapV2:LogonDomain>{esc_dom}</MsChapV2:LogonDomain>\r\n\
         \t\t\t\t\t</MsChapV2:EapType>\r\n\
         \t\t\t\t</baseEap:Eap>\r\n\
         \t\t\t</MsPeap:EapType>\r\n\
         \t\t</baseEap:Eap>\r\n\
         \t</Credentials>\r\n\
         </EapHostUserCredentials>\r\n"
    )
}

unsafe fn set_profile_with_fallback(
    api: &WlanApi,
    client: HANDLE,
    iface_guid: &GUID,
    xml: &str,
) -> u32 {
    let Some(set_fn) = api.set_profile else {
        return 127; // ERROR_PROC_NOT_FOUND
    };
    let xml_wide = to_wide(xml);
    let mut reason = 0u32;
    let mut rc = set_fn(
        client,
        iface_guid,
        0,
        PCWSTR(xml_wide.as_ptr()),
        PCWSTR::null(),
        1,
        std::ptr::null_mut(),
        &mut reason,
    );
    if rc == 5 {
        // Non-elevated token: retry as per-user WLAN profile.
        rc = set_fn(
            client,
            iface_guid,
            WLAN_PROFILE_USER,
            PCWSTR(xml_wide.as_ptr()),
            PCWSTR::null(),
            1,
            std::ptr::null_mut(),
            &mut reason,
        );
    }
    rc
}

unsafe fn connect_profile_name(
    api: &WlanApi,
    client: HANDLE,
    iface_guid: &GUID,
    prof_name: &str,
) -> u32 {
    let wide = to_wide(prof_name);
    let mut params = WlanConnectionParameters {
        wlan_connection_mode: 0,
        str_profile: PCWSTR(wide.as_ptr()),
        dot11_ssid: std::ptr::null(),
        desired_bssid_list: std::ptr::null(),
        dot11_bss_type: 1, // infrastructure
        flags: 0,
    };
    let rc = (api.connect)(client, iface_guid, &params, std::ptr::null_mut());
    if rc != 0 {
        params.dot11_bss_type = 3; // any
        return (api.connect)(client, iface_guid, &params, std::ptr::null_mut());
    }
    rc
}

pub fn connect_ssid(ssid: &str) -> bool {
    matches!(
        connect_ssid_with_password(ssid, None, true),
        WifiConnectOutcome::Initiated { .. }
    )
}

pub fn connect_ssid_with_password(
    ssid: &str,
    password: Option<&str>,
    auto_connect: bool,
) -> WifiConnectOutcome {
    let Some(api) = wlan_api() else {
        return WifiConnectOutcome::Failed(WifiConnectError::SystemError(126));
    };
    unsafe {
        let mut ver = 0u32;
        let mut client = HANDLE::default();
        let open_rc = (api.open)(2, std::ptr::null_mut(), &mut ver, &mut client);
        if open_rc != 0 {
            return WifiConnectOutcome::Failed(WifiConnectError::SystemError(open_rc));
        }

        let mut outcome = WifiConnectOutcome::Failed(WifiConnectError::SystemError(1168));
        let mut if_list: *mut WlanInterfaceInfoList = std::ptr::null_mut();
        let enum_rc = (api.enum_if)(client, std::ptr::null_mut(), &mut if_list);
        if enum_rc == 0 && !if_list.is_null() {
            let count = (*if_list).number_of_items as usize;
            if count > 0 {
                let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
                let first = pick_primary_interface(infos);
                let saved: Vec<String> = read_saved_profiles(api, client, &first.interface_guid, false)
                    .into_iter()
                    .map(|(n, _)| n)
                    .collect();

                let mut matched_profile: Option<String> = None;
                let mut raw_ssid: Option<Dot11Ssid> = None;
                let mut secured = false;
                let mut auth_algo = 0u32;
                let mut cipher_algo = 0u32;

                struct WlanMemGuard {
                    free_mem: FnWlanFreeMemory,
                    ptr: *mut c_void,
                }
                impl Drop for WlanMemGuard {
                    fn drop(&mut self) {
                        if !self.ptr.is_null() {
                            unsafe { (self.free_mem)(self.ptr) };
                        }
                    }
                }
                let mut net_list: *mut WlanAvailableNetworkList = std::ptr::null_mut();
                let mut net_rc =
                    (api.avail_nets)(client, &first.interface_guid, 2, std::ptr::null_mut(), &mut net_list);
                let mut net_guard = WlanMemGuard {
                    free_mem: api.free_mem,
                    ptr: net_list.cast(),
                };
                if net_rc != 0 || net_list.is_null() {
                    drop(net_guard);
                    net_list = std::ptr::null_mut();
                    net_rc = (api.avail_nets)(
                        client,
                        &first.interface_guid,
                        0,
                        std::ptr::null_mut(),
                        &mut net_list,
                    );
                    net_guard = WlanMemGuard {
                        free_mem: api.free_mem,
                        ptr: net_list.cast(),
                    };
                }
                if net_rc == 0 && !net_list.is_null() {
                    let ncount = (*net_list).number_of_items as usize;
                    let nets = std::slice::from_raw_parts((*net_list).network.as_ptr(), ncount);
                    for n in nets {
                        let slen = (n.dot11_ssid.ssid_length as usize).min(32);
                        let net_ssid = String::from_utf8_lossy(&n.dot11_ssid.ssid[..slen]);
                        let plen = n
                            .profile_name
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(n.profile_name.len());
                        let prof = String::from_utf16_lossy(&n.profile_name[..plen]);
                        if net_ssid == ssid || (!prof.is_empty() && prof == ssid) {
                            if matched_profile.is_none() && !prof.is_empty() {
                                matched_profile = Some(prof);
                            }
                            if raw_ssid.is_none() {
                                raw_ssid = Some(Dot11Ssid {
                                    ssid_length: n.dot11_ssid.ssid_length,
                                    ssid: n.dot11_ssid.ssid,
                                });
                            }
                            secured |= n.security_enabled != 0;
                            if auth_algo == 0 {
                                auth_algo = n.dot11_default_auth_algorithm;
                            }
                            if cipher_algo == 0 {
                                cipher_algo = n.dot11_default_cipher_algorithm;
                            }
                        }
                    }
                }
                drop(net_guard);

                if matched_profile.is_none() {
                    matched_profile = saved
                        .iter()
                        .find(|p| p.as_str() == ssid)
                        .or_else(|| saved.iter().find(|p| p.eq_ignore_ascii_case(ssid)))
                        .cloned();
                }

                if let Some(prof_name) = matched_profile.filter(|_| password.is_none()) {
                    let rc = connect_profile_name(api, client, &first.interface_guid, &prof_name);
                    outcome = if rc == 0 {
                        WifiConnectOutcome::Initiated {
                            created_profile: None,
                        }
                    } else {
                        WifiConnectOutcome::Failed(WifiConnectError::SystemError(rc))
                    };
                } else if password.is_none() && (!secured || auth_algo == AUTH_OWE) {
                    let eff_auth = if auth_algo == AUTH_OWE { AUTH_OWE } else { AUTH_OPEN };
                    let mut rc = 1168u32;
                    let mut created = None;
                    let xml = build_wlan_profile_xml_ex(ssid, eff_auth, cipher_algo, None, auto_connect, false);
                    let set_rc = set_profile_with_fallback(api, client, &first.interface_guid, &xml);
                    if set_rc == 0 {
                        rc = connect_profile_name(api, client, &first.interface_guid, ssid);
                        if rc == 0 {
                            created = Some(ssid.to_string());
                        }
                    }
                    if rc != 0 && auth_algo != AUTH_OWE {
                        if let Some(dot11) = raw_ssid.as_ref() {
                            let params = WlanConnectionParameters {
                                wlan_connection_mode: 3, // wlan_connection_mode_discovery_unsecure
                                str_profile: PCWSTR::null(),
                                dot11_ssid: dot11,
                                desired_bssid_list: std::ptr::null(),
                                dot11_bss_type: 1,
                                flags: 0,
                            };
                            rc = (api.connect)(client, &first.interface_guid, &params, std::ptr::null_mut());
                        }
                    }
                    if rc == 0 {
                        outcome = WifiConnectOutcome::Initiated {
                            created_profile: created,
                        };
                    } else {
                        outcome = WifiConnectOutcome::Failed(WifiConnectError::SystemError(
                            if rc != 1168 { rc } else { set_rc },
                        ));
                    }
                } else if is_enterprise_auth(auth_algo) {
                    outcome = WifiConnectOutcome::NeedsEnterpriseSettings;
                } else if let Some(pass) = password {
                    if !validate_wifi_passphrase(auth_algo, cipher_algo, pass) {
                        outcome =
                            WifiConnectOutcome::Failed(WifiConnectError::InvalidPasswordLength);
                    } else {
                        let xml = build_wlan_profile_xml(
                            ssid,
                            auth_algo,
                            cipher_algo,
                            Some(pass),
                            auto_connect,
                        );
                        let mut set_rc =
                            set_profile_with_fallback(api, client, &first.interface_guid, &xml);
                        if set_rc != 0 && auth_algo == 9 {
                            // Some drivers/OS builds reject WPA3SAE transition XML via WlanSetProfile -> retry WPA2PSK.
                            let fallback_xml = build_wlan_profile_xml(
                                ssid,
                                7,
                                4,
                                Some(pass),
                                auto_connect,
                            );
                            set_rc = set_profile_with_fallback(
                                api,
                                client,
                                &first.interface_guid,
                                &fallback_xml,
                            );
                        }
                        if set_rc == 0 {
                            let c_rc =
                                connect_profile_name(api, client, &first.interface_guid, ssid);
                            if c_rc == 0 {
                                outcome = WifiConnectOutcome::Initiated {
                                    created_profile: Some(ssid.to_string()),
                                };
                            } else {
                                if let Some(del_fn) = api.delete_profile {
                                    let pw = to_wide(ssid);
                                    let _ = del_fn(
                                        client,
                                        &first.interface_guid,
                                        PCWSTR(pw.as_ptr()),
                                        std::ptr::null_mut(),
                                    );
                                }
                                outcome =
                                    WifiConnectOutcome::Failed(WifiConnectError::SystemError(c_rc));
                            }
                        } else {
                            outcome =
                                WifiConnectOutcome::Failed(WifiConnectError::SystemError(set_rc));
                        }
                    }
                } else {
                    outcome = WifiConnectOutcome::NeedsPassword;
                }
            }
            (api.free_mem)(if_list as *mut _);
        } else {
            outcome = WifiConnectOutcome::Failed(WifiConnectError::SystemError(enum_rc));
        }
        let _ = (api.close)(client, std::ptr::null_mut());
        outcome
    }
}

pub fn connect_hidden_network(
    ssid: &str,
    security: WifiHiddenSecurity,
    password: Option<&str>,
    auto_connect: bool,
) -> WifiConnectOutcome {
    let trimmed = ssid.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return WifiConnectOutcome::Failed(WifiConnectError::InvalidSsid);
    }
    let auth_algo = match security {
        WifiHiddenSecurity::Open => AUTH_OPEN,
        WifiHiddenSecurity::Wpa2Psk => AUTH_RSNA_PSK,
        WifiHiddenSecurity::Wpa3Sae => AUTH_WPA3_SAE,
    };
    let eff_pass = if security == WifiHiddenSecurity::Open {
        None
    } else {
        let Some(p) = password.filter(|p| !p.is_empty()) else {
            return WifiConnectOutcome::Failed(WifiConnectError::PasswordRequired);
        };
        if !validate_wifi_passphrase(auth_algo, 4, p) {
            return WifiConnectOutcome::Failed(WifiConnectError::InvalidPasswordLength);
        }
        Some(p)
    };
    let Some(api) = wlan_api() else {
        return WifiConnectOutcome::Failed(WifiConnectError::SystemError(126));
    };
    unsafe {
        let mut ver = 0u32;
        let mut client = HANDLE::default();
        let open_rc = (api.open)(2, std::ptr::null_mut(), &mut ver, &mut client);
        if open_rc != 0 {
            return WifiConnectOutcome::Failed(WifiConnectError::SystemError(open_rc));
        }
        let mut outcome = WifiConnectOutcome::Failed(WifiConnectError::SystemError(1168));
        let mut if_list: *mut WlanInterfaceInfoList = std::ptr::null_mut();
        let enum_rc = (api.enum_if)(client, std::ptr::null_mut(), &mut if_list);
        if enum_rc == 0 && !if_list.is_null() {
            let count = (*if_list).number_of_items as usize;
            if count > 0 {
                let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
                let first = pick_primary_interface(infos);
                let xml = build_wlan_profile_xml_ex(
                    trimmed,
                    auth_algo,
                    if security == WifiHiddenSecurity::Open { 1 } else { 4 },
                    eff_pass,
                    auto_connect,
                    true,
                );
                let mut set_rc = set_profile_with_fallback(api, client, &first.interface_guid, &xml);
                if set_rc != 0 && security == WifiHiddenSecurity::Wpa3Sae {
                    let fb = build_wlan_profile_xml_ex(
                        trimmed,
                        AUTH_RSNA_PSK,
                        4,
                        eff_pass,
                        auto_connect,
                        true,
                    );
                    set_rc = set_profile_with_fallback(api, client, &first.interface_guid, &fb);
                }
                if set_rc == 0 {
                    let c_rc = connect_profile_name(api, client, &first.interface_guid, trimmed);
                    if c_rc == 0 {
                        outcome = WifiConnectOutcome::Initiated {
                            created_profile: Some(trimmed.to_string()),
                        };
                    } else {
                        if let Some(del_fn) = api.delete_profile {
                            let pw = to_wide(trimmed);
                            let _ = del_fn(client, &first.interface_guid, PCWSTR(pw.as_ptr()), std::ptr::null_mut());
                        }
                        outcome = WifiConnectOutcome::Failed(WifiConnectError::SystemError(c_rc));
                    }
                } else {
                    outcome = WifiConnectOutcome::Failed(WifiConnectError::SystemError(set_rc));
                }
            }
            (api.free_mem)(if_list as *mut _);
        } else {
            outcome = WifiConnectOutcome::Failed(WifiConnectError::SystemError(enum_rc));
        }
        let _ = (api.close)(client, std::ptr::null_mut());
        outcome
    }
}

pub fn connect_enterprise_peap(
    ssid: &str,
    auth_algo: u32,
    username: &str,
    password: &str,
    auto_connect: bool,
) -> WifiConnectOutcome {
    if username.trim().is_empty() || password.is_empty() {
        return WifiConnectOutcome::Failed(WifiConnectError::CredentialsRequired);
    }
    let Some(api) = wlan_api() else {
        return WifiConnectOutcome::Failed(WifiConnectError::SystemError(126));
    };
    let Some(set_eap) = api.set_eap_user_data else {
        return WifiConnectOutcome::NeedsEnterpriseSettings;
    };
    unsafe {
        let mut ver = 0u32;
        let mut client = HANDLE::default();
        let open_rc = (api.open)(2, std::ptr::null_mut(), &mut ver, &mut client);
        if open_rc != 0 {
            return WifiConnectOutcome::Failed(WifiConnectError::SystemError(open_rc));
        }
        let mut outcome = WifiConnectOutcome::Failed(WifiConnectError::SystemError(1168));
        let mut if_list: *mut WlanInterfaceInfoList = std::ptr::null_mut();
        let enum_rc = (api.enum_if)(client, std::ptr::null_mut(), &mut if_list);
        if enum_rc == 0 && !if_list.is_null() {
            let count = (*if_list).number_of_items as usize;
            if count > 0 {
                let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
                let first = pick_primary_interface(infos);
                let prof_xml = build_enterprise_peap_profile_xml(ssid, auth_algo, auto_connect);
                let set_rc = set_profile_with_fallback(api, client, &first.interface_guid, &prof_xml);
                if set_rc == 0 {
                    let user_xml = build_peap_user_data_xml(username.trim(), password);
                    let prof_w = to_wide(ssid);
                    let user_w = to_wide(&user_xml);
                    let eap_rc = set_eap(
                        client,
                        &first.interface_guid,
                        PCWSTR(prof_w.as_ptr()),
                        0, // current user
                        PCWSTR(user_w.as_ptr()),
                        std::ptr::null_mut(),
                    );
                    if eap_rc == 0 {
                        let c_rc = connect_profile_name(api, client, &first.interface_guid, ssid);
                        if c_rc == 0 {
                            outcome = WifiConnectOutcome::Initiated {
                                created_profile: Some(ssid.to_string()),
                            };
                        } else {
                            if let Some(del_fn) = api.delete_profile {
                                let _ = del_fn(client, &first.interface_guid, PCWSTR(prof_w.as_ptr()), std::ptr::null_mut());
                            }
                            outcome = WifiConnectOutcome::Failed(WifiConnectError::SystemError(c_rc));
                        }
                    } else {
                        if let Some(del_fn) = api.delete_profile {
                            let _ = del_fn(client, &first.interface_guid, PCWSTR(prof_w.as_ptr()), std::ptr::null_mut());
                        }
                        outcome = WifiConnectOutcome::Failed(WifiConnectError::SystemError(eap_rc));
                    }
                } else {
                    outcome = WifiConnectOutcome::Failed(WifiConnectError::SystemError(set_rc));
                }
            }
            (api.free_mem)(if_list as *mut _);
        } else {
            outcome = WifiConnectOutcome::Failed(WifiConnectError::SystemError(enum_rc));
        }
        let _ = (api.close)(client, std::ptr::null_mut());
        outcome
    }
}

pub fn set_profile_auto_connect(profile_name: &str, auto_connect: bool) -> Result<(), u32> {
    let Some(api) = wlan_api() else {
        return Err(126);
    };
    let Some(set_fn) = api.set_profile else {
        return Err(127);
    };
    unsafe {
        let mut ver = 0u32;
        let mut client = HANDLE::default();
        let open_rc = (api.open)(2, std::ptr::null_mut(), &mut ver, &mut client);
        if open_rc != 0 {
            return Err(open_rc);
        }
        let mut result = Err(1168);
        let mut if_list: *mut WlanInterfaceInfoList = std::ptr::null_mut();
        if (api.enum_if)(client, std::ptr::null_mut(), &mut if_list) == 0 && !if_list.is_null() {
            let count = (*if_list).number_of_items as usize;
            if count > 0 {
                let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
                let first = pick_primary_interface(infos);
                if let Some((xml, flags)) =
                    read_profile_xml(api, client, &first.interface_guid, profile_name)
                {
                    let patched = patch_profile_auto_connect(&xml, auto_connect);
                    let xml_wide = to_wide(&patched);
                    let mut reason = 0u32;
                    let scope_flag = flags & WLAN_PROFILE_USER;
                    let mut rc = set_fn(
                        client,
                        &first.interface_guid,
                        scope_flag,
                        PCWSTR(xml_wide.as_ptr()),
                        PCWSTR::null(),
                        1,
                        std::ptr::null_mut(),
                        &mut reason,
                    );
                    if rc == 5 && scope_flag == 0 {
                        rc = set_fn(
                            client,
                            &first.interface_guid,
                            WLAN_PROFILE_USER,
                            PCWSTR(xml_wide.as_ptr()),
                            PCWSTR::null(),
                            1,
                            std::ptr::null_mut(),
                            &mut reason,
                        );
                    }
                    result = if rc == 0 { Ok(()) } else { Err(rc) };
                }
            }
            (api.free_mem)(if_list as *mut _);
        }
        let _ = (api.close)(client, std::ptr::null_mut());
        result
    }
}

pub fn forget_profile(profile_name: &str) -> bool {
    let Some(api) = wlan_api() else {
        return false;
    };
    let Some(del_fn) = api.delete_profile else {
        return false;
    };
    unsafe {
        let mut ver = 0u32;
        let mut client = HANDLE::default();
        if (api.open)(2, std::ptr::null_mut(), &mut ver, &mut client) != 0 {
            return false;
        }
        let mut deleted = false;
        let mut if_list: *mut WlanInterfaceInfoList = std::ptr::null_mut();
        if (api.enum_if)(client, std::ptr::null_mut(), &mut if_list) == 0 && !if_list.is_null() {
            let count = (*if_list).number_of_items as usize;
            if count > 0 {
                let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
                let first = pick_primary_interface(infos);
                if let Some((cur_ssid, _)) =
                    query_current_connection(api, client, &first.interface_guid)
                {
                    if cur_ssid == profile_name {
                        let _ = (api.disconnect)(client, &first.interface_guid, std::ptr::null_mut());
                    }
                }
                let wide = to_wide(profile_name);
                deleted = del_fn(
                    client,
                    &first.interface_guid,
                    PCWSTR(wide.as_ptr()),
                    std::ptr::null_mut(),
                ) == 0;
            }
            (api.free_mem)(if_list as *mut _);
        }
        let _ = (api.close)(client, std::ptr::null_mut());
        deleted
    }
}

pub fn delete_profile(profile_name: &str) {
    let Some(api) = wlan_api() else {
        return;
    };
    let Some(del_fn) = api.delete_profile else {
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
                let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
                let first = pick_primary_interface(infos);
                let wide = to_wide(profile_name);
                let _ = del_fn(
                    client,
                    &first.interface_guid,
                    PCWSTR(wide.as_ptr()),
                    std::ptr::null_mut(),
                );
            }
            (api.free_mem)(if_list as *mut _);
        }
        let _ = (api.close)(client, std::ptr::null_mut());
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
                let infos = std::slice::from_raw_parts((*if_list).interface_info.as_ptr(), count);
                let first = pick_primary_interface(infos);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_connection_layout_and_status() {
        assert_eq!(std::mem::size_of::<WlanConnectionAttributes>(), 604);
        // All fields are integers or integer arrays, so zero is valid throughout.
        let mut attrs: WlanConnectionAttributes = unsafe { std::mem::zeroed() };
        attrs.is_state = 1;
        attrs.wlan_association_attributes.dot11_ssid.ssid_length = 4;
        attrs.wlan_association_attributes.dot11_ssid.ssid[..4].copy_from_slice(b"Home");
        attrs.wlan_association_attributes.wlan_signal_quality = 73;
        assert_eq!(extract_current_connection(&attrs), ("Home".to_owned(), 73));

        attrs.wlan_association_attributes.dot11_ssid.ssid_length = 64;
        assert_eq!(extract_current_connection(&attrs).0.len(), 32);
        attrs.is_state = 4;
        assert_eq!(extract_current_connection(&attrs), (String::new(), 0));
    }

    #[test]
    fn wlan_profile_xml_encodes_wpa2_wpa3_open_and_escapes_special_chars() {
        let xml_wpa3 = build_wlan_profile_xml("Free&AP<1>", 9, 4, Some("p@ss&<key>"), true);
        assert!(xml_wpa3.contains("<name>Free&amp;AP&lt;1&gt;</name>"));
        assert!(xml_wpa3.contains("<hex>467265652641503C313E</hex>"));
        assert!(xml_wpa3.contains("<authentication>WPA3SAE</authentication>"));
        assert!(xml_wpa3.contains("transitionMode"));
        assert!(xml_wpa3.contains("<keyMaterial>p@ss&amp;&lt;key&gt;</keyMaterial>"));
        assert!(xml_wpa3.contains("<connectionMode>auto</connectionMode>"));

        let xml_wpa2 = build_wlan_profile_xml("Office", 7, 4, Some("12345678"), false);
        assert!(xml_wpa2.contains("<authentication>WPA2PSK</authentication>"));
        assert!(xml_wpa2.contains("<connectionMode>manual</connectionMode>"));

        let xml_open = build_wlan_profile_xml("GuestWifi", 1, 1, None, false);
        assert!(xml_open.contains("<authentication>open</authentication>"));
        assert!(!xml_open.contains("<sharedKey>"));
    }

    #[test]
    fn validate_wifi_passphrase_checks_wpa_and_wep_bounds() {
        assert!(!validate_wifi_passphrase(7, 4, "short"));
        assert!(validate_wifi_passphrase(7, 4, "12345678"));
        assert!(validate_wifi_passphrase(9, 4, &"a".repeat(63)));
        assert!(!validate_wifi_passphrase(9, 4, &"z".repeat(64)));
        assert!(validate_wifi_passphrase(7, 4, &"A".repeat(64)));

        assert!(validate_wifi_passphrase(2, 1, "12345"));
        assert!(validate_wifi_passphrase(2, 1, "0123456789"));
        assert!(!validate_wifi_passphrase(2, 1, "123"));
        assert!(validate_wifi_passphrase(AUTH_OPEN, 5, "12345"));
    }

    #[test]
    fn profile_auto_connect_parse_and_patch_preserves_security_block() {
        let base = build_wlan_profile_xml("Office", AUTH_RSNA_PSK, 4, Some("secret123"), true);
        assert!(parse_profile_auto_connect(&base));
        let manual = patch_profile_auto_connect(&base, false);
        assert!(!parse_profile_auto_connect(&manual));
        assert!(manual.contains("<keyMaterial>secret123</keyMaterial>"));
        let back_auto = patch_profile_auto_connect(&manual, true);
        assert!(parse_profile_auto_connect(&back_auto));
    }

    #[test]
    fn hidden_owe_and_enterprise_xml_and_auth_detection_work() {
        let hidden = build_wlan_profile_xml_ex("HiddenNet", AUTH_RSNA_PSK, 4, Some("12345678"), true, true);
        assert!(hidden.contains("<nonBroadcast>true</nonBroadcast>"));

        let owe = build_wlan_profile_xml_ex("CafeOWE", AUTH_OWE, 4, None, false, false);
        assert!(owe.contains("<authentication>OWE</authentication>"));
        assert!(owe.contains("<encryption>AES</encryption>"));

        let ent_xml = build_enterprise_peap_profile_xml("CampusWiFi", AUTH_WPA3_ENT, true);
        assert!(ent_xml.contains("<authentication>WPA3ENT</authentication>"));
        assert!(ent_xml.contains("<useOneX>true</useOneX>"));

        let user_xml = build_peap_user_data_xml("CORP\\alice", "p@ss&word");
        assert!(user_xml.contains("<MsChapV2:Username>alice</MsChapV2:Username>"));
        assert!(user_xml.contains("<MsChapV2:LogonDomain>CORP</MsChapV2:LogonDomain>"));
        assert!(user_xml.contains("<MsChapV2:Password>p@ss&amp;word</MsChapV2:Password>"));

        let wpa3_ent = WifiNetworkInfo {
            ssid: "Corp".into(),
            signal: 80,
            secured: true,
            connected: false,
            is_saved: false,
            auto_connect: true,
            profile_name: String::new(),
            auth_algo: AUTH_WPA3_ENT,
            cipher_algo: 4,
        };
        assert!(wpa3_ent.is_enterprise());
        assert!(!wpa3_ent.needs_password());
    }
}
