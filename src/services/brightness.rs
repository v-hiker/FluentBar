use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{BSTR, PCWSTR, VARIANT};
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, PHYSICAL_MONITOR,
    QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{BOOL, HANDLE, HMODULE};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::Com::{
    CoCreateInstance, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};

use crate::native::{enumerate_monitors, to_wide};
use crate::services::{MonitorBrightnessInfo, SystemState};

type FnGetNumPhysMons = unsafe extern "system" fn(HMONITOR, *mut u32) -> BOOL;
type FnGetPhysMons = unsafe extern "system" fn(HMONITOR, u32, *mut PHYSICAL_MONITOR) -> BOOL;
type FnDestroyPhysMons = unsafe extern "system" fn(u32, *const PHYSICAL_MONITOR) -> BOOL;
type FnGetMonBrightness = unsafe extern "system" fn(HANDLE, *mut u32, *mut u32, *mut u32) -> BOOL;
type FnSetMonBrightness = unsafe extern "system" fn(HANDLE, u32) -> BOOL;

struct Dxva2Api {
    get_num: FnGetNumPhysMons,
    get_mons: FnGetPhysMons,
    destroy_mons: FnDestroyPhysMons,
    get_bright: FnGetMonBrightness,
    set_bright: FnSetMonBrightness,
}

fn dxva2_api() -> Option<&'static Dxva2Api> {
    static API: OnceLock<Option<Dxva2Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let name = to_wide("dxva2.dll");
        let hmod: HMODULE = LoadLibraryW(PCWSTR(name.as_ptr())).ok()?;
        macro_rules! load {
            ($sym:expr, $ty:ty) => {{
                let p = GetProcAddress(hmod, windows::core::PCSTR(concat!($sym, "\0").as_ptr()));
                p.map(|f| std::mem::transmute::<_, $ty>(f))
            }};
        }
        Some(Dxva2Api {
            get_num: load!("GetNumberOfPhysicalMonitorsFromHMONITOR", FnGetNumPhysMons)?,
            get_mons: load!("GetPhysicalMonitorsFromHMONITOR", FnGetPhysMons)?,
            destroy_mons: load!("DestroyPhysicalMonitors", FnDestroyPhysMons)?,
            get_bright: load!("GetMonitorBrightness", FnGetMonBrightness)?,
            set_bright: load!("SetMonitorBrightness", FnSetMonBrightness)?,
        })
    })
    .as_ref()
}

/// Queries Windows DisplayConfig to map GDI device name (`\\.\DISPLAY1`) -> friendly hardware model name (`Mi Monitor`, `P27A6VP`).
pub fn resolve_monitor_friendly_names() -> HashMap<String, String> {
    let mut map = HashMap::new();
    unsafe {
        let mut num_paths = 0u32;
        let mut num_modes = 0u32;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut num_paths, &mut num_modes).0 != 0 {
            return map;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            None,
        )
        .0 != 0
        {
            return map;
        }
        for path in paths.iter().take(num_paths as usize) {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 {
                continue;
            }
            let slen = src
                .viewGdiDeviceName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(src.viewGdiDeviceName.len());
            let gdi_name = String::from_utf16_lossy(&src.viewGdiDeviceName[..slen]);

            let mut tgt = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut tgt.header) != 0 {
                continue;
            }
            let tlen = tgt
                .monitorFriendlyDeviceName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(tgt.monitorFriendlyDeviceName.len());
            let friendly = String::from_utf16_lossy(&tgt.monitorFriendlyDeviceName[..tlen])
                .trim()
                .to_string();
            if !gdi_name.is_empty() && !friendly.is_empty() {
                map.insert(gdi_name, friendly);
            }
        }
    }
    map
}

unsafe fn connect_wmi_root() -> Option<IWbemServices> {
    let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
    let ns = BSTR::from("ROOT\\WMI");
    let svc = locator
        .ConnectServer(&ns, &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None)
        .ok()?;
    let _ = CoSetProxyBlanket(
        &svc,
        RPC_C_AUTHN_WINNT,
        RPC_C_AUTHZ_NONE,
        None,
        RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
        None,
        EOAC_NONE,
    );
    Some(svc)
}

