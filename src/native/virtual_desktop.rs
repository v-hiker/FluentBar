use super::*;

pub(super) fn send_key_combo(keys: &[VIRTUAL_KEY]) {
    let mut inputs: Vec<INPUT> = Vec::with_capacity(keys.len() * 2);
    for &vk in keys {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYBD_EVENT_FLAGS(0),
                    time: 0,
                    dwExtraInfo: BATTEN_INJECT_EXTRA,
                },
            },
        });
    }
    for &vk in keys.iter().rev() {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: BATTEN_INJECT_EXTRA,
                },
            },
        });
    }
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn trigger_native_start_menu() {
    send_key_combo(&[VK_LWIN]);
}

pub fn trigger_native_search() {
    send_key_combo(&[VK_LWIN, VIRTUAL_KEY(0x53)]);
}

pub fn trigger_native_task_view() {
    send_key_combo(&[VK_LWIN, VK_TAB]);
}

pub fn trigger_show_desktop() {
    if !shell_toggle_desktop() {
        send_key_combo(&[VK_LWIN, VK_D]);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualDesktopInfo {
    pub index: usize,
    pub guid: [u8; 16],
    pub name: String,
    pub is_current: bool,
}

pub(super) fn format_guid_bytes_braced(b: &[u8]) -> Option<String> {
    if b.len() < 16 {
        return None;
    }
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    Some(format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        d1, d2, d3, b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    ))
}

pub(super) fn query_hkcu_dword_from_key(hkey: windows::Win32::System::Registry::HKEY, value_name: &str) -> Option<u32> {
    use windows::Win32::System::Registry::REG_VALUE_TYPE;
    let val = to_wide(value_name);
    unsafe {
        let mut data: u32 = 0;
        let mut sz = std::mem::size_of::<u32>() as u32;
        let mut ty = REG_VALUE_TYPE(0);
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val.as_ptr()),
            None,
            Some(&mut ty),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        if ok && ty == REG_DWORD && sz == std::mem::size_of::<u32>() as u32 {
            Some(data)
        } else {
            None
        }
    }
}

pub(super) fn read_hkcu_dword(subkey: &str, value_name: &str) -> Option<u32> {
    let sub = to_wide(subkey);
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let out = query_hkcu_dword_from_key(hkey, value_name);
        let _ = RegCloseKey(hkey);
        out
    }
}

/// Probes HKCU Windows native taskbar preferences for first-run defaults
/// (intentionally omits `ShowSecondsInSystemClock` so Batten keeps seconds enabled by default).
pub fn probe_native_taskbar_prefs() -> crate::config::NativeTaskbarPrefs {
    let adv_sub = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let (taskbar_al, show_task_view, mm_enabled, mm_mode) = unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(adv_sub.as_ptr()), 0, KEY_READ, &mut hkey).is_ok() {
            let res = (
                query_hkcu_dword_from_key(hkey, "TaskbarAl"),
                query_hkcu_dword_from_key(hkey, "ShowTaskViewButton"),
                query_hkcu_dword_from_key(hkey, "MMTaskbarEnabled"),
                query_hkcu_dword_from_key(hkey, "MMTaskbarMode"),
            );
            let _ = RegCloseKey(hkey);
            res
        } else {
            (None, None, None, None)
        }
    };
    let searchbox_mode = read_hkcu_dword(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Search",
        "SearchboxTaskbarMode",
    );
    let stuck_rects = read_hkcu_binary(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StuckRects3",
        "Settings",
    );
    crate::config::NativeTaskbarPrefs::from_raw(
        taskbar_al,
        searchbox_mode,
        show_task_view,
        mm_enabled,
        mm_mode,
        stuck_rects.as_deref(),
    )
}

