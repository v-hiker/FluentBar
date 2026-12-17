#![allow(clippy::all)]
use super::*;
use crate::config::SysMonitorLayout;

mod fullscreen_autohide;
mod interaction_menus;
mod layout;
mod overlay_clip;
mod recovery_vertical;

pub(super) fn make_tray_slot(key: &str, stable_id: &str, exe_name: &str) -> TrayIconEntry {
    let mut e = crate::test_support::tray_entry(key, exe_name);
    e.stable_id = stable_id.into();
    e.tooltip = stable_id.into();
    e.exe_path.clear();
    e.owner_pid = 1;
    e
}

pub(super) fn test_live_window(hwnd: isize) -> LiveWindow {
    LiveWindow {
        hwnd,
        pid: 1000,
        process_image: r"C:\App\test.exe".into(),
        process_creation_time: 1,
        title: "Test".into(),
        exe_path: r"C:\App\test.exe".into(),
        exe_name: "test.exe".into(),
        app_user_model_id: None,
        monitor_handle: 1,
        is_active: false,
        is_flashing: false,
    }
}

pub(super) fn test_probe(
    hwnd: isize,
    is_iconic: bool,
    is_fg: bool,
    is_active: bool,
    mru_rank: u64,
) -> AppSlotWindowProbe {
    AppSlotWindowProbe {
        hwnd,
        is_iconic,
        is_fg,
        is_active,
        mru_rank,
    }
}
