use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock};

use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::Properties::DEVPROPKEY;
use windows::Win32::Foundation::{CloseHandle, BOOL, GENERIC_READ, GENERIC_WRITE, HANDLE, HMODULE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_OVERLAPPED,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};

use super::{
    BluetoothDeviceInfo, PeripheralBatteryInfo, PeripheralKind, PeripheralTransport, SystemState,
};
use crate::native::to_wide;

const VID_LOGITECH: u16 = 0x046D;
const VID_SONY: u16 = 0x054C;

const HIDPP_USAGE_PAGE_VENDOR: u16 = 0xFF00;
const HIDPP_SW_ID: u8 = 0x0B;
const HIDPP_SHORT_REPORT: u8 = 0x10;
const HIDPP_LONG_REPORT: u8 = 0x11;

// Logitech HID++ 2.0 feature IDs
const HIDPP_FEAT_ROOT: u8 = 0x00;
const HIDPP_FEAT_DEVICE_NAME: u16 = 0x0005;
const HIDPP_FEAT_BATTERY_STATUS: u16 = 0x1000;
const HIDPP_FEAT_UNIFIED_BATTERY: u16 = 0x1004;

// DevNode property keys (Bluetooth / BLE HID battery & naming)
const DEVPKEY_BT_BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
const DEVPKEY_BT_ADDR: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a),
    pid: 1,
};
const DEVPKEY_CONTAINER_ID: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c),
    pid: 2,
};
const DEVPKEY_FRIENDLY_NAME: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};
const DEVPKEY_DEVICE_NAME: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xb725f130_47ef_101a_a5f1_02608c9eebac),
    pid: 10,
};

const CM_GETIDLIST_FILTER_ENUMERATOR: u32 = 0x0000_0001;
const CM_GETIDLIST_FILTER_PRESENT: u32 = 0x0000_0100;

type FnCmGetDeviceIdListSize = unsafe extern "system" fn(*mut u32, PCWSTR, u32) -> u32;
type FnCmGetDeviceIdList = unsafe extern "system" fn(PCWSTR, *mut u16, u32, u32) -> u32;
type FnCmLocateDevNode = unsafe extern "system" fn(*mut u32, PCWSTR, u32) -> u32;
type FnCmGetDevNodeProperty =
    unsafe extern "system" fn(u32, *const DEVPROPKEY, *mut u32, *mut u8, *mut u32, u32) -> u32;

struct CfgMgrApi {
    get_list_size: FnCmGetDeviceIdListSize,
    get_list: FnCmGetDeviceIdList,
    locate: FnCmLocateDevNode,
    get_prop: FnCmGetDevNodeProperty,
}