pub(super) fn read_hkcu_binary(subkey: &str, value_name: &str) -> Option<Vec<u8>> {
    use windows::Win32::System::Registry::REG_VALUE_TYPE;
    let sub = to_wide(subkey);
    let val = to_wide(value_name);
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut typ = REG_VALUE_TYPE(0);
        let mut len = 0u32;
        let ok = RegQueryValueExW(hkey, PCWSTR(val.as_ptr()), None, Some(&mut typ), None, Some(&mut len)).is_ok()
            && len > 0;
        let out = if ok {
            let mut buf = vec![0u8; len as usize];
            if RegQueryValueExW(
                hkey,
                PCWSTR(val.as_ptr()),
                None,
                Some(&mut typ),
                Some(buf.as_mut_ptr()),
                Some(&mut len),
            )
            .is_ok()
            {
                buf.truncate(len as usize);
                Some(buf)
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(hkey);
        out
    }
}

pub(super) fn read_hkcu_string(subkey: &str, value_name: &str) -> Option<String> {
    use windows::Win32::System::Registry::REG_VALUE_TYPE;
    let sub = to_wide(subkey);
    let val = to_wide(value_name);
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut typ = REG_VALUE_TYPE(0);
        let mut len = 0u32;
        let ok = RegQueryValueExW(hkey, PCWSTR(val.as_ptr()), None, Some(&mut typ), None, Some(&mut len)).is_ok()
            && len >= 2;
        let out = if ok {
            let mut buf = vec![0u8; len as usize];
            if RegQueryValueExW(
                hkey,
                PCWSTR(val.as_ptr()),
                None,
                Some(&mut typ),
                Some(buf.as_mut_ptr()),
                Some(&mut len),
            )
            .is_ok()
                && typ == REG_SZ
            {
                let u16s: Vec<u16> = buf[..len as usize]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .take_while(|&w| w != 0)
                    .collect();
                let s = String::from_utf16_lossy(&u16s).trim().to_string();
                if s.is_empty() { None } else { Some(s) }
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(hkey);
        out
    }
}

pub fn query_virtual_desktops(prefix: &str) -> Vec<VirtualDesktopInfo> {
    const VD_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops";
    let ids = read_hkcu_binary(VD_KEY, "VirtualDesktopIDs").unwrap_or_default();
    let count = ids.len() / 16;
    if count == 0 {
        return vec![VirtualDesktopInfo {
            index: 0,
            guid: [0u8; 16],
            name: format!("{prefix} 1"),
            is_current: true,
        }];
    }
    let cur = read_hkcu_binary(VD_KEY, "CurrentVirtualDesktop").or_else(|| {
        if os_capabilities().uses_win10_session_vd_key {
            current_session_id().and_then(|sid| {
                let sess_key = format!(
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\SessionInfo\\{sid}\\VirtualDesktops"
                );
                read_hkcu_binary(&sess_key, "CurrentVirtualDesktop")
            })
        } else {
            None
        }
    });
    let mut list = Vec::with_capacity(count);
    let mut any_cur = false;
    for i in 0..count {
        let guid_slice = &ids[i * 16..(i + 1) * 16];
        let mut guid = [0u8; 16];
        guid.copy_from_slice(guid_slice);
        let is_current = cur
            .as_deref()
            .is_some_and(|c| c.len() >= 16 && &c[..16] == guid_slice);
        if is_current {
            any_cur = true;
        }
        let custom_name = format_guid_bytes_braced(guid_slice)
            .and_then(|g| read_hkcu_string(&format!("{VD_KEY}\\Desktops\\{g}"), "Name"));
        list.push(VirtualDesktopInfo {
            index: i,
            guid,
            name: custom_name.unwrap_or_else(|| format!("{prefix} {}", i + 1)),
            is_current,
        });
    }
    if !any_cur {
        if let Some(first) = list.first_mut() {
            first.is_current = true;
        }
    }
    list
}

pub fn guid_from_le_bytes(b: [u8; 16]) -> windows::core::GUID {
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    let mut d4 = [0u8; 8];
    d4.copy_from_slice(&b[8..16]);
    windows::core::GUID::from_values(d1, d2, d3, d4)
}

thread_local! {
    pub(super) static VDM_CACHE: std::cell::RefCell<Option<windows::Win32::UI::Shell::IVirtualDesktopManager>> =
        const { std::cell::RefCell::new(None) };
}

/// Drops the thread-local `IVirtualDesktopManager` COM proxy before `CoUninitialize`.
pub fn clear_virtual_desktop_manager_cache() {
    VDM_CACHE.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

pub(super) fn with_virtual_desktop_manager<T>(
    mut op: impl FnMut(&windows::Win32::UI::Shell::IVirtualDesktopManager) -> Option<T>,
) -> Option<T> {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
    VDM_CACHE.with(|cell| {
        if cell.borrow().is_none() {
            let mgr: IVirtualDesktopManager =
                unsafe { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL) }.ok()?;
            *cell.borrow_mut() = Some(mgr);
        }
        let first_attempt = {
            let guard = cell.borrow();
            guard.as_ref().and_then(|mgr| op(mgr))
        };
        if first_attempt.is_some() {
            return first_attempt;
        }
        // Explorer restarts invalidate the old COM stub; re-instantiate once cleanly.
        let fresh: IVirtualDesktopManager =
            unsafe { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL) }.ok()?;
        *cell.borrow_mut() = Some(fresh);
        let guard = cell.borrow();
        guard.as_ref().and_then(|mgr| op(mgr))
    })
}

pub fn is_window_on_current_virtual_desktop(hwnd: HWND) -> Option<bool> {
    with_virtual_desktop_manager(|mgr| unsafe {
        mgr.IsWindowOnCurrentVirtualDesktop(hwnd)
            .ok()
            .map(|b| b.as_bool())
    })
}

pub fn move_window_to_virtual_desktop(hwnd: HWND, desktop_guid: [u8; 16]) -> bool {
    if desktop_guid == [0u8; 16] {
        return false;
    }
    let guid = guid_from_le_bytes(desktop_guid);
    with_virtual_desktop_manager(|mgr| unsafe {
        mgr.MoveWindowToDesktop(hwnd, &guid).ok().map(|()| true)
    })
    .unwrap_or(false)
}

pub fn snap_window_to_monitor_half(hwnd: HWND, mon: &MonitorDesc, left_half: bool) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        IsZoomed, SetWindowPos, ShowWindow, SWP_NOZORDER, SW_RESTORE,
    };
    if hwnd.0.is_null() || !unsafe { IsWindow(hwnd).as_bool() } {
        return false;
    }
    unsafe {
        if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let wa = mon.work_area();
        let wa_w = (wa.right - wa.left).max(100);
        let wa_h = (wa.bottom - wa.top).max(100);
        let half_w = wa_w / 2;
        let x = if left_half { wa.left } else { wa.left + half_w };
        let w = if left_half { half_w } else { wa_w - half_w };
        let ok = SetWindowPos(hwnd, None, x, wa.top, w, wa_h, SWP_NOZORDER).is_ok();
        force_activate_window(hwnd);
        ok
    }
}

