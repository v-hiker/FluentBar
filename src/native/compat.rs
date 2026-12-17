use std::cell::Cell;
use std::sync::OnceLock;
use std::thread::LocalKey;
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND};
use windows::Win32::Graphics::Dwm::DwmIsCompositionEnabled;
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

use crate::config::BackdropMaterial;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsVersion {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsCapabilities {
    pub version: OsVersion,
    pub is_win11: bool,
    pub supports_immersive_dark_v19: bool,
    pub supports_immersive_dark_v20: bool,
    pub supports_dwm_round_corners: bool,
    pub supports_dwm_system_backdrop: bool,
    pub supports_winrt_host_backdrop: bool,
    pub supports_swca_acrylic: bool,
    pub supports_notify_icon_settings: bool,
    pub uses_win10_session_vd_key: bool,
}

impl OsCapabilities {
    pub const fn from_version(major: u32, minor: u32, build: u32) -> Self {
        const fn at_least_build(major: u32, build: u32, min_b: u32) -> bool {
            major > 10 || (major == 10 && build >= min_b)
        }
        let is_win11 = at_least_build(major, build, 22000);
        Self {
            version: OsVersion { major, minor, build },
            is_win11,
            supports_immersive_dark_v19: at_least_build(major, build, 18362),
            supports_immersive_dark_v20: at_least_build(major, build, 19041),
            supports_dwm_round_corners: at_least_build(major, build, 22000),
            supports_dwm_system_backdrop: at_least_build(major, build, 22621),
            supports_winrt_host_backdrop: at_least_build(major, build, 17763),
            supports_swca_acrylic: at_least_build(major, build, 17134),
            supports_notify_icon_settings: at_least_build(major, build, 22621),
            uses_win10_session_vd_key: !is_win11,
        }
    }
}

#[repr(C)]
#[allow(non_snake_case)]
struct RtlOsVersionInfoW {
    dwOSVersionInfoSize: u32,
    dwMajorVersion: u32,
    dwMinorVersion: u32,
    dwBuildNumber: u32,
    dwPlatformId: u32,
    szCSDVersion: [u16; 128],
}

fn query_rtl_os_version() -> OsVersion {
    type RtlGetVersionFn = unsafe extern "system" fn(*mut RtlOsVersionInfoW) -> i32;
    unsafe {
        let ntdll: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
        let hmod = GetModuleHandleW(PCWSTR(ntdll.as_ptr())).ok();
        if let Some(m) = hmod {
            if let Some(p) = GetProcAddress(m, PCSTR(b"RtlGetVersion\0".as_ptr())) {
                let f: RtlGetVersionFn = std::mem::transmute(p);
                let mut info: RtlOsVersionInfoW = std::mem::zeroed();
                info.dwOSVersionInfoSize = std::mem::size_of::<RtlOsVersionInfoW>() as u32;
                if f(&mut info) == 0 && info.dwMajorVersion > 0 {
                    return OsVersion {
                        major: info.dwMajorVersion,
                        minor: info.dwMinorVersion,
                        build: info.dwBuildNumber,
                    };
                }
            }
        }
    }
    OsVersion {
        major: 10,
        minor: 0,
        build: 22621,
    }
}

static OS_CAPS: OnceLock<OsCapabilities> = OnceLock::new();

pub fn os_capabilities() -> &'static OsCapabilities {
    OS_CAPS.get_or_init(|| {
        let v = query_rtl_os_version();
        OsCapabilities::from_version(v.major, v.minor, v.build)
    })
}

