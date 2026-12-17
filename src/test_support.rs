use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

/// Initializes COM STA for the current test thread and uninitializes only if
/// `CoInitializeEx` succeeded (`S_OK` or `S_FALSE`).
pub(crate) struct ComStaTestGuard(bool);

impl ComStaTestGuard {
    pub(crate) fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComStaTestGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Unique temporary directory per test invocation, automatically removed on drop.
pub(crate) struct TempTestDir {
    path: PathBuf,
}

impl TempTestDir {
    pub(crate) fn new(prefix: &str) -> Self {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), seq));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create TempTestDir");
        Self { path }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub(crate) fn mon(
    handle: isize,
    left: i32,
    top: i32,
    w: i32,
    h: i32,
    dpi: u32,
    is_primary: bool,
    name: &str,
) -> crate::native::MonitorDesc {
    mon_hz(handle, left, top, w, h, dpi, is_primary, name, 60)
}

pub(crate) fn mon_hz(
    handle: isize,
    left: i32,
    top: i32,
    w: i32,
    h: i32,
    dpi: u32,
    is_primary: bool,
    name: &str,
    refresh_hz: u32,
) -> crate::native::MonitorDesc {
    crate::native::MonitorDesc {
        handle,
        bounds: RECT {
            left,
            top,
            right: left + w,
            bottom: top + h,
        },
        dpi,
        is_primary,
        device_name: name.into(),
        refresh_hz,
    }
}

pub(crate) fn tray_entry(key: &str, exe_name: &str) -> crate::taskbar::tray::TrayIconEntry {
    crate::taskbar::tray::TrayIconEntry {
        key: key.into(),
        stable_id: key.into(),
        owner_hwnd: 100,
        owner_pid: 1000,
        u_id: 1,
        callback_msg: 0,
        hicon: 0,
        hicon_owner: None,
        icon_pixels: None,
        icon_rev: 1,
        tooltip: exe_name.into(),
        exe_name: exe_name.into(),
        exe_path: format!(r"C:\Apps\{exe_name}"),
        guid_str: String::new(),
        hidden: false,
        version: 0,
        show_standard_tip: false,
        attention: Default::default(),
    }
}

pub(crate) fn config_roundtrip(cfg: &crate::config::Config) -> crate::config::Config {
    let toml_str = toml::to_string_pretty(cfg).expect("serialize config");
    toml::from_str(&toml_str).expect("deserialize config")
}