fn cfgmgr_api() -> Option<&'static CfgMgrApi> {
    static API: OnceLock<Option<CfgMgrApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let hmod: HMODULE = LoadLibraryExW(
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

#[repr(C)]
#[derive(Default)]
struct XInputGamepad {
    buttons: u16,
    left_trigger: u8,
    right_trigger: u8,
    thumb_lx: i16,
    thumb_ly: i16,
    thumb_rx: i16,
    thumb_ry: i16,
}

#[repr(C)]
#[derive(Default)]
struct XInputState {
    packet_number: u32,
    gamepad: XInputGamepad,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct XInputBatteryInfo {
    battery_type: u8,
    battery_level: u8,
}

type FnXInputGetState = unsafe extern "system" fn(u32, *mut XInputState) -> u32;
type FnXInputGetBatteryInformation =
    unsafe extern "system" fn(u32, u8, *mut XInputBatteryInfo) -> u32;

struct XInputApi {
    get_state: FnXInputGetState,
    get_battery: FnXInputGetBatteryInformation,
}

fn xinput_api() -> Option<&'static XInputApi> {
    static API: OnceLock<Option<XInputApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let hmod = LoadLibraryExW(
            windows::core::w!("xinput1_4.dll"),
            None,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .ok()
        .or_else(|| {
            LoadLibraryExW(
                windows::core::w!("xinput9_1_0.dll"),
                None,
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
            .ok()
        })?;
        macro_rules! load {
            ($sym:expr, $ty:ty) => {{
                let p = GetProcAddress(hmod, windows::core::PCSTR(concat!($sym, "\0").as_ptr()));
                p.map(|f| std::mem::transmute::<_, $ty>(f))
            }};
        }
        Some(XInputApi {
            get_state: load!("XInputGetState", FnXInputGetState)?,
            get_battery: load!("XInputGetBatteryInformation", FnXInputGetBatteryInformation)?,
        })
    })
    .as_ref()
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SpDeviceInterfaceData {
    cb_size: u32,
    interface_class_guid: GUID,
    flags: u32,
    reserved: usize,
}

#[repr(C)]
struct HiddAttributes {
    size: u32,
    vendor_id: u16,
    product_id: u16,
    version_number: u16,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct HidpCaps {
    usage: u16,
    usage_page: u16,
    input_report_byte_length: u16,
    output_report_byte_length: u16,
    feature_report_byte_length: u16,
    reserved: [u16; 17],
    number_link_collection_nodes: u16,
    number_input_button_caps: u16,
    number_input_value_caps: u16,
    number_input_data_indices: u16,
    number_output_button_caps: u16,
    number_output_value_caps: u16,
    number_output_data_indices: u16,
    number_feature_button_caps: u16,
    number_feature_value_caps: u16,
    number_feature_data_indices: u16,
}

const DIGCF_PRESENT: u32 = 0x0000_0002;
const DIGCF_DEVICEINTERFACE: u32 = 0x0000_0010;
const INVALID_HANDLE_VAL: isize = -1;

type FnSetupDiGetClassDevsW =
    unsafe extern "system" fn(*const GUID, PCWSTR, *mut c_void, u32) -> isize;
type FnSetupDiEnumDeviceInterfaces =
    unsafe extern "system" fn(isize, *const c_void, *const GUID, u32, *mut SpDeviceInterfaceData) -> BOOL;
type FnSetupDiGetDeviceInterfaceDetailW = unsafe extern "system" fn(
    isize,
    *const SpDeviceInterfaceData,
    *mut u8,
    u32,
    *mut u32,
    *mut c_void,
) -> BOOL;
type FnSetupDiDestroyDeviceInfoList = unsafe extern "system" fn(isize) -> BOOL;

type FnHidDGetHidGuid = unsafe extern "system" fn(*mut GUID);
type FnHidDGetAttributes = unsafe extern "system" fn(HANDLE, *mut HiddAttributes) -> BOOL;
type FnHidDGetPreparsedData = unsafe extern "system" fn(HANDLE, *mut isize) -> BOOL;
type FnHidDFreePreparsedData = unsafe extern "system" fn(isize) -> BOOL;
type FnHidDGetProductString = unsafe extern "system" fn(HANDLE, *mut c_void, u32) -> BOOL;
type FnHidPGetCaps = unsafe extern "system" fn(isize, *mut HidpCaps) -> i32;

struct HidSetupApi {
    setup_get_class_devs: FnSetupDiGetClassDevsW,
    setup_enum_interfaces: FnSetupDiEnumDeviceInterfaces,
    setup_get_detail: FnSetupDiGetDeviceInterfaceDetailW,
    setup_destroy_list: FnSetupDiDestroyDeviceInfoList,
    hid_get_guid: FnHidDGetHidGuid,
    hid_get_attrs: FnHidDGetAttributes,
    hid_get_preparsed: FnHidDGetPreparsedData,
    hid_free_preparsed: FnHidDFreePreparsedData,
    hid_get_product_str: Option<FnHidDGetProductString>,
    hidp_get_caps: FnHidPGetCaps,
}

fn hid_setup_api() -> Option<&'static HidSetupApi> {
    static API: OnceLock<Option<HidSetupApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let setup = LoadLibraryExW(
            windows::core::w!("setupapi.dll"),
            None,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .ok()?;
        let hid = LoadLibraryExW(
            windows::core::w!("hid.dll"),
            None,
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .ok()?;
        macro_rules! load {
            ($m:expr, $sym:expr, $ty:ty) => {{
                let p = GetProcAddress($m, windows::core::PCSTR(concat!($sym, "\0").as_ptr()));
                p.map(|f| std::mem::transmute::<_, $ty>(f))
            }};
        }
        Some(HidSetupApi {
            setup_get_class_devs: load!(setup, "SetupDiGetClassDevsW", FnSetupDiGetClassDevsW)?,
            setup_enum_interfaces: load!(
                setup,
                "SetupDiEnumDeviceInterfaces",
                FnSetupDiEnumDeviceInterfaces
            )?,
            setup_get_detail: load!(
                setup,
                "SetupDiGetDeviceInterfaceDetailW",
                FnSetupDiGetDeviceInterfaceDetailW
            )?,
            setup_destroy_list: load!(
                setup,
                "SetupDiDestroyDeviceInfoList",
                FnSetupDiDestroyDeviceInfoList
            )?,
            hid_get_guid: load!(hid, "HidD_GetHidGuid", FnHidDGetHidGuid)?,
            hid_get_attrs: load!(hid, "HidD_GetAttributes", FnHidDGetAttributes)?,
            hid_get_preparsed: load!(hid, "HidD_GetPreparsedData", FnHidDGetPreparsedData)?,
            hid_free_preparsed: load!(hid, "HidD_FreePreparsedData", FnHidDFreePreparsedData)?,
            hid_get_product_str: load!(hid, "HidD_GetProductString", FnHidDGetProductString),
            hidp_get_caps: load!(hid, "HidP_GetCaps", FnHidPGetCaps)?,
        })
    })
    .as_ref()
}

pub fn infer_peripheral_kind(name: &str, device_class: Option<u32>) -> PeripheralKind {
    if let Some(cod) = device_class {
        let major = (cod >> 8) & 0x1F;
        let minor = (cod >> 2) & 0x3F;
        if major == 0x04 {
            return PeripheralKind::Headset;
        }
        if major == 0x05 {
            // Bluetooth Peripheral CoD major=0x05 minor bits: keyboard(0x10), pointing/mouse(0x20), gamepad(0x02/0x01)
            if (minor & 0x20) != 0 {
                return PeripheralKind::Mouse;
            }
            if (minor & 0x10) != 0 {
                return PeripheralKind::Keyboard;
            }
            if (minor & 0x03) != 0 {
                return PeripheralKind::Gamepad;
            }
        }
    }
    let lo = name.to_ascii_lowercase();
    if [
        "mouse", "mx master", "mx anywhere", "mx vertical", "g pro", "g305", "g502", "g703",
        "superlight", "deathadder", "viper", "basilisk", "orochi", "鼠标",
    ]
    .iter()
    .any(|kw| lo.contains(kw))
    {
        return PeripheralKind::Mouse;
    }
    if [
        "keyboard", "mx keys", "mx mechanical", "k380", "k780", "g915", "g715", "keychron",
        "hhkb", "键盘",
    ]
    .iter()
    .any(|kw| lo.contains(kw))
    {
        return PeripheralKind::Keyboard;
    }
    if [
        "headset", "headphone", "airpods", "buds", "earbud", "wh-1000", "wf-1000", "bose",
        "arctis", "barracuda", "g733", "g535", "pro x", "耳机", "耳麦",
    ]
    .iter()
    .any(|kw| lo.contains(kw))
    {
        return PeripheralKind::Headset;
    }
    if [
        "controller", "gamepad", "xbox", "dualsense", "dualshock", "手柄",
    ]
    .iter()
    .any(|kw| lo.contains(kw))
    {
        return PeripheralKind::Gamepad;
    }
    if ["pen", "stylus", "surface slim pen", "触控笔", "手写笔"]
        .iter()
        .any(|kw| lo.contains(kw))
    {
        return PeripheralKind::Pen;
    }
    PeripheralKind::Other
}

fn read_devnode_string_prop(cm: &CfgMgrApi, devnode: u32, key: &DEVPROPKEY) -> Option<String> {
    let mut ptype = 0u32;
    let mut buf = [0u16; 128];
    let mut sz = (buf.len() * 2) as u32;
    let rc = unsafe {
        (cm.get_prop)(
            devnode,
            key,
            &mut ptype,
            buf.as_mut_ptr() as *mut u8,
            &mut sz,
            0,
        )
    };
    if rc != 0 || sz < 2 {
        return None;
    }
    let units = ((sz as usize) / 2).min(buf.len());
    let end = buf[..units].iter().position(|&c| c == 0).unwrap_or(units);
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn collect_bluetooth_peripherals(bt_devices: &[BluetoothDeviceInfo]) -> Vec<PeripheralBatteryInfo> {
    let mut out = Vec::new();
    let mut seen_addrs: HashSet<u64> = HashSet::new();
    let mut seen_cids: HashSet<String> = HashSet::new();

    for d in bt_devices {
        if !d.connected {
            continue;
        }
        let Some(pct) = d.battery else {
            continue;
        };
        seen_addrs.insert(d.address);
        if !d.container_id.is_empty() {
            seen_cids.insert(d.container_id.clone());
        }
        out.push(PeripheralBatteryInfo {
            id: format!("bt:{:012x}", d.address),
            name: d.name.clone(),
            kind: infer_peripheral_kind(&d.name, Some(d.device_class)),
            transport: PeripheralTransport::Bluetooth,
            battery_percent: pct.min(100),
            charging: false,
            connected: true,
        });
    }

    // Supplement BLE HID peripherals whose DevNode carries DEVPKEY_Bluetooth_Battery
    // even when Classic BluetoothFindFirstDevice did not return them.
    let Some(cm) = cfgmgr_api() else {
        return out;
    };
    let mut buf = Vec::new();
    for filter in [
        windows::core::w!("BTHLEDevice"),
        windows::core::w!("BTHLE"),
        windows::core::w!("BTHENUM"),
    ] {
        let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
        let mut size = 0u32;
        if unsafe { (cm.get_list_size)(&mut size, filter, flags) } != 0 || size == 0 {
            continue;
        }
        buf.clear();
        buf.resize(size as usize, 0u16);
        if unsafe { (cm.get_list)(filter, buf.as_mut_ptr(), size, flags) } != 0 {
            continue;
        }
        for terminated_id in buf.split_inclusive(|&u| u == 0) {
            let Some(id_slice) = terminated_id.strip_suffix(&[0]) else {
                break;
            };
            if id_slice.is_empty() {
                break;
            }
            let mut devnode = 0u32;
            if unsafe { (cm.locate)(&mut devnode, PCWSTR(terminated_id.as_ptr()), 0) } != 0 {
                continue;
            }
            let mut ptype = 0u32;
            let mut bat = 0u8;
            let mut bat_sz = 1u32;
            if unsafe {
                (cm.get_prop)(devnode, &DEVPKEY_BT_BATTERY, &mut ptype, &mut bat, &mut bat_sz, 0)
            } != 0
            {
                continue;
            }
            let cid = {
                let mut cid_guid = GUID::zeroed();
                let mut cid_sz = std::mem::size_of::<GUID>() as u32;
                if unsafe {
                    (cm.get_prop)(
                        devnode,
                        &DEVPKEY_CONTAINER_ID,
                        &mut ptype,
                        &mut cid_guid as *mut _ as *mut u8,
                        &mut cid_sz,
                        0,
                    )
                } == 0
                    && cid_guid != GUID::zeroed()
                {
                    format!("{:?}", cid_guid).to_lowercase()
                } else {
                    String::new()
                }
            };
            if !cid.is_empty() && seen_cids.contains(&cid) {
                continue;
            }
            let addr = read_devnode_string_prop(cm, devnode, &DEVPKEY_BT_ADDR)
                .and_then(|s| u64::from_str_radix(&s.replace(':', ""), 16).ok());
            if let Some(a) = addr {
                if seen_addrs.contains(&a) {
                    continue;
                }
                seen_addrs.insert(a);
            }
            if !cid.is_empty() {
                seen_cids.insert(cid.clone());
            }
            let name = read_devnode_string_prop(cm, devnode, &DEVPKEY_FRIENDLY_NAME)
                .or_else(|| read_devnode_string_prop(cm, devnode, &DEVPKEY_DEVICE_NAME))
                .unwrap_or_else(|| "Bluetooth Device".to_string());
            let id = if let Some(a) = addr {
                format!("ble:{a:012x}")
            } else if !cid.is_empty() {
                format!("ble:{cid}")
            } else {
                format!("ble:{}", name.to_ascii_lowercase())
            };
            out.push(PeripheralBatteryInfo {
                id,
                kind: infer_peripheral_kind(&name, None),
                name,
                transport: PeripheralTransport::Bluetooth,
                battery_percent: bat.min(100),
                charging: false,
                connected: true,
            });
        }
    }
    out
}

pub fn map_xinput_battery(battery_type: u8, battery_level: u8) -> Option<u8> {
    // XInput BATTERY_TYPE_ALKALINE = 2, BATTERY_TYPE_NIMH = 3 (1 is WIRED, 0 is DISCONNECTED)
    if !matches!(battery_type, 2 | 3) {
        return None;
    }
    Some(match battery_level {
        0 => 10, // BATTERY_LEVEL_EMPTY
        1 => 25, // BATTERY_LEVEL_LOW
        2 => 65, // BATTERY_LEVEL_MEDIUM
        _ => 95, // BATTERY_LEVEL_FULL
    })
}

fn collect_xinput_peripherals() -> Vec<PeripheralBatteryInfo> {
    let Some(api) = xinput_api() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for slot in 0..4u32 {
        let mut st = XInputState::default();
        if unsafe { (api.get_state)(slot, &mut st) } != 0 {
            continue;
        }
        let mut bat = XInputBatteryInfo::default();
        // BATTERY_DEVTYPE_GAMEPAD = 0
        if unsafe { (api.get_battery)(slot, 0, &mut bat) } != 0 {
            continue;
        }
        let Some(pct) = map_xinput_battery(bat.battery_type, bat.battery_level) else {
            continue;
        };
        out.push(PeripheralBatteryInfo {
            id: format!("xinput:{slot}"),
            name: format!("Xbox Controller #{}", slot + 1),
            kind: PeripheralKind::Gamepad,
            transport: PeripheralTransport::XInput,
            battery_percent: pct,
            charging: false,
            connected: true,
        });
    }
    out
}

pub fn parse_hidpp_root_reply(report: &[u8], expected_dev: u8, expected_sw_id: u8) -> Option<u8> {
    if report.len() < 7 {
        return None;
    }
    if report[0] != HIDPP_SHORT_REPORT && report[0] != HIDPP_LONG_REPORT {
        return None;
    }
    if report[1] != expected_dev || report[2] != HIDPP_FEAT_ROOT {
        return None;
    }
    if (report[3] & 0x0F) != (expected_sw_id & 0x0F) {
        return None;
    }
    let feat_idx = report[4];
    if feat_idx == 0 {
        None
    } else {
        Some(feat_idx)
    }
}

pub fn parse_hidpp_unified_battery_reply(
    report: &[u8],
    expected_dev: u8,
    feat_idx: u8,
    expected_sw_id: u8,
) -> Option<(u8, bool)> {
    if report.len() < 7 {
        return None;
    }
    if report[0] != HIDPP_SHORT_REPORT && report[0] != HIDPP_LONG_REPORT {
        return None;
    }
    if report[1] != expected_dev
        || report[2] != feat_idx
        || (report[3] & 0x0F) != (expected_sw_id & 0x0F)
    {
        return None;
    }
    let pct = report[4].min(100);
    let charging = matches!(report[6], 1..=4);
    Some((pct, charging))
}

pub fn parse_hidpp_battery_status_reply(
    report: &[u8],
    expected_dev: u8,
    feat_idx: u8,
    expected_sw_id: u8,
) -> Option<(u8, bool)> {
    if report.len() < 7 {
        return None;
    }
    if report[0] != HIDPP_SHORT_REPORT && report[0] != HIDPP_LONG_REPORT {
        return None;
    }
    if report[1] != expected_dev
        || report[2] != feat_idx
        || (report[3] & 0x0F) != (expected_sw_id & 0x0F)
    {
        return None;
    }
    let pct = report[4].min(100);
    let charging = report[5] != 0;
    Some((pct, charging))
}

pub fn parse_dualsense_battery_report(report: &[u8]) -> Option<(u8, bool)> {
    let status = match *report.first()? {
        0x01 if report.len() > 53 => report[53],
        0x31 if report.len() > 54 => report[54],
        _ => return None,
    };
    let level = status & 0x0F;
    let charge_state = (status & 0xF0) >> 4;
    let pct = match charge_state {
        2 => 100,
        _ => ((level as u16) * 10).min(100) as u8,
    };
    let charging = matches!(charge_state, 1 | 2);
    Some((pct, charging))
}

pub fn parse_dualshock4_battery_report(report: &[u8]) -> Option<(u8, bool)> {
    let b = match *report.first()? {
        0x01 if report.len() > 30 => report[30],
        0x11 | 0x31 if report.len() > 32 => report[32],
        _ => return None,
    };
    let cable = (b & 0x10) != 0;
    let level = b & 0x0F;
    let pct = if cable && level > 10 {
        100
    } else {
        ((level as u16) * 10).min(100) as u8
    };
    let charging = cable && level <= 10;
    Some((pct, charging))
}

unsafe fn overlapped_read(handle: HANDLE, ev: HANDLE, buf: &mut [u8], timeout_ms: u32) -> Option<usize> {
    let _ = ResetEvent(ev);
    let mut ov = OVERLAPPED {
        hEvent: ev,
        ..Default::default()
    };
    let mut read_bytes = 0u32;
    let res = ReadFile(handle, Some(buf), Some(&mut read_bytes), Some(&mut ov));
    if res.is_ok() {
        return Some(read_bytes as usize);
    }
    if WaitForSingleObject(ev, timeout_ms) == WAIT_OBJECT_0
        && GetOverlappedResult(handle, &ov, &mut read_bytes, false).is_ok()
    {
        return Some(read_bytes as usize);
    }
    let _ = CancelIoEx(handle, Some(&ov));
    None
}

unsafe fn overlapped_write(handle: HANDLE, ev: HANDLE, buf: &[u8], timeout_ms: u32) -> bool {
    let _ = ResetEvent(ev);
    let mut ov = OVERLAPPED {
        hEvent: ev,
        ..Default::default()
    };
    let mut written = 0u32;
    if WriteFile(handle, Some(buf), Some(&mut written), Some(&mut ov)).is_ok() {
        return true;
    }
    if WaitForSingleObject(ev, timeout_ms) == WAIT_OBJECT_0
        && GetOverlappedResult(handle, &ov, &mut written, false).is_ok()
    {
        return true;
    }
    let _ = CancelIoEx(handle, Some(&ov));
    false
}

unsafe fn hidpp_transact(
    handle: HANDLE,
    ev: HANDLE,
    dev_idx: u8,
    feat_idx: u8,
    func_hi: u8,
    params: &[u8],
    out_len: usize,
    in_len: usize,
) -> Option<Vec<u8>> {
    if out_len < 7 {
        return None;
    }
    let req_len: usize = if out_len >= 20 { 20 } else { 7 };
    let mut req = vec![0u8; out_len];
    req[0] = if req_len == 20 { HIDPP_LONG_REPORT } else { HIDPP_SHORT_REPORT };
    req[1] = dev_idx;
    req[2] = feat_idx;
    req[3] = ((func_hi & 0x0F) << 4) | (HIDPP_SW_ID & 0x0F);
    for (i, &b) in params.iter().take(req_len.saturating_sub(4)).enumerate() {
        req[4 + i] = b;
    }
    if !overlapped_write(handle, ev, &req, 45) {
        return None;
    }
    let read_cap = in_len.max(20);
    for _ in 0..4 {
        let mut resp = vec![0u8; read_cap];
        let n = overlapped_read(handle, ev, &mut resp, 45)?;
        resp.truncate(n);
        if resp.len() >= 7
            && (resp[0] == HIDPP_SHORT_REPORT || resp[0] == HIDPP_LONG_REPORT)
            && resp[1] == dev_idx
            && ((resp[2] == feat_idx && (resp[3] & 0x0F) == HIDPP_SW_ID) || resp[2] == 0xFF)
        {
            if resp[2] == 0xFF {
                return None;
            }
            return Some(resp);
        }
    }
    None
}

unsafe fn hidpp_resolve_feature(
    handle: HANDLE,
    ev: HANDLE,
    dev_idx: u8,
    feature_id: u16,
    out_len: usize,
    in_len: usize,
) -> Option<u8> {
    let hi = (feature_id >> 8) as u8;
    let lo = (feature_id & 0xFF) as u8;
    let resp = hidpp_transact(handle, ev, dev_idx, HIDPP_FEAT_ROOT, 0, &[hi, lo], out_len, in_len)?;
    parse_hidpp_root_reply(&resp, dev_idx, HIDPP_SW_ID)
}

unsafe fn hidpp_read_device_name(
    handle: HANDLE,
    ev: HANDLE,
    dev_idx: u8,
    out_len: usize,
    in_len: usize,
) -> Option<String> {
    let name_idx = hidpp_resolve_feature(handle, ev, dev_idx, HIDPP_FEAT_DEVICE_NAME, out_len, in_len)?;
    let count_resp = hidpp_transact(handle, ev, dev_idx, name_idx, 0, &[], out_len, in_len)?;
    let total_len = (*count_resp.get(4)? as usize).min(64);
    if total_len == 0 {
        return None;
    }
    let mut name_bytes = Vec::with_capacity(total_len);
    let mut offset = 0usize;
    while offset < total_len {
        let chunk = hidpp_transact(
            handle,
            ev,
            dev_idx,
            name_idx,
            1,
            &[offset as u8],
            out_len,
            in_len,
        )?;
        let avail = chunk.len().saturating_sub(4);
        if avail == 0 {
            break;
        }
        let take = (total_len - offset).min(avail);
        name_bytes.extend_from_slice(&chunk[4..4 + take]);
        offset += take;
    }
    let trimmed = name_bytes
        .split(|&b| b == 0)
        .next()
        .unwrap_or(&name_bytes);
    let s = String::from_utf8_lossy(trimmed).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

unsafe fn probe_logitech_hidpp(
    handle: HANDLE,
    pid: u16,
    product_name: Option<String>,
    caps: &HidpCaps,
) -> Vec<PeripheralBatteryInfo> {
    let out_len = caps.output_report_byte_length as usize;
    let in_len = caps.input_report_byte_length as usize;
    if out_len < 7 || in_len < 7 {
        return Vec::new();
    }
    let Ok(ev) = CreateEventW(None, true, false, PCWSTR::null()) else {
        return Vec::new();
    };
    if ev.is_invalid() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let probe_slot = |dev_idx: u8, slot_name: Option<String>| -> Option<PeripheralBatteryInfo> {
        let (pct, charging) = if let Some(ub_idx) =
            hidpp_resolve_feature(handle, ev, dev_idx, HIDPP_FEAT_UNIFIED_BATTERY, out_len, in_len)
        {
            let resp = hidpp_transact(handle, ev, dev_idx, ub_idx, 1, &[], out_len, in_len)
                .or_else(|| hidpp_transact(handle, ev, dev_idx, ub_idx, 0, &[], out_len, in_len))?;
            parse_hidpp_unified_battery_reply(&resp, dev_idx, ub_idx, HIDPP_SW_ID)?
        } else if let Some(bs_idx) =
            hidpp_resolve_feature(handle, ev, dev_idx, HIDPP_FEAT_BATTERY_STATUS, out_len, in_len)
        {
            let resp = hidpp_transact(handle, ev, dev_idx, bs_idx, 0, &[], out_len, in_len)?;
            parse_hidpp_battery_status_reply(&resp, dev_idx, bs_idx, HIDPP_SW_ID)?
        } else {
            return None;
        };
        let resolved_name = hidpp_read_device_name(handle, ev, dev_idx, out_len, in_len)
            .or(slot_name)
            .unwrap_or_else(|| format!("Logitech Device {pid:04x}:{dev_idx}"));
        Some(PeripheralBatteryInfo {
            id: format!("logi:{pid:04x}:{dev_idx}"),
            kind: infer_peripheral_kind(&resolved_name, None),
            name: resolved_name,
            transport: PeripheralTransport::LogitechHidpp,
            battery_percent: pct,
            charging,
            connected: true,
        })
    };

    if let Some(direct) = probe_slot(0xFF, product_name.clone()) {
        out.push(direct);
    } else {
        for slot in 1..=6u8 {
            if let Some(dev) = probe_slot(slot, product_name.clone()) {
                out.push(dev);
            }
        }
    }

    let _ = CloseHandle(ev);
    out
}

unsafe fn probe_sony_controller_hid(
    handle: HANDLE,
    pid: u16,
    product_name: Option<String>,
    caps: &HidpCaps,
) -> Option<PeripheralBatteryInfo> {
    let is_ds5 = matches!(pid, 0x0CE6 | 0x0DF2);
    let is_ds4 = matches!(pid, 0x05C4 | 0x09CC | 0x0BA0);
    if !is_ds5 && !is_ds4 {
        return None;
    }
    let read_len = (caps.input_report_byte_length as usize).clamp(64, 128);
    let Ok(ev) = CreateEventW(None, true, false, PCWSTR::null()) else {
        return None;
    };
    if ev.is_invalid() {
        return None;
    }
    let mut buf = vec![0u8; read_len];
    let parsed = overlapped_read(handle, ev, &mut buf, 40).and_then(|n| {
        let slice = &buf[..n];
        if is_ds5 {
            parse_dualsense_battery_report(slice)
        } else {
            parse_dualshock4_battery_report(slice)
        }
    });
    let _ = CloseHandle(ev);

    let (pct, charging) = parsed?;
    let default_name = if is_ds5 {
        "DualSense Controller"
    } else {
        "DualShock 4 Controller"
    };
    Some(PeripheralBatteryInfo {
        id: format!("sony:{pid:04x}"),
        name: product_name.unwrap_or_else(|| default_name.to_string()),
        kind: PeripheralKind::Gamepad,
        transport: PeripheralTransport::PlayStationHid,
        battery_percent: pct,
        charging,
        connected: true,
    })
}

fn collect_hid_peripherals() -> Vec<PeripheralBatteryInfo> {
    let Some(api) = hid_setup_api() else {
        return Vec::new();
    };
    let mut hid_guid = GUID::zeroed();
    unsafe { (api.hid_get_guid)(&mut hid_guid) };
    let dev_info = unsafe {
        (api.setup_get_class_devs)(
            &hid_guid,
            PCWSTR::null(),
            std::ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if dev_info == INVALID_HANDLE_VAL || dev_info == 0 {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut probed_logi_keys: HashSet<String> = HashSet::new();
    let mut probed_sony_pids: HashSet<u16> = HashSet::new();
    let mut idx = 0u32;
    let detail_cb_size: u32 = if std::mem::size_of::<usize>() == 8 { 8 } else { 6 };

    loop {
        let mut if_data = SpDeviceInterfaceData {
            cb_size: std::mem::size_of::<SpDeviceInterfaceData>() as u32,
            interface_class_guid: GUID::zeroed(),
            flags: 0,
            reserved: 0,
        };
        if !unsafe {
            (api.setup_enum_interfaces)(dev_info, std::ptr::null(), &hid_guid, idx, &mut if_data)
        }
        .as_bool()
        {
            break;
        }
        idx += 1;

        let mut req_size = 0u32;
        unsafe {
            let _ = (api.setup_get_detail)(
                dev_info,
                &if_data,
                std::ptr::null_mut(),
                0,
                &mut req_size,
                std::ptr::null_mut(),
            );
        }
        if req_size < 8 || req_size > 4096 {
            continue;
        }
        let mut detail_buf = vec![0u8; req_size as usize];
        detail_buf[..4].copy_from_slice(&detail_cb_size.to_le_bytes());
        if !unsafe {
            (api.setup_get_detail)(
                dev_info,
                &if_data,
                detail_buf.as_mut_ptr(),
                req_size,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        }
        .as_bool()
        {
            continue;
        }
        let path_u16: Vec<u16> = detail_buf[4..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&u| u != 0)
            .collect();
        if path_u16.is_empty() {
            continue;
        }
        let path_str = String::from_utf16_lossy(&path_u16);
        let path_lo = path_str.to_ascii_lowercase();
        if !path_lo.contains("vid_046d") && !path_lo.contains("vid_054c") {
            continue;
        }
        let path_w = to_wide(&path_str);

        // First open read-only (no data access if possible, fallback GENERIC_READ) to inspect VID/PID & UsagePage
        let open_hid = |access: u32| -> Option<HANDLE> {
            unsafe {
                CreateFileW(
                    PCWSTR(path_w.as_ptr()),
                    access,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_OVERLAPPED.0),
                    None,
                )
                .ok()
                .filter(|h| !h.is_invalid() && !h.0.is_null())
            }
        };

        let Some(probe_h) = open_hid(0).or_else(|| open_hid(GENERIC_READ.0)) else {
            continue;
        };
        let mut attrs = HiddAttributes {
            size: std::mem::size_of::<HiddAttributes>() as u32,
            vendor_id: 0,
            product_id: 0,
            version_number: 0,
        };
        let got_attrs = unsafe { (api.hid_get_attrs)(probe_h, &mut attrs) }.as_bool();
        if !got_attrs || !matches!(attrs.vendor_id, VID_LOGITECH | VID_SONY) {
            unsafe {
                let _ = CloseHandle(probe_h);
            }
            continue;
        }

        let mut preparsed = 0isize;
        let mut caps = HidpCaps::default();
        let got_caps = unsafe { (api.hid_get_preparsed)(probe_h, &mut preparsed) }.as_bool()
            && preparsed != 0
            && {
                let ok = unsafe { (api.hidp_get_caps)(preparsed, &mut caps) >= 0 };
                unsafe {
                    let _ = (api.hid_free_preparsed)(preparsed);
                }
                ok
            };
        let product_name = api.hid_get_product_str.and_then(|get_str| {
            let mut pbuf = [0u16; 128];
            if unsafe { get_str(probe_h, pbuf.as_mut_ptr().cast(), (pbuf.len() * 2) as u32) }
                .as_bool()
            {
                let end = pbuf.iter().position(|&c| c == 0).unwrap_or(pbuf.len());
                let s = String::from_utf16_lossy(&pbuf[..end]).trim().to_string();
                if s.is_empty() { None } else { Some(s) }
            } else {
                None
            }
        });
        unsafe {
            let _ = CloseHandle(probe_h);
        }
        if !got_caps {
            continue;
        }

        if attrs.vendor_id == VID_LOGITECH
            && caps.usage_page == HIDPP_USAGE_PAGE_VENDOR
            && matches!(caps.usage, 0x0001 | 0x0002)
        {
            let key = format!("{:04x}:{:?}", attrs.product_id, caps.output_report_byte_length);
            if let Some(rw_h) = open_hid(GENERIC_READ.0 | GENERIC_WRITE.0) {
                let found = unsafe { probe_logitech_hidpp(rw_h, attrs.product_id, product_name, &caps) };
                unsafe {
                    let _ = CloseHandle(rw_h);
                }
                if !found.is_empty() {
                    probed_logi_keys.insert(key);
                    out.extend(found);
                }
            }
        } else if attrs.vendor_id == VID_SONY
            && caps.usage_page == 0x0001
            && matches!(caps.usage, 0x0004 | 0x0005)
            && !probed_sony_pids.contains(&attrs.product_id)
        {
            if let Some(r_h) = open_hid(GENERIC_READ.0) {
                if let Some(dev) =
                    unsafe { probe_sony_controller_hid(r_h, attrs.product_id, product_name, &caps) }
                {
                    probed_sony_pids.insert(attrs.product_id);
                    out.push(dev);
                }
                unsafe {
                    let _ = CloseHandle(r_h);
                }
            }
        }
    }

    unsafe {
        let _ = (api.setup_destroy_list)(dev_info);
    }
    out
}

pub fn merge_and_deduplicate_peripherals(
    mut candidates: Vec<PeripheralBatteryInfo>,
) -> Vec<PeripheralBatteryInfo> {
    let mut by_name: HashMap<String, PeripheralBatteryInfo> = HashMap::new();
    let mut order = Vec::new();
    for item in candidates.drain(..) {
        let key = item.name.trim().to_ascii_lowercase();
        if key.is_empty() {
            continue;
        }
        if let Some(existing) = by_name.get_mut(&key) {
            // Prefer vendor HID readings (which include charging status) over generic Bluetooth DevNode.
            let replace = existing.transport == PeripheralTransport::Bluetooth
                && item.transport != PeripheralTransport::Bluetooth;
            if replace {
                *existing = item;
            }
        } else {
            order.push(key.clone());
            by_name.insert(key, item);
        }
    }
    let mut merged: Vec<PeripheralBatteryInfo> = order
        .into_iter()
        .filter_map(|k| by_name.remove(&k))
        .collect();
    merged.sort_by(|a, b| {
        let a_low = a.battery_percent <= 20 && !a.charging;
        let b_low = b.battery_percent <= 20 && !b.charging;
        b_low
            .cmp(&a_low)
            .then((a.kind as u8).cmp(&(b.kind as u8)))
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    merged
}

pub fn refresh(state: &Arc<Mutex<SystemState>>) {
    if cfg!(test) {
        return;
    }
    let bt_snapshot = state
        .lock()
        .map(|g| g.bt_devices.clone())
        .unwrap_or_default();
    let mut all = collect_bluetooth_peripherals(&bt_snapshot);
    all.extend(collect_xinput_peripherals());
    all.extend(collect_hid_peripherals());
    let merged = merge_and_deduplicate_peripherals(all);
    if let Ok(mut g) = state.lock() {
        g.peripherals = merged;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidpp_root_and_battery_parsers_decode_valid_and_reject_invalid() {
        let mut root_resp = [0u8; 20];
        root_resp[0] = HIDPP_LONG_REPORT;
        root_resp[1] = 0x01;
        root_resp[2] = HIDPP_FEAT_ROOT;
        root_resp[3] = HIDPP_SW_ID;
        root_resp[4] = 0x07;
        assert_eq!(parse_hidpp_root_reply(&root_resp, 0x01, HIDPP_SW_ID), Some(0x07));
        root_resp[4] = 0x00;
        assert_eq!(parse_hidpp_root_reply(&root_resp, 0x01, HIDPP_SW_ID), None);

        let mut ub = [0u8; 20];
        ub[0] = HIDPP_LONG_REPORT;
        ub[1] = 0xFF;
        ub[2] = 0x07;
        ub[3] = 0x10 | HIDPP_SW_ID;
        ub[4] = 84;
        ub[5] = 0;
        ub[6] = 1; // charging
        assert_eq!(
            parse_hidpp_unified_battery_reply(&ub, 0xFF, 0x07, HIDPP_SW_ID),
            Some((84, true))
        );
        ub[6] = 0; // discharging
        assert_eq!(
            parse_hidpp_unified_battery_reply(&ub, 0xFF, 0x07, HIDPP_SW_ID),
            Some((84, false))
        );

        let bs = [HIDPP_SHORT_REPORT, 0x02, 0x05, HIDPP_SW_ID, 55, 1, 0];
        assert_eq!(
            parse_hidpp_battery_status_reply(&bs, 0x02, 0x05, HIDPP_SW_ID),
            Some((55, true))
        );
    }

    #[test]
    fn sony_dualsense_and_ds4_reports_decode_usb_and_bt_offsets() {
        let mut ds5_usb = [0u8; 64];
        ds5_usb[0] = 0x01;
        ds5_usb[53] = (1 << 4) | 6; // charging, level 6 -> 60%
        assert_eq!(parse_dualsense_battery_report(&ds5_usb), Some((60, true)));

        let mut ds5_bt = [0u8; 78];
        ds5_bt[0] = 0x31;
        ds5_bt[54] = (2 << 4) | 10; // full
        assert_eq!(parse_dualsense_battery_report(&ds5_bt), Some((100, true)));

        let mut ds4_usb = [0u8; 64];
        ds4_usb[0] = 0x01;
        ds4_usb[30] = 0x05; // discharging, 50%
        assert_eq!(parse_dualshock4_battery_report(&ds4_usb), Some((50, false)));

        let mut ds4_bt = [0u8; 78];
        ds4_bt[0] = 0x31;
        ds4_bt[32] = 0x10 | 0x08; // charging, 80%
        assert_eq!(parse_dualshock4_battery_report(&ds4_bt), Some((80, true)));
    }

    #[test]
    fn xinput_and_dedup_sorting_prioritize_vendor_hid_and_low_battery() {
        assert_eq!(map_xinput_battery(1, 3), None); // wired
        assert_eq!(map_xinput_battery(2, 0), Some(10));
        assert_eq!(map_xinput_battery(3, 3), Some(95));

        let bt = PeripheralBatteryInfo {
            id: "bt:1".into(),
            name: "MX Master 3S".into(),
            kind: PeripheralKind::Mouse,
            transport: PeripheralTransport::Bluetooth,
            battery_percent: 45,
            charging: false,
            connected: true,
        };
        let logi = PeripheralBatteryInfo {
            id: "logi:b034:ff".into(),
            name: "MX Master 3S".into(),
            kind: PeripheralKind::Mouse,
            transport: PeripheralTransport::LogitechHidpp,
            battery_percent: 45,
            charging: true,
            connected: true,
        };
        let low_headset = PeripheralBatteryInfo {
            id: "bt:2".into(),
            name: "AirPods Pro".into(),
            kind: PeripheralKind::Headset,
            transport: PeripheralTransport::Bluetooth,
            battery_percent: 15,
            charging: false,
            connected: true,
        };

        let merged = merge_and_deduplicate_peripherals(vec![bt, logi, low_headset]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name, "AirPods Pro"); // low battery <=20% non-charging first
        assert_eq!(merged[1].transport, PeripheralTransport::LogitechHidpp);
        assert!(merged[1].charging);
    }
}