pub fn is_dwm_composition_enabled() -> bool {
    unsafe {
        DwmIsCompositionEnabled()
            .map(|b| b.as_bool())
            .unwrap_or(true)
    }
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut std::ffi::c_void,
    cb_data: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;

fn resolve_set_window_composition_attribute() -> Option<SetWindowCompositionAttributeFn> {
    static FN: OnceLock<Option<usize>> = OnceLock::new();
    let addr = *FN.get_or_init(|| unsafe {
        let u32_w: Vec<u16> = "user32.dll\0".encode_utf16().collect();
        let hmod = GetModuleHandleW(PCWSTR(u32_w.as_ptr())).ok()?;
        let p = GetProcAddress(hmod, PCSTR(b"SetWindowCompositionAttribute\0".as_ptr()))?;
        Some(p as usize)
    });
    addr.map(|a| unsafe { std::mem::transmute(a) })
}

/// Applies Win10 / Win11 21H2 acrylic/blur backdrop fallback via `SetWindowCompositionAttribute`.
pub fn apply_swca_accent(hwnd: HWND, dark: bool, material: BackdropMaterial) {
    let Some(swca) = resolve_set_window_composition_attribute() else {
        return;
    };
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_DISABLED: u32 = 0;
    const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

    let mut policy = match material {
        BackdropMaterial::Solid => AccentPolicy {
            accent_state: ACCENT_DISABLED,
            accent_flags: 0,
            gradient_color: 0,
            animation_id: 0,
        },
        BackdropMaterial::Acrylic
        | BackdropMaterial::LiquidGlass
        | BackdropMaterial::Mica
        | BackdropMaterial::MicaAlt => {
            let state = if os_capabilities().supports_swca_acrylic {
                ACCENT_ENABLE_ACRYLICBLURBEHIND
            } else {
                ACCENT_ENABLE_BLURBEHIND
            };
            // Subtle ABGR tint keeps DirectComposition foreground text crisp on Win10/21H2.
            let tint = if dark { 0x661E_1C1A } else { 0x66F8_F5F2 };
            AccentPolicy {
                accent_state: state,
                accent_flags: 2,
                gradient_color: tint,
                animation_id: 0,
            }
        }
    };
    let mut data = WindowCompositionAttribData {
        attrib: WCA_ACCENT_POLICY,
        pv_data: (&mut policy as *mut AccentPolicy).cast(),
        cb_data: std::mem::size_of::<AccentPolicy>(),
    };
    unsafe {
        let _ = swca(hwnd, &mut data);
    }
}

struct WtsApi {
    register: unsafe extern "system" fn(HWND, u32) -> BOOL,
    unregister: unsafe extern "system" fn(HWND) -> BOOL,
}

fn wts_api() -> Option<&'static WtsApi> {
    static API: OnceLock<Option<WtsApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let dll = windows::core::w!("wtsapi32.dll");
        let hmod = LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let reg = GetProcAddress(hmod, windows::core::s!("WTSRegisterSessionNotification"))?;
        let unreg = GetProcAddress(hmod, windows::core::s!("WTSUnRegisterSessionNotification"))?;
        Some(WtsApi {
            register: std::mem::transmute::<_, unsafe extern "system" fn(HWND, u32) -> BOOL>(reg),
            unregister: std::mem::transmute::<_, unsafe extern "system" fn(HWND) -> BOOL>(unreg),
        })
    })
    .as_ref()
}

pub fn register_wts_session_notification(hwnd: HWND) -> bool {
    const NOTIFY_FOR_THIS_SESSION: u32 = 0;
    let Some(api) = wts_api() else {
        return false;
    };
    unsafe { (api.register)(hwnd, NOTIFY_FOR_THIS_SESSION).as_bool() }
}

pub fn unregister_wts_session_notification(hwnd: HWND) -> bool {
    let Some(api) = wts_api() else {
        return false;
    };
    unsafe { (api.unregister)(hwnd).as_bool() }
}

pub fn allow_uipi_window_message(hwnd: HWND, msg: u32) -> bool {
    type ChangeFilterExFn =
        unsafe extern "system" fn(HWND, u32, u32, *mut std::ffi::c_void) -> BOOL;
    const MSGFLT_ALLOW: u32 = 1;
    if hwnd.0.is_null() || msg == 0 {
        return false;
    }
    unsafe {
        let dll: Vec<u16> = "user32.dll\0".encode_utf16().collect();
        let Ok(hmod) = GetModuleHandleW(PCWSTR(dll.as_ptr())) else {
            return false;
        };
        let Some(p) = GetProcAddress(hmod, PCSTR(b"ChangeWindowMessageFilterEx\0".as_ptr())) else {
            return false;
        };
        let f: ChangeFilterExFn = std::mem::transmute(p);
        f(hwnd, msg, MSGFLT_ALLOW, std::ptr::null_mut()).as_bool()
    }
}

pub fn process_session_id(pid: u32) -> Option<u32> {
    type ProcToSessFn = unsafe extern "system" fn(u32, *mut u32) -> BOOL;
    unsafe {
        let dll: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
        let hmod = GetModuleHandleW(PCWSTR(dll.as_ptr())).ok()?;
        let p = GetProcAddress(hmod, PCSTR(b"ProcessIdToSessionId\0".as_ptr()))?;
        let f: ProcToSessFn = std::mem::transmute(p);
        let mut sid = 0u32;
        if f(pid, &mut sid).as_bool() {
            Some(sid)
        } else {
            None
        }
    }
}

