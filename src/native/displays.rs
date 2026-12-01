use std::collections::HashMap;
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};

fn active_display_paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
    for _ in 0..3 {
        let mut num_paths = 0u32;
        let mut num_modes = 0u32;
        if unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut num_paths, &mut num_modes)
        } != ERROR_SUCCESS
        {
            break;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes as usize];
        let result = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut num_paths,
                paths.as_mut_ptr(),
                &mut num_modes,
                modes.as_mut_ptr(),
                None,
            )
        };
        if result == ERROR_SUCCESS {
            paths.truncate(num_paths as usize);
            return paths;
        }
        if result != ERROR_INSUFFICIENT_BUFFER {
            break;
        }
    }
    Vec::new()
}

fn visit_active_targets(mut visit: impl FnMut(String, &DISPLAYCONFIG_TARGET_DEVICE_NAME)) {
    unsafe {
        for path in active_display_paths() {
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
            let gdi_name = display_string(&src.viewGdiDeviceName);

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
            if !gdi_name.is_empty() {
                visit(gdi_name, &tgt);
            }
        }
    }
}

fn display_string(buffer: &[u16]) -> String {
    let end = buffer
        .iter()
        .position(|&ch| ch == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

pub fn resolve_monitor_friendly_names() -> HashMap<String, String> {
    let mut map = HashMap::new();
    visit_active_targets(|source, target| {
        let friendly = display_string(&target.monitorFriendlyDeviceName);
        if !friendly.trim().is_empty() {
            map.insert(source, friendly.trim().to_string());
        }
    });
    map
}

/// A mirrored GDI source can feed more than one physical display.
pub fn monitor_device_paths() -> HashMap<String, Vec<String>> {
    let mut map = HashMap::<String, Vec<String>>::new();
    visit_active_targets(|source, target| {
        let path = display_string(&target.monitorDevicePath);
        if !path.is_empty() {
            map.entry(source.to_lowercase())
                .or_default()
                .push(path.to_lowercase());
        }
    });
    for paths in map.values_mut() {
        paths.sort_unstable();
        paths.dedup();
    }
    map
}