fn query_internal_brightness() -> Option<MonitorBrightnessInfo> {
    unsafe {
        let svc = connect_wmi_root()?;
        let lang = BSTR::from("WQL");
        let query = BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness");
        let enumerator = svc
            .ExecQuery(
                &lang,
                &query,
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .ok()?;
        let mut objs: [Option<IWbemClassObject>; 1] = [None];
        let mut ret = 0u32;
        if enumerator.Next(WBEM_INFINITE, &mut objs, &mut ret).is_ok() && ret > 0 {
            if let Some(obj) = &objs[0] {
                let mut v = VARIANT::default();
                let prop = to_wide("CurrentBrightness");
                if obj.Get(PCWSTR(prop.as_ptr()), 0, &mut v, None, None).is_ok() {
                    let val = variant_to_u32(&v).unwrap_or(80);
                    return Some(MonitorBrightnessInfo {
                        id: "wmi:internal".to_string(),
                        label: "Built-in Panel".to_string(),
                        is_internal: true,
                        is_primary: true,
                        supported: true,
                        current: val.min(100),
                        min: 0,
                        max: 100,
                    });
                }
            }
        }
    }
    None
}

unsafe fn variant_to_u32(v: &VARIANT) -> Option<u32> {
    u32::try_from(v)
        .ok()
        .or_else(|| u16::try_from(v).ok().map(|b| b as u32))
        .or_else(|| i32::try_from(v).ok().map(|i| i.max(0) as u32))
}

fn set_internal_brightness(level: u32) -> bool {
    let clamped = level.min(100) as u8;
    unsafe {
        let Some(svc) = connect_wmi_root() else {
            return false;
        };
        let lang = BSTR::from("WQL");
        let query = BSTR::from("SELECT * FROM WmiMonitorBrightnessMethods");
        let Ok(enumerator) = svc.ExecQuery(
            &lang,
            &query,
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        ) else {
            return false;
        };
        let mut objs: [Option<IWbemClassObject>; 1] = [None];
        let mut ret = 0u32;
        if enumerator.Next(WBEM_INFINITE, &mut objs, &mut ret).is_err() || ret == 0 {
            return false;
        }
        let Some(instance) = &objs[0] else {
            return false;
        };

        let mut path_var = VARIANT::default();
        let p_name = to_wide("__PATH");
        if instance.Get(PCWSTR(p_name.as_ptr()), 0, &mut path_var, None, None).is_err() {
            return false;
        }
        let Ok(path_bstr) = BSTR::try_from(&path_var) else {
            return false;
        };

        let cls_name = BSTR::from("WmiMonitorBrightnessMethods");
        let mut cls_obj: Option<IWbemClassObject> = None;
        if svc
            .GetObject(&cls_name, Default::default(), None, Some(&mut cls_obj), None)
            .is_err()
        {
            return false;
        }
        let Some(cls_obj) = cls_obj else {
            return false;
        };
        let method = to_wide("WmiSetBrightness");
        let mut in_sig: Option<IWbemClassObject> = None;
        if cls_obj
            .GetMethod(PCWSTR(method.as_ptr()), 0, &mut in_sig, std::ptr::null_mut())
            .is_err()
        {
            return false;
        }
        let Some(in_sig) = in_sig else {
            return false;
        };
        let Ok(in_inst) = in_sig.SpawnInstance(0) else {
            return false;
        };

        let mut v_timeout = VARIANT::from(1u32);
        let mut v_bright = VARIANT::from(clamped);
        let k_timeout = to_wide("Timeout");
        let k_bright = to_wide("Brightness");
        let _ = in_inst.Put(PCWSTR(k_timeout.as_ptr()), 0, &mut v_timeout, 0);
        let _ = in_inst.Put(PCWSTR(k_bright.as_ptr()), 0, &mut v_bright, 0);

        let method_bstr = BSTR::from("WmiSetBrightness");
        svc.ExecMethod(&path_bstr, &method_bstr, Default::default(), None, &in_inst, None, None)
            .is_ok()
    }
}

pub fn refresh(state: &Arc<Mutex<SystemState>>) {
    let mut displays = Vec::new();
    let has_internal = if let Some(internal) = query_internal_brightness() {
        displays.push(internal);
        true
    } else {
        false
    };

    let friendly_map = resolve_monitor_friendly_names();
    let mons = enumerate_monitors();

    for (idx, m) in mons.iter().enumerate() {
        let model_name = friendly_map
            .get(&m.device_name)
            .cloned()
            .unwrap_or_else(|| format!("Display {}", idx + 1));

        let mut ddc_added = false;
        if let Some(api) = dxva2_api() {
            unsafe {
                let hmon = HMONITOR(m.handle as *mut c_void);
                let mut count = 0u32;
                if (api.get_num)(hmon, &mut count).as_bool() && count > 0 {
                    let mut phys = vec![PHYSICAL_MONITOR::default(); count as usize];
                    if (api.get_mons)(hmon, count, phys.as_mut_ptr()).as_bool() {
                        for (pidx, pm) in phys.iter().enumerate() {
                            let mut min_b = 0u32;
                            let mut cur_b = 0u32;
                            let mut max_b = 100u32;
                            if (api.get_bright)(pm.hPhysicalMonitor, &mut min_b, &mut cur_b, &mut max_b)
                                .as_bool()
                                && max_b > min_b
                            {
                                let pct = ((cur_b - min_b) * 100 / (max_b - min_b)).min(100);
                                displays.push(MonitorBrightnessInfo {
                                    id: format!("ddc:{}:{}", m.handle, pidx),
                                    label: model_name.clone(),
                                    is_internal: false,
                                    is_primary: m.is_primary,
                                    supported: true,
                                    current: pct,
                                    min: min_b,
                                    max: max_b,
                                });
                                ddc_added = true;
                            }
                        }
                        let _ = (api.destroy_mons)(count, phys.as_ptr());
                    }
                }
            }
        }

        if !ddc_added && !(has_internal && m.is_primary) {
            displays.push(MonitorBrightnessInfo {
                id: format!("unsupported:{}", m.handle),
                label: model_name,
                is_internal: false,
                is_primary: m.is_primary,
                supported: false,
                current: 100,
                min: 0,
                max: 100,
            });
        }
    }

    if let Ok(mut g) = state.lock() {
        g.displays = displays;
    }
}

pub fn set_brightness(state: &Arc<Mutex<SystemState>>, id: &str, percent: u32) {
    set_brightness_fast(state, id, percent, 0, 0);
}

pub fn set_brightness_fast(
    state: &Arc<Mutex<SystemState>>,
    id: &str,
    percent: u32,
    min_hint: u32,
    max_hint: u32,
) {
    let pct = percent.min(100);
    if id == "wmi:internal" {
        set_internal_brightness(pct);
    } else if let Some(rest) = id.strip_prefix("ddc:") {
        let mut parts = rest.split(':');
        if let (Some(h_str), Some(idx_str)) = (parts.next(), parts.next()) {
            if let (Ok(h), Ok(pidx)) = (h_str.parse::<isize>(), idx_str.parse::<usize>()) {
                if let Some(api) = dxva2_api() {
                    unsafe {
                        let hmon = HMONITOR(h as *mut c_void);
                        let mut count = 0u32;
                        if (api.get_num)(hmon, &mut count).as_bool() && count > pidx as u32 {
                            let mut phys = vec![PHYSICAL_MONITOR::default(); count as usize];
                            if (api.get_mons)(hmon, count, phys.as_mut_ptr()).as_bool() {
                                let pm = &phys[pidx];
                                let (min_b, max_b) = if max_hint > min_hint {
                                    (min_hint, max_hint)
                                } else {
                                    let mut mn = 0u32;
                                    let mut cur = 0u32;
                                    let mut mx = 100u32;
                                    if (api.get_bright)(pm.hPhysicalMonitor, &mut mn, &mut cur, &mut mx).as_bool()
                                        && mx > mn
                                    {
                                        (mn, mx)
                                    } else {
                                        (0, 100)
                                    }
                                };
                                let raw = min_b + ((max_b - min_b) * pct) / 100;
                                let _ = (api.set_bright)(pm.hPhysicalMonitor, raw);
                                let _ = (api.destroy_mons)(count, phys.as_ptr());
                            }
                        }
                    }
                }
            }
        }
    }

    if let Ok(mut g) = state.lock() {
        if let Some(d) = g.displays.iter_mut().find(|d| d.id == id && d.supported) {
            d.current = pct;
        }
    }
}