pub fn current_session_id() -> Option<u32> {
    process_session_id(unsafe { windows::Win32::System::Threading::GetCurrentProcessId() })
}

/// Depth-counted thread-local guard preventing synchronous WndProc re-entrancy (`&mut Self` aliasing).
pub struct WndProcGuard {
    depth: &'static LocalKey<Cell<u32>>,
}

impl Drop for WndProcGuard {
    fn drop(&mut self) {
        self.depth.with(|c| c.set(c.get().saturating_sub(1)));
    }
}

/// Unconditionally increments the lock depth around synchronous Win32 window calls inside `&mut self` methods.
pub fn enter_wndproc_lock(depth: &'static LocalKey<Cell<u32>>) -> WndProcGuard {
    depth.with(|c| c.set(c.get().saturating_add(1)));
    WndProcGuard { depth }
}

/// Enters a WndProc body only if no active borrow/WndProc invocation is already running on this thread.
pub fn try_enter_wndproc_lock(depth: &'static LocalKey<Cell<u32>>) -> Option<WndProcGuard> {
    if depth.with(|c| c.get()) > 0 {
        return None;
    }
    depth.with(|c| c.set(1));
    Some(WndProcGuard { depth })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_capabilities_matrix_matches_windows_milestones() {
        let win10_1809 = OsCapabilities::from_version(10, 0, 17763);
        assert!(!win10_1809.is_win11);
        assert!(!win10_1809.supports_immersive_dark_v19);
        assert!(!win10_1809.supports_immersive_dark_v20);
        assert!(!win10_1809.supports_dwm_round_corners);
        assert!(!win10_1809.supports_dwm_system_backdrop);
        assert!(win10_1809.supports_winrt_host_backdrop);
        assert!(win10_1809.supports_swca_acrylic);
        assert!(!win10_1809.supports_notify_icon_settings);
        assert!(win10_1809.uses_win10_session_vd_key);

        let win10_1903 = OsCapabilities::from_version(10, 0, 18362);
        assert!(!win10_1903.is_win11);
        assert!(win10_1903.supports_immersive_dark_v19);
        assert!(!win10_1903.supports_immersive_dark_v20);

        let win10_22h2 = OsCapabilities::from_version(10, 0, 19045);
        assert!(!win10_22h2.is_win11);
        assert!(win10_22h2.supports_immersive_dark_v20);
        assert!(!win10_22h2.supports_dwm_round_corners);
        assert!(!win10_22h2.supports_notify_icon_settings);

        let win11_21h2 = OsCapabilities::from_version(10, 0, 22000);
        assert!(win11_21h2.is_win11);
        assert!(win11_21h2.supports_dwm_round_corners);
        assert!(!win11_21h2.supports_dwm_system_backdrop);
        assert!(!win11_21h2.supports_notify_icon_settings);
        assert!(!win11_21h2.uses_win10_session_vd_key);

        let win11_22h2 = OsCapabilities::from_version(10, 0, 22621);
        assert!(win11_22h2.supports_dwm_system_backdrop);
        assert!(win11_22h2.supports_notify_icon_settings);

        let win11_24h2 = OsCapabilities::from_version(10, 0, 26100);
        assert!(win11_24h2.is_win11);
        assert!(win11_24h2.supports_dwm_round_corners);
        assert!(win11_24h2.supports_dwm_system_backdrop);
        assert!(win11_24h2.supports_notify_icon_settings);
    }

    #[test]
    fn wndproc_lock_blocks_reentry_and_restores_on_drop() {
        thread_local! {
            static TEST_LOCK: Cell<u32> = const { Cell::new(0) };
        }
        {
            let _g1 = enter_wndproc_lock(&TEST_LOCK);
            assert_eq!(TEST_LOCK.with(|c| c.get()), 1);
            assert!(try_enter_wndproc_lock(&TEST_LOCK).is_none());
            {
                let _g2 = enter_wndproc_lock(&TEST_LOCK);
                assert_eq!(TEST_LOCK.with(|c| c.get()), 2);
                assert!(try_enter_wndproc_lock(&TEST_LOCK).is_none());
            }
            assert_eq!(TEST_LOCK.with(|c| c.get()), 1);
        }
        assert_eq!(TEST_LOCK.with(|c| c.get()), 0);
        assert!(try_enter_wndproc_lock(&TEST_LOCK).is_some());
        assert_eq!(TEST_LOCK.with(|c| c.get()), 0);
    }
}