pub fn move_window_to_monitor(hwnd: HWND, dst_mon: &MonitorDesc) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        IsZoomed, SetWindowPos, ShowWindow, SWP_NOZORDER, SW_MAXIMIZE, SW_RESTORE,
    };
    if hwnd.0.is_null() || !unsafe { IsWindow(hwnd).as_bool() } {
        return false;
    }
    unsafe {
        let was_zoomed = IsZoomed(hwnd).as_bool();
        if IsIconic(hwnd).as_bool() || was_zoomed {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let mut cur_rc = RECT::default();
        let _ = GetWindowRect(hwnd, &mut cur_rc);
        let wa = dst_mon.work_area();
        let wa_w = (wa.right - wa.left).max(160);
        let wa_h = (wa.bottom - wa.top).max(120);
        let cur_w = (cur_rc.right - cur_rc.left).clamp(320, wa_w);
        let cur_h = (cur_rc.bottom - cur_rc.top).clamp(240, wa_h);
        let nx = wa.left + ((wa_w - cur_w) / 2).max(0);
        let ny = wa.top + ((wa_h - cur_h) / 2).max(0);
        let ok = SetWindowPos(hwnd, None, nx, ny, cur_w, cur_h, SWP_NOZORDER).is_ok();
        if was_zoomed {
            let _ = ShowWindow(hwnd, SW_MAXIMIZE);
        }
        force_activate_window(hwnd);
        ok
    }
}

pub fn switch_virtual_desktop_steps(delta: i32) {
    let steps = delta.unsigned_abs().min(16);
    if steps == 0 {
        return;
    }
    let dir_vk = if delta > 0 {
        VIRTUAL_KEY(0x27) // VK_RIGHT
    } else {
        VIRTUAL_KEY(0x25) // VK_LEFT
    };
    for i in 0..steps {
        send_key_combo(&[VK_CONTROL, VK_LWIN, dir_vk]);
        if i + 1 < steps {
            std::thread::sleep(Duration::from_millis(18));
        }
    }
}

pub fn create_virtual_desktop() {
    send_key_combo(&[VK_CONTROL, VK_LWIN, VK_D]);
}

pub fn close_current_virtual_desktop() {
    send_key_combo(&[VK_CONTROL, VK_LWIN, VIRTUAL_KEY(0x73)]); // VK_F4
}
