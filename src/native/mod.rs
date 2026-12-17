pub mod compat;
pub mod crash_diag;
pub mod displays;
pub mod power;
pub(crate) mod text_input;
pub mod watchdog;
pub use compat::{
    allow_uipi_window_message, current_session_id, enter_wndproc_lock, is_dwm_composition_enabled,
    os_capabilities, register_wts_session_notification, try_enter_wndproc_lock,
    unregister_wts_session_notification,
};

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{Interface, BSTR, PCWSTR, PWSTR, VARIANT};
use windows::Win32::Devices::Display::{
    GetDisplayConfigBufferSizes, QueryDisplayConfig, SetDisplayConfig, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_TOPOLOGY_ID, QDC_DATABASE_CURRENT, SDC_APPLY,
    SDC_TOPOLOGY_CLONE, SDC_TOPOLOGY_EXTEND, SDC_TOPOLOGY_EXTERNAL, SDC_TOPOLOGY_INTERNAL,
};
use windows::Win32::Foundation::{
    CloseHandle, BOOL, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, HANDLE, HWND, LPARAM, LRESULT,
    POINT, RECT, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmFlush, DwmGetWindowAttribute, DwmSetWindowAttribute,
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW,
    DWMWCP_DONOTROUND, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    CreateRoundRectRgn, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW,
    MonitorFromRect, MonitorFromWindow, SetWindowRgn, DEVMODEW, ENUM_CURRENT_SETTINGS, HDC,
    HMONITOR, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, IServiceProvider,
    CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_SZ,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, CreateEventW, GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId,
    OpenProcess, QueryFullProcessImageNameW, SetEvent, SetThreadPriority, WaitForSingleObject,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CAPITAL, VK_CONTROL, VK_D, VK_DOWN, VK_ESCAPE, VK_KANA,
    VK_KANJI, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_R, VK_RCONTROL,
    VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_T, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{
    IShellDispatch2, IShellFolderViewDual, IShellWindows, SHAppBarMessage, ShellExecuteW,
    ShellWindows, Shell_NotifyIconW, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETSTATE,
    ABM_NEW, ABM_QUERYPOS,
    ABM_REMOVE, ABM_SETSTATE, ABM_SETPOS, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA, NIF_ICON,
    NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NOTIFYICONDATAW, NOTIFYICON_VERSION_4, SID_STopLevelBrowser,
    SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, CallNextHookEx, ChangeWindowMessageFilterEx,
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, EnumWindows, FindWindowExW,
    FindWindowW, GetAncestor, GetClassNameW, GetDesktopWindow, GetForegroundWindow,
    GetLastActivePopup, GetMessageW, GetParent, GetShellWindow, GetTopWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsChild, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible,
    IsZoomed, MsgWaitForMultipleObjectsEx, PeekMessageW,
    PostMessageW, PostThreadMessageW, RegisterClassW, RegisterWindowMessageW, SendMessageTimeoutW,
    SendNotifyMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW,
    ShowWindowAsync, SwitchToThisWindow, UnhookWindowsHookEx, ASFW_ANY, CREATESTRUCTW,
    EVENT_OBJECT_SHOW, GA_ROOT, GA_ROOTOWNER, GWLP_USERDATA, GWL_EXSTYLE, GWL_STYLE, GW_HWNDNEXT,
    GW_OWNER, HICON, HWND_BOTTOM, HWND_BROADCAST, HWND_TOP, HWND_TOPMOST, KBDLLHOOKSTRUCT, MSG,
    MSGFLT_ALLOW, MWMO_INPUTAVAILABLE, OBJID_WINDOW, PM_NOREMOVE, QS_SENDMESSAGE, SC_MINIMIZE,
    SMTO_ABORTIFHUNG, SWP_ASYNCWINDOWPOS,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_FORCEMINIMIZE, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL,
    WH_KEYBOARD_LL, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
    WM_CONTEXTMENU, WM_COPYDATA, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NCCREATE, WM_NCDESTROY,
    WM_QUIT, WM_RBUTTONUP, WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_USER, WNDCLASSW,
    WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZE,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

use crate::config::{BackdropMaterial, BarEdge, BarStyle, HotkeyBinding, HotkeyConfig};

pub const WM_APP_STATE_UPDATED: u32 = WM_APP + 10;
pub const WM_APP_TOGGLE_QS: u32 = WM_APP + 11;
pub const WM_APP_TOGGLE_START: u32 = WM_APP + 12;
pub const WM_APP_TOGGLE_LAUNCHER: u32 = WM_APP + 13;
pub const WM_APP_EMERGENCY_RESTORE: u32 = WM_APP + 14;
pub const WM_APP_TRAY_UPDATED: u32 = WM_APP + 15;
pub const WM_APP_INDEX_UPDATED: u32 = WM_APP + 16;
pub const WM_APP_CONFIG_CHANGED: u32 = WM_APP + 17;
pub const WM_APP_BAR_CB: u32 = WM_APP + 18;
pub const WM_APP_FG_CHANGED: u32 = WM_APP + 19;
pub const WM_APP_UNHOOK_NATIVE: u32 = WM_APP + 20;
pub const WM_APP_WIN_KEY_WAKE: u32 = WM_APP + 25;
pub const WM_APP_OPEN_SETTINGS: u32 = WM_APP + 26;
pub const WM_APP_SELF_TRAY_MENU: u32 = WM_APP + 27;
const WM_APP_SELF_TRAY_CB: u32 = WM_APP + 28;
pub const WM_APP_TOGGLE_SEARCH: u32 = WM_APP + 29;
pub const WM_APP_TOGGLE_TASK_VIEW: u32 = WM_APP + 30;
pub const WM_APP_HANDOFF_QUIT: u32 = WM_APP + 32;
pub const WM_APP_UPDATE_READY: u32 = WM_APP + 42;
pub const WM_APP_TOGGLE_NOTIFICATIONS: u32 = WM_APP + 43;
pub const WM_APP_IME_SWITCH_STEP: u32 = WM_APP + 44;
pub const WM_APP_IME_SWITCH_COMMIT: u32 = WM_APP + 45;
pub const WM_APP_IME_SWITCH_CANCEL: u32 = WM_APP + 46;
pub const WM_APP_IME_UPDATED: u32 = WM_APP + 47;
pub const WM_APP_IME_RESTART_READY: u32 = WM_APP + 48;
pub const WM_APP_START_PINS_UPDATED: u32 = WM_APP + 50;
pub const WM_APP_FOCUS_TASKBAR: u32 = WM_APP + 0x628;

static WIN_WAKE_ON_KEY: AtomicBool = AtomicBool::new(false);

pub fn set_win_key_wake_enabled(enabled: bool) -> bool {
    WIN_WAKE_ON_KEY.swap(enabled, Ordering::SeqCst)
}

static NATIVE_HIDDEN: AtomicBool = AtomicBool::new(false);
static NATIVE_PREV_STATE: AtomicI32 = AtomicI32::new(-1);
static APPBAR_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static APPBAR_EXPLORER_PID: AtomicU32 = AtomicU32::new(0);
static MAIN_HWND_RAW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static LAST_SHELL_TRAY: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static NATIVE_HIDE_HOOK: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static NATIVE_HOOK_TID: AtomicU32 = AtomicU32::new(0);
static WATCHED_EXPLORER_PID: AtomicU32 = AtomicU32::new(0);
static HOTKEY_RESYNC_NEEDED: AtomicBool = AtomicBool::new(false);
static EMERGENCY_RESTORE_SIGNALED: AtomicBool = AtomicBool::new(false);
static TRACKED_NATIVE_TASKBARS: [AtomicIsize; 8] = [const { AtomicIsize::new(0) }; 8];

fn sync_tracked_native_taskbars(snap: &[(isize, bool)]) {
    let mut slot = 0usize;
    for &(raw, was_vis) in snap {
        if was_vis && raw != 0 && slot < TRACKED_NATIVE_TASKBARS.len() {
            TRACKED_NATIVE_TASKBARS[slot].store(raw, Ordering::Relaxed);
            slot += 1;
        }
    }
    while slot < TRACKED_NATIVE_TASKBARS.len() {
        TRACKED_NATIVE_TASKBARS[slot].store(0, Ordering::Relaxed);
        slot += 1;
    }
}

pub fn init_emergency_restore_event() -> Option<HANDLE> {
    // Existing releases signal this same event during a taskbar handoff.
    let name = to_wide("Local\\FluentBar_EmergencyRestore");
    unsafe {
        let h = CreateEventW(None, true, false, PCWSTR(name.as_ptr())).ok()?;
        if WaitForSingleObject(h, 0) == WAIT_OBJECT_0 {
            EMERGENCY_RESTORE_SIGNALED.store(true, Ordering::SeqCst);
        }
        Some(h)
    }
}

pub fn is_emergency_restore_signaled(ev: Option<HANDLE>) -> bool {
    if EMERGENCY_RESTORE_SIGNALED.load(Ordering::Acquire) {
        return true;
    }
    if let Some(h) = ev {
        if unsafe { WaitForSingleObject(h, 0) == WAIT_OBJECT_0 } {
            EMERGENCY_RESTORE_SIGNALED.store(true, Ordering::SeqCst);
            return true;
        }
    }
    false
}

pub fn close_handle_safe(h: HANDLE) {
    if !h.0.is_null() {
        unsafe {
            let _ = CloseHandle(h);
        }
    }
}

struct HookThreadState {
    tid: std::sync::Arc<AtomicU32>,
    cancel: std::sync::Arc<AtomicBool>,
    active: std::sync::Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

static HOOK_STATE: Mutex<Option<HookThreadState>> = Mutex::new(None);

struct ReshowGuard {
    stamps: VecDeque<Instant>,
    backoff_until: Option<Instant>,
}

static RESHOW_GUARD: Mutex<ReshowGuard> = Mutex::new(ReshowGuard {
    stamps: VecDeque::new(),
    backoff_until: None,
});

fn reset_reshow_guard() {
    if let Ok(mut g) = RESHOW_GUARD.lock() {
        g.stamps.clear();
        g.backoff_until = None;
    }
}

fn reshow_guard_allow_hide() -> bool {
    let now = Instant::now();
    let Ok(mut g) = RESHOW_GUARD.lock() else {
        return true;
    };
    if let Some(until) = g.backoff_until {
        if now < until {
            return false;
        }
        g.backoff_until = None;
        g.stamps.clear();
    }
    while let Some(&front) = g.stamps.front() {
        if now.duration_since(front) > Duration::from_secs(1) {
            g.stamps.pop_front();
        } else {
            break;
        }
    }
    g.stamps.push_back(now);
    if g.stamps.len() > 12 {
        g.backoff_until = Some(now + Duration::from_secs(2));
        return false;
    }
    true
}

pub fn explorer_shell_pid() -> u32 {
    unsafe {
        let shell = GetShellWindow();
        if !shell.0.is_null() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(shell, Some(&mut pid));
            if pid != 0 {
                return pid;
            }
        }
        if let Some(tray) = find_explorer_shell_tray() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(tray, Some(&mut pid));
            return pid;
        }
    }
    0
}

unsafe extern "system" fn native_tray_show_hook(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _tid: u32,
    _time: u32,
) {
    if !NATIVE_HIDDEN.load(Ordering::Relaxed)
        || id_object != OBJID_WINDOW.0
        || id_child != 0
        || hwnd.0.is_null()
        || is_our_window(hwnd)
    {
        return;
    }
    let mut cls = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut cls);
    if len <= 0 {
        return;
    }
    let cname = String::from_utf16_lossy(&cls[..len as usize]);
    if (cname == "Shell_TrayWnd" || cname == "Shell_SecondaryTrayWnd")
        && IsWindowVisible(hwnd).as_bool()
        && reshow_guard_allow_hide()
    {
        record_and_hide_native_taskbar(hwnd);
    }
}

pub fn install_native_taskbar_watcher() {
    let pid = explorer_shell_pid();
    if pid == 0 {
        return;
    }
    let prev_pid = WATCHED_EXPLORER_PID.load(Ordering::SeqCst);
    let prev_hook = NATIVE_HIDE_HOOK.load(Ordering::SeqCst);
    if prev_pid == pid && prev_hook != 0 {
        return;
    }
    uninstall_native_taskbar_watcher();
    unsafe {
        let hook = SetWinEventHook(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_SHOW,
            None,
            Some(native_tray_show_hook),
            pid,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if !hook.0.is_null() {
            NATIVE_HIDE_HOOK.store(hook.0 as isize, Ordering::SeqCst);
            NATIVE_HOOK_TID.store(GetCurrentThreadId(), Ordering::SeqCst);
            WATCHED_EXPLORER_PID.store(pid, Ordering::SeqCst);
        }
    }
}

pub fn uninstall_native_taskbar_watcher() {
    let cur = NATIVE_HIDE_HOOK.load(Ordering::SeqCst);
    if cur == 0 {
        WATCHED_EXPLORER_PID.store(0, Ordering::SeqCst);
        NATIVE_HOOK_TID.store(0, Ordering::SeqCst);
        return;
    }
    let owner_tid = NATIVE_HOOK_TID.load(Ordering::SeqCst);
    let cur_tid = unsafe { GetCurrentThreadId() };
    if owner_tid == 0 || owner_tid == cur_tid {
        unsafe {
            if UnhookWinEvent(HWINEVENTHOOK(cur as *mut _)).as_bool() {
                NATIVE_HIDE_HOOK.store(0, Ordering::SeqCst);
                NATIVE_HOOK_TID.store(0, Ordering::SeqCst);
                WATCHED_EXPLORER_PID.store(0, Ordering::SeqCst);
            }
        }
    } else {
        let target = HWND(MAIN_HWND_RAW.load(Ordering::Relaxed) as *mut _);
        if !target.0.is_null() {
            unsafe {
                let _ = PostMessageW(target, WM_APP_UNHOOK_NATIVE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn record_and_hide_native_taskbar(hwnd: HWND) {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return;
        }
        if let Ok(mut g) = NATIVE_PREV_VISIBLE.lock() {
            let raw = hwnd.0 as isize;
            if !g.iter().any(|&(h, _)| h == raw) {
                g.push((raw, true));
            }
        }
        let _ = ShowWindowAsync(hwnd, SW_HIDE);
    }
}

pub fn enforce_native_taskbar_hidden() {
    if !NATIVE_HIDDEN.load(Ordering::Relaxed) || EMERGENCY_RESTORE_SIGNALED.load(Ordering::Acquire) {
        return;
    }
    install_native_taskbar_watcher();
    // Scheduled checks also recover windows whose show events were rate-limited.
    for h in find_native_taskbars() {
        record_and_hide_native_taskbar(h);
    }
}
static HOOK_CFG: Mutex<HotkeyConfig> = Mutex::new(HotkeyConfig {
    intercept_win_a: false,
    intercept_win_n: false,
    intercept_win_space: false,
    intercept_win_s: false,
    intercept_win_tab: false,
    intercept_win_key: false,
    emergency_restore_hotkey: false,
    launcher_hotkey: None,
    qs_hotkey: None,
});

const HOOK_FLAG_WIN_A: u32 = 1 << 0;
const HOOK_FLAG_WIN_N: u32 = 1 << 1;
const HOOK_FLAG_WIN_SPACE: u32 = 1 << 2;
const HOOK_FLAG_WIN_KEY: u32 = 1 << 3;
const HOOK_FLAG_WIN_S: u32 = 1 << 4;
const HOOK_FLAG_WIN_TAB: u32 = 1 << 5;
const HOOK_FLAG_EMERGENCY: u32 = 1 << 6;

static HOOK_FLAGS: AtomicU32 = AtomicU32::new(0);
static QS_HOTKEY_PACKED: AtomicU64 = AtomicU64::new(0);
static LAUNCHER_HOTKEY_PACKED: AtomicU64 = AtomicU64::new(0);
static HOOK_THREAD_ACTIVE: AtomicBool = AtomicBool::new(false);

pub(crate) fn pack_hotkey_binding(b: Option<HotkeyBinding>) -> u64 {
    let Some(b) = b else {
        return 0;
    };
    1u64 | ((b.ctrl as u64) << 1)
        | ((b.alt as u64) << 2)
        | ((b.shift as u64) << 3)
        | ((b.win as u64) << 4)
        | ((b.vk as u64) << 16)
}

pub(crate) fn unpack_hotkey_binding(v: u64) -> Option<HotkeyBinding> {
    if (v & 1) == 0 {
        return None;
    }
    Some(HotkeyBinding {
        ctrl: (v & (1 << 1)) != 0,
        alt: (v & (1 << 2)) != 0,
        shift: (v & (1 << 3)) != 0,
        win: (v & (1 << 4)) != 0,
        vk: ((v >> 16) & 0xFFFF) as u16,
    })
}

fn sync_hook_atomics(cfg: &HotkeyConfig) {
    let flags = (u32::from(cfg.intercept_win_a) * HOOK_FLAG_WIN_A)
        | (u32::from(cfg.intercept_win_n) * HOOK_FLAG_WIN_N)
        | (u32::from(cfg.intercept_win_space) * HOOK_FLAG_WIN_SPACE)
        | (u32::from(cfg.intercept_win_key) * HOOK_FLAG_WIN_KEY)
        | (u32::from(cfg.intercept_win_s) * HOOK_FLAG_WIN_S)
        | (u32::from(cfg.intercept_win_tab) * HOOK_FLAG_WIN_TAB)
        | (u32::from(cfg.emergency_restore_hotkey) * HOOK_FLAG_EMERGENCY);
    HOOK_FLAGS.store(flags, Ordering::Release);
    QS_HOTKEY_PACKED.store(pack_hotkey_binding(cfg.qs_hotkey), Ordering::Release);
    LAUNCHER_HOTKEY_PACKED.store(pack_hotkey_binding(cfg.launcher_hotkey), Ordering::Release);
}

pub fn is_global_hotkey_hook_active() -> bool {
    HOOK_THREAD_ACTIVE.load(Ordering::Acquire)
}

#[derive(Debug, Clone, Default)]
pub struct MonitorDesc {
    pub handle: isize,
    pub bounds: RECT,
    pub dpi: u32,
    pub is_primary: bool,
    pub device_name: String,
    pub refresh_hz: u32,
}

impl MonitorDesc {
    pub fn scale(&self) -> f32 {
        (self.dpi as f32 / 96.0).max(1.0)
    }

    pub fn width_px(&self) -> i32 {
        self.bounds.right - self.bounds.left
    }

    pub fn height_px(&self) -> i32 {
        self.bounds.bottom - self.bounds.top
    }

    /// Returns Windows desktop work area (`rcWork`) for this monitor, falling back to `bounds`.
    pub fn work_area(&self) -> RECT {
        if self.handle != 0 {
            unsafe {
                let mut mi = MONITORINFOEXW::default();
                mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
                if GetMonitorInfoW(HMONITOR(self.handle as *mut _), &mut mi as *mut _ as *mut _)
                    .as_bool()
                {
                    return mi.monitorInfo.rcWork;
                }
            }
        }
        self.bounds
    }
}

/// Converts a display refresh rate in Hz into an adaptive timer interval in milliseconds.
#[inline]
pub fn frame_interval_ms(hz: u32) -> u32 {
    (1000.0 / hz.clamp(30, 500) as f32).floor().max(2.0) as u32
}

/// Queries the maximum current display refresh rate across all connected monitors.
pub fn max_display_refresh_hz() -> u32 {
    enumerate_monitors()
        .into_iter()
        .map(|m| m.refresh_hz)
        .max()
        .unwrap_or(60)
        .clamp(30, 500)
}

unsafe fn query_device_refresh_hz(device_name_utf16: &[u16]) -> u32 {
    let mut dm = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    if EnumDisplaySettingsW(
        PCWSTR(device_name_utf16.as_ptr()),
        ENUM_CURRENT_SETTINGS,
        &mut dm,
    )
    .as_bool()
        && dm.dmDisplayFrequency > 1
    {
        dm.dmDisplayFrequency.clamp(30, 500)
    } else {
        60
    }
}

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn init_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

static SYSTEM_DARK_MODE_CACHE: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(2);

fn query_system_dark_mode_registry() -> bool {
    const SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
    let sub = to_wide(SUBKEY);
    let val = to_wide("AppsUseLightTheme");
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return true;
        }
        let mut data: u32 = 0;
        let mut sz = std::mem::size_of::<u32>() as u32;
        let mut ty = REG_DWORD;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val.as_ptr()),
            None,
            Some(&mut ty),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok {
            data == 0
        } else {
            true
        }
    }
}

pub fn refresh_system_dark_mode() -> bool {
    let dark = query_system_dark_mode_registry();
    SYSTEM_DARK_MODE_CACHE.store(
        if dark { 1 } else { 0 },
        std::sync::atomic::Ordering::Relaxed,
    );
    dark
}

pub fn detect_system_dark_mode() -> bool {
    let v = SYSTEM_DARK_MODE_CACHE.load(std::sync::atomic::Ordering::Relaxed);
    if v <= 1 {
        v == 1
    } else {
        refresh_system_dark_mode()
    }
}

pub fn enumerate_monitors() -> Vec<MonitorDesc> {
    let mut list: Vec<MonitorDesc> = Vec::new();
    unsafe extern "system" fn cb(hmon: HMONITOR, _hdc: HDC, _rc: *mut RECT, data: LPARAM) -> BOOL {
        let out = &mut *(data.0 as *mut Vec<MonitorDesc>);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut mi as *mut _ as *mut _).as_bool() {
            let mut dx = 96u32;
            let mut dy = 96u32;
            let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let len = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
            let device_name = String::from_utf16_lossy(&mi.szDevice[..len]);
            let refresh_hz = query_device_refresh_hz(&mi.szDevice);
            out.push(MonitorDesc {
                handle: hmon.0 as isize,
                bounds: mi.monitorInfo.rcMonitor,
                dpi: dx.max(96),
                is_primary: (mi.monitorInfo.dwFlags & 1) != 0,
                device_name,
                refresh_hz,
            });
        }
        BOOL(1)
    }

    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(cb),
            LPARAM(&mut list as *mut Vec<MonitorDesc> as isize),
        );
    }
    list.sort_by_key(|m| (!m.is_primary, m.bounds.left, m.bounds.top));
    list
}

/// Extends DWM glass frame across the entire window and applies OS-appropriate material attributes.
pub fn apply_window_material(hwnd: HWND, dark: bool, material: BackdropMaterial, round: bool) {
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    let caps = os_capabilities();
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        let host_off = BOOL::from(false);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            &host_off as *const _ as *const _,
            std::mem::size_of_val(&host_off) as u32,
        );
        let _ = SetWindowRgn(hwnd, None, true);

        let dark_val: BOOL = BOOL::from(dark);
        if caps.supports_immersive_dark_v20 {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        } else if caps.supports_immersive_dark_v19 {
            let _ = DwmSetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(19),
                &dark_val as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        }

        if caps.supports_dwm_system_backdrop {
            let backdrop = match material {
                BackdropMaterial::LiquidGlass | BackdropMaterial::Acrylic => DWMSBT_TRANSIENTWINDOW,
                BackdropMaterial::Mica => DWMSBT_MAINWINDOW,
                BackdropMaterial::MicaAlt => DWMSBT_TABBEDWINDOW,
                BackdropMaterial::Solid => DWMSBT_NONE,
            };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const _ as *const _,
                std::mem::size_of_val(&backdrop) as u32,
            );
        } else {
            compat::apply_swca_accent(hwnd, dark, material);
        }

        if caps.supports_dwm_round_corners {
            let corner = if round { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of_val(&corner) as u32,
            );
        }

        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

fn is_explorer_shell_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() || is_our_window(hwnd) {
        return false;
    }
    unsafe {
        let mut title = [0u16; 64];
        let tlen = GetWindowTextW(hwnd, &mut title);
        if tlen > 0 && String::from_utf16_lossy(&title[..tlen as usize]) == "FluentBarTrayProxy" {
            return false;
        }
        let mut wpid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut wpid));
        if wpid == 0 {
            return false;
        }
        let shell_hwnd = GetShellWindow();
        if !shell_hwnd.0.is_null() {
            let mut spid = 0u32;
            GetWindowThreadProcessId(shell_hwnd, Some(&mut spid));
            if spid != 0 {
                return wpid == spid;
            }
        }
        window_exe_name(hwnd).as_deref() == Some("explorer.exe")
    }
}

pub fn find_explorer_shell_tray() -> Option<HWND> {
    unsafe {
        let cls = to_wide("Shell_TrayWnd");
        let mut cur = HWND::default();
        loop {
            cur = FindWindowExW(HWND::default(), cur, PCWSTR(cls.as_ptr()), PCWSTR::null())
                .unwrap_or_default();
            if cur.0.is_null() {
                break;
            }
            if is_explorer_shell_window(cur) {
                LAST_SHELL_TRAY.store(cur.0 as isize, Ordering::SeqCst);
                return Some(cur);
            }
        }
        let cached = LAST_SHELL_TRAY.load(Ordering::SeqCst);
        if cached != 0 {
            let h = HWND(cached as *mut _);
            if IsWindow(h).as_bool() && is_explorer_shell_window(h) {
                return Some(h);
            }
        }
    }
    None
}

fn explorer_tray_pid(tray: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(tray, Some(&mut pid)) };
    pid
}

unsafe fn has_reachable_explorer_shell_tray() -> bool {
    if find_explorer_shell_tray().is_none() {
        return false;
    }
    let cls = to_wide("Shell_TrayWnd");
    let top = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
    !top.0.is_null() && !is_our_window(top)
}

pub(crate) fn find_native_taskbars() -> Vec<HWND> {
    let mut hwnds = Vec::new();
    unsafe {
        let primary_cls = to_wide("Shell_TrayWnd");
        let mut cur = HWND::default();
        loop {
            cur = FindWindowExW(HWND::default(), cur, PCWSTR(primary_cls.as_ptr()), PCWSTR::null())
                .unwrap_or_default();
            if cur.0.is_null() {
                break;
            }
            if is_explorer_shell_window(cur) {
                LAST_SHELL_TRAY.store(cur.0 as isize, Ordering::SeqCst);
                hwnds.push(cur);
            }
        }
        let sec_cls = to_wide("Shell_SecondaryTrayWnd");
        let mut scur = HWND::default();
        loop {
            scur = FindWindowExW(HWND::default(), scur, PCWSTR(sec_cls.as_ptr()), PCWSTR::null())
                .unwrap_or_default();
            if scur.0.is_null() {
                break;
            }
            if is_explorer_shell_window(scur) {
                hwnds.push(scur);
            }
        }
    }
    hwnds
}

pub fn native_taskbar_preview_area(mon: &MonitorDesc) -> RECT {
    let work_area = mon.work_area();
    for hwnd in find_native_taskbars() {
        unsafe {
            if MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize != mon.handle {
                continue;
            }
            let mut taskbar = RECT::default();
            if GetWindowRect(hwnd, &mut taskbar).is_ok() {
                return reserve_native_taskbar_space(mon.bounds, work_area, taskbar);
            }
        }
    }
    work_area
}

fn reserve_native_taskbar_space(bounds: RECT, mut work_area: RECT, taskbar: RECT) -> RECT {
    let width = taskbar.right - taskbar.left;
    let height = taskbar.bottom - taskbar.top;
    if width <= 0 || height <= 0 {
        return work_area;
    }

    // An auto-hidden taskbar may slide out of the work area without reserving its full thickness.
    if width >= height {
        if taskbar.top + height / 2 < bounds.top + (bounds.bottom - bounds.top) / 2 {
            work_area.top = work_area.top.max(bounds.top + height);
        } else {
            work_area.bottom = work_area.bottom.min(bounds.bottom - height);
        }
    } else if taskbar.left + width / 2 < bounds.left + (bounds.right - bounds.left) / 2 {
        work_area.left = work_area.left.max(bounds.left + width);
    } else {
        work_area.right = work_area.right.min(bounds.right - width);
    }
    work_area
}

pub fn monitor_bounds_for_rect(rc: RECT) -> RECT {
    unsafe {
        let hmon = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
        if !hmon.0.is_null() {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool()
                && mi.rcMonitor.right > mi.rcMonitor.left
                && mi.rcMonitor.bottom > mi.rcMonitor.top
            {
                return mi.rcMonitor;
            }
        }
    }
    rc
}

fn is_our_window(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid == windows::Win32::System::Threading::GetCurrentProcessId()
    }
}

unsafe fn is_our_chrome_window(hwnd: HWND) -> bool {
    is_our_window(hwnd) && win_class_str(hwnd) != "FluentBarSettingsV3"
}

pub fn find_our_shell_tray() -> Option<HWND> {
    unsafe {
        let cls = to_wide("Shell_TrayWnd");
        let mut cur = HWND::default();
        loop {
            cur = FindWindowExW(HWND::default(), cur, PCWSTR(cls.as_ptr()), PCWSTR::null())
                .unwrap_or_default();
            if cur.0.is_null() {
                break;
            }
            if is_our_window(cur) {
                return Some(cur);
            }
        }
    }
    None
}

#[repr(C)]
struct AppBarData32 {
    cb_size: u32,
    hwnd: u32,
    u_callback_message: u32,
    u_edge: u32,
    rc: RECT,
    l_param: i64,
}

#[repr(C)]
struct AppBarMessage32 {
    abd: AppBarData32,
    dw_message: u32,
    _pad1: u32,
    h_shared_memory: u64,
    dw_source_process_id: u32,
    _pad2: u32,
}

const _: () = assert!(
    std::mem::size_of::<AppBarData32>() == 40 && std::mem::size_of::<AppBarMessage32>() == 64
);

fn send_explorer_appbar_state(dw_message: u32, l_param: i64) -> Option<usize> {
    let tray = find_explorer_shell_tray()?;
    let mut tray_pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(tray, Some(&mut tray_pid));
    }
    let src_pid = if tray_pid != 0 {
        tray_pid
    } else {
        unsafe { GetCurrentProcessId() }
    };
    let msg = AppBarMessage32 {
        abd: AppBarData32 {
            cb_size: std::mem::size_of::<AppBarData32>() as u32,
            hwnd: tray.0 as usize as u32,
            u_callback_message: 0,
            u_edge: 0,
            rc: RECT::default(),
            l_param,
        },
        dw_message,
        _pad1: 0,
        h_shared_memory: 0,
        dw_source_process_id: src_pid,
        _pad2: 0,
    };
    let cds = COPYDATASTRUCT {
        dwData: 0,
        cbData: std::mem::size_of::<AppBarMessage32>() as u32,
        lpData: &msg as *const _ as *mut _,
    };
    let mut res = 0usize;
    let ok = unsafe {
        SendMessageTimeoutW(
            tray,
            WM_COPYDATA,
            WPARAM(tray.0 as usize),
            LPARAM(&cds as *const _ as isize),
            SMTO_ABORTIFHUNG,
            1200,
            Some(&mut res),
        )
    };
    if ok.0 != 0 {
        Some(res)
    } else {
        None
    }
}

fn with_proxy_aside<F: FnOnce() -> R, R>(f: F) -> R {
    unsafe {
        let cls = to_wide("Shell_TrayWnd");
        let first = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
        let aside = if !first.0.is_null() && is_our_window(first) {
            let _ = SetWindowPos(
                first,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
            Some(first)
        } else {
            None
        };
        let out = f();
        if let Some(proxy) = aside {
            if !is_screenshot_overlay_active() {
                let _ = SetWindowPos(
                    proxy,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
        out
    }
}

struct SharedWin32Event(HANDLE);

// Event waits and signaling are supported across threads. The Arc keeps the handle
// open through both the wait and the worker's final signal, including after a timeout.
unsafe impl Send for SharedWin32Event {}
unsafe impl Sync for SharedWin32Event {}

impl Drop for SharedWin32Event {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

struct SignalOnDrop(Arc<SharedWin32Event>);

impl Drop for SignalOnDrop {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(self.0.0) };
    }
}

fn run_bounded_appbar_op<T: Send + 'static, F: FnOnce() -> T + Send + 'static>(
    thread_name: &str,
    timeout_ms: u64,
    work: F,
) -> Option<T> {
    let deadline = Instant::now().checked_add(Duration::from_millis(timeout_ms))?;
    let ev = Arc::new(SharedWin32Event(
        unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok()?,
    ));
    let worker_ev = Arc::clone(&ev);
    let (tx, rx) = std::sync::mpsc::sync_channel::<T>(1);
    let _ = std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || {
            let _signal = SignalOnDrop(worker_ev);
            let _ = tx.send(work());
        })
        .ok()?;

    loop {
        if let Ok(val) = rx.try_recv() {
            return Some(val);
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return rx.try_recv().ok();
        }
        let rem_ms = rem.as_nanos().div_ceil(1_000_000).min(u128::from(u32::MAX - 1)) as u32;
        let wait_res = unsafe {
            MsgWaitForMultipleObjectsEx(Some(&[ev.0]), rem_ms, QS_SENDMESSAGE, MWMO_INPUTAVAILABLE)
        };
        if wait_res == WAIT_OBJECT_0 || wait_res == WAIT_TIMEOUT {
            return rx.try_recv().ok();
        }
        if wait_res.0 == WAIT_OBJECT_0.0 + 1 {
            // Let Win32 deliver inbound sent messages while leaving posted messages queued.
            unsafe {
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);
            }
        } else {
            return rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok();
        }
    }
}

unsafe fn sh_appbar_msg_bounded(msg: u32, tray: HWND, lparam: isize, timeout_ms: u64) -> Option<usize> {
    let raw = tray.0 as isize;
    if !has_reachable_explorer_shell_tray() {
        return None;
    }
    run_bounded_appbar_op("batten-appbar-msg", timeout_ms, move || {
        if !has_reachable_explorer_shell_tray() {
            return None;
        }
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: HWND(raw as *mut _),
            lParam: LPARAM(lparam),
            ..Default::default()
        };
        Some(SHAppBarMessage(msg, &mut abd))
    })
    .flatten()
}

static NATIVE_PREV_VISIBLE: Mutex<Vec<(isize, bool)>> = Mutex::new(Vec::new());
static NATIVE_ORIG_RESERVED: Mutex<Option<(BarEdge, i32)>> = Mutex::new(None);
static APPBAR_LAST_SPEC: Mutex<Option<(isize, BarEdge, RECT)>> = Mutex::new(None);
static LAST_TAKEOVER_ERROR: Mutex<Option<String>> = Mutex::new(None);

fn set_last_takeover_error(msg: Option<String>) {
    if let Ok(mut g) = LAST_TAKEOVER_ERROR.lock() {
        *g = msg;
    }
}

pub fn last_takeover_error() -> Option<String> {
    LAST_TAKEOVER_ERROR
        .lock()
        .ok()
        .and_then(|g| g.clone())
}

fn query_explorer_autohide_state(tray: HWND) -> Option<i32> {
    find_explorer_shell_tray()?;
    if find_our_shell_tray().is_none() {
        unsafe { sh_appbar_msg_bounded(ABM_GETSTATE, tray, 0, 600).map(|v| v as i32) }
            .or_else(|| send_explorer_appbar_state(ABM_GETSTATE, 0).map(|v| v as i32))
    } else {
        send_explorer_appbar_state(ABM_GETSTATE, 0)
            .map(|v| v as i32)
            .or_else(|| {
                with_proxy_aside(|| unsafe {
                    sh_appbar_msg_bounded(ABM_GETSTATE, tray, 0, 600).map(|v| v as i32)
                })
            })
    }
}

fn write_explorer_autohide_state(tray: HWND, val: i32) -> bool {
    if find_explorer_shell_tray().is_none() {
        return false;
    }
    if find_our_shell_tray().is_none() {
        let primary = unsafe { sh_appbar_msg_bounded(ABM_SETSTATE, tray, val as isize, 800) };
        if matches!(primary, Some(v) if v != 0) {
            return true;
        }
        let fallback = send_explorer_appbar_state(ABM_SETSTATE, val as i64);
        primary.is_some() || fallback.is_some()
    } else {
        let primary = send_explorer_appbar_state(ABM_SETSTATE, val as i64);
        if matches!(primary, Some(v) if v != 0) {
            return true;
        }
        let fallback = with_proxy_aside(|| unsafe {
            sh_appbar_msg_bounded(ABM_SETSTATE, tray, val as isize, 800)
        });
        primary.is_some() || fallback.is_some()
    }
}

fn wait_explorer_autohide_state(tray: HWND, want_auto: bool) -> (bool, Option<i32>) {
    let mut last_rb = None;
    for attempt in 0..6 {
        last_rb = query_explorer_autohide_state(tray);
        if last_rb
            .map(|rb| ((rb & ABS_AUTOHIDE as i32) != 0) == want_auto)
            .unwrap_or(false)
        {
            return (true, last_rb);
        }
        if attempt + 1 < 6 {
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    (false, last_rb)
}

pub fn set_native_taskbar_autohide(enable: bool) -> bool {
    let Some(tray) = find_explorer_shell_tray() else {
        if enable {
            set_last_takeover_error(Some("explorer_shell_tray_not_found".to_string()));
        }
        return false;
    };
    if enable {
        let mut recorded_prev = false;
        let prev_val = if NATIVE_PREV_STATE.load(Ordering::SeqCst) == -1 {
            let cur = if let Some(journal) = watchdog::read_recovery_journal() {
                journal.prev_autohide_state
            } else {
                let Some(q) = query_explorer_autohide_state(tray) else {
                    set_last_takeover_error(Some("query_explorer_autohide_state_failed".to_string()));
                    return false;
                };
                q
            };
            NATIVE_PREV_STATE.store(cur, Ordering::SeqCst);
            recorded_prev = true;
            cur
        } else {
            NATIVE_PREV_STATE.load(Ordering::SeqCst)
        };
        let sent = write_explorer_autohide_state(tray, ABS_AUTOHIDE as i32);
        let (verified, last_rb) = if sent {
            wait_explorer_autohide_state(tray, true)
        } else {
            (false, None)
        };
        if !verified {
            set_last_takeover_error(Some(format!(
                "autohide_verify_failed(sent={sent}, prev={prev_val}, readback={last_rb:?})"
            )));
            let rollback_ok = if prev_val >= 0 {
                let want_prev = (prev_val & ABS_AUTOHIDE as i32) != 0;
                write_explorer_autohide_state(tray, prev_val)
                    && wait_explorer_autohide_state(tray, want_prev).0
            } else {
                false
            };
            if recorded_prev && rollback_ok {
                NATIVE_PREV_STATE.store(-1, Ordering::SeqCst);
            }
            return false;
        }
        true
    } else {
        let prev = NATIVE_PREV_STATE.load(Ordering::SeqCst);
        if prev < 0 {
            return true;
        }
        let sent = write_explorer_autohide_state(tray, prev);
        let want_auto = (prev & ABS_AUTOHIDE as i32) != 0;
        let (verified, _) = if sent {
            wait_explorer_autohide_state(tray, want_auto)
        } else {
            (false, None)
        };
        if verified {
            let _ = NATIVE_PREV_STATE.compare_exchange(prev, -1, Ordering::SeqCst, Ordering::SeqCst);
            true
        } else {
            false
        }
    }
}

pub fn has_active_native_takeover_state() -> bool {
    let has_vis_snap = NATIVE_PREV_VISIBLE
        .lock()
        .map(|g| !g.is_empty())
        .unwrap_or(false);
    NATIVE_HIDDEN.load(Ordering::SeqCst)
        || NATIVE_PREV_STATE.load(Ordering::SeqCst) >= 0
        || APPBAR_HWND.load(Ordering::SeqCst) != 0
        || has_vis_snap
}

pub fn native_workarea_matches_bar(
    orig_reserved: Option<(BarEdge, i32)>,
    style: BarStyle,
    auto_hide: bool,
    edge: BarEdge,
    bar_h_px: i32,
) -> bool {
    if style != BarStyle::Windows11 || auto_hide {
        return false;
    }
    let Some((orig_edge, orig_h)) = orig_reserved else {
        return false;
    };
    orig_edge == edge && (orig_h - bar_h_px).abs() <= 2
}

pub fn probe_and_cache_native_reserved_workarea() -> Option<(BarEdge, i32)> {
    if let Ok(g) = NATIVE_ORIG_RESERVED.lock() {
        if let Some(v) = *g {
            return Some(v);
        }
    }
    if NATIVE_PREV_STATE.load(Ordering::SeqCst) >= 0 {
        return None;
    }
    let tray = find_explorer_shell_tray()?;
    let st = query_explorer_autohide_state(tray)?;
    if (st & ABS_AUTOHIDE as i32) != 0 {
        return None;
    }
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let hmon = unsafe { MonitorFromWindow(tray, MONITOR_DEFAULTTONEAREST) };
    if hmon.0.is_null() || !unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() } {
        return None;
    }
    let b_gap = mi.rcMonitor.bottom - mi.rcWork.bottom;
    let t_gap = mi.rcWork.top - mi.rcMonitor.top;
    let l_gap = mi.rcWork.left - mi.rcMonitor.left;
    let r_gap = mi.rcMonitor.right - mi.rcWork.right;
    let detected = if (24..=160).contains(&b_gap) && t_gap == 0 && l_gap == 0 && r_gap == 0 {
        Some((BarEdge::Bottom, b_gap))
    } else if (24..=160).contains(&t_gap) && b_gap == 0 && l_gap == 0 && r_gap == 0 {
        Some((BarEdge::Top, t_gap))
    } else if (24..=240).contains(&l_gap) && r_gap == 0 && t_gap == 0 && b_gap == 0 {
        Some((BarEdge::Left, l_gap))
    } else if (24..=240).contains(&r_gap) && l_gap == 0 && t_gap == 0 && b_gap == 0 {
        Some((BarEdge::Right, r_gap))
    } else {
        None
    };
    if let (Some(v), Ok(mut g)) = (detected, NATIVE_ORIG_RESERVED.lock()) {
        *g = Some(v);
    }
    detected
}

pub fn should_preserve_native_workarea(
    style: BarStyle,
    auto_hide: bool,
    edge: BarEdge,
    bar_h_px: i32,
) -> bool {
    native_workarea_matches_bar(
        probe_and_cache_native_reserved_workarea(),
        style,
        auto_hide,
        edge,
        bar_h_px,
    )
}

pub fn set_native_taskbar_visible(visible: bool) -> bool {
    set_native_taskbar_visible_ex(visible, true)
}

pub fn set_native_taskbar_visible_ex(visible: bool, enable_autohide: bool) -> bool {
    if visible {
        return restore_native_taskbar_inner(true);
    }
    set_last_takeover_error(None);
    reset_reshow_guard();
    if EMERGENCY_RESTORE_SIGNALED.load(Ordering::Acquire) {
        set_last_takeover_error(Some("emergency_restore_signaled".to_string()));
        return false;
    }
    let found = find_native_taskbars();
    if found.is_empty() {
        set_last_takeover_error(Some("explorer_taskbar_not_found".to_string()));
        return false;
    }
    let primary_tray = find_explorer_shell_tray();
    let mut snap: Vec<(isize, bool)> = found
        .iter()
        .map(|h| (h.0 as isize, unsafe { IsWindowVisible(*h).as_bool() }))
        .collect();
    if !snap.is_empty() && snap.iter().all(|&(_, v)| !v) {
        // Seamless `--replace-existing` handoff: prior instance already hid Explorer's bars.
        for (_, v) in &mut snap {
            *v = true;
        }
    }
    if enable_autohide {
        if !set_native_taskbar_autohide(true) {
            return false;
        }
    } else if NATIVE_PREV_STATE.load(Ordering::SeqCst) >= 0 {
        let _ = set_native_taskbar_autohide(false);
    }
    #[cfg(not(test))]
    {
        let journal_state = if enable_autohide {
            let s = NATIVE_PREV_STATE.load(Ordering::SeqCst);
            if s >= 0 { s } else { ABS_ALWAYSONTOP as i32 }
        } else {
            ABS_ALWAYSONTOP as i32
        };
        let had_vis = snap.iter().any(|&(_, v)| v);
        if !watchdog::write_recovery_journal(journal_state, had_vis) {
            set_last_takeover_error(Some("recovery_journal_write_failed".to_string()));
            if enable_autohide {
                let _ = set_native_taskbar_autohide(false);
            }
            return false;
        }
    }
    // Record snapshot and install watcher BEFORE dispatching SW_HIDE, and avoid blocking
    // the UI thread with synchronous sleep/IsWindowVisible polling (which deadlocks
    // Explorer's synchronous WM_SETTINGCHANGE(SPI_SETWORKAREA) broadcast to our windows).
    sync_tracked_native_taskbars(&snap);
    if let Ok(mut g) = NATIVE_PREV_VISIBLE.lock() {
        *g = snap;
    }
    NATIVE_HIDDEN.store(true, Ordering::SeqCst);
    install_native_taskbar_watcher();

    let mut dispatched_any = false;
    let mut primary_failed = false;
    let mut last_err = windows::Win32::Foundation::WIN32_ERROR(0);
    for h in &found {
        let ok = unsafe {
            ShowWindowAsync(*h, SW_HIDE).as_bool() || !IsWindowVisible(*h).as_bool()
        };
        if ok {
            dispatched_any = true;
        } else {
            last_err = unsafe { windows::Win32::Foundation::GetLastError() };
            if Some(*h) == primary_tray {
                primary_failed = true;
            }
        }
    }
    if !dispatched_any || primary_failed {
        set_last_takeover_error(Some(format!(
            "show_window_async_failed(gle={:?})",
            last_err
        )));
        let _ = restore_native_taskbar_inner(false);
        return false;
    }
    true
}

fn restore_native_taskbar_inner(force_untracked: bool) -> bool {
    restore_native_taskbar_inner_ex(force_untracked, None, false)
}

pub fn restore_native_taskbar_shielded(shield_bottom_hwnd: Option<HWND>) -> bool {
    let _ = set_native_taskbar_autohide(false);
    let _ = unregister_appbar();
    restore_native_taskbar_inner_ex(false, shield_bottom_hwnd, shield_bottom_hwnd.is_some())
}

pub fn promote_native_taskbars_topmost() {
    for hwnd in find_native_taskbars() {
        unsafe {
            if IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() {
                let _ = SetWindowPos(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                );
            }
        }
    }
}

fn native_tray_rect_on_screen(hwnd: HWND) -> bool {
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc).is_err() } {
        return false;
    }
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w < 100 || h < 24 {
        return false;
    }
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if hmon.0.is_null() || !unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() } {
        return true;
    }
    let b = mi.rcMonitor;
    rc.right > b.left + 20 && rc.left < b.right - 20 && rc.bottom > b.top + 20 && rc.top < b.bottom - 20
}

fn restore_native_taskbar_inner_ex(
    force_untracked: bool,
    shield_bottom_hwnd: Option<HWND>,
    wait_for_xaml_paint: bool,
) -> bool {
    NATIVE_HIDDEN.store(false, Ordering::SeqCst);
    uninstall_native_taskbar_watcher();
    let prev_snap = NATIVE_PREV_VISIBLE
        .lock()
        .ok()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default();

    let mut targets: Vec<HWND> = Vec::new();
    if !prev_snap.is_empty() {
        for &(raw, was_vis) in &prev_snap {
            if was_vis {
                let h = HWND(raw as *mut _);
                if unsafe { IsWindow(h).as_bool() } && !targets.contains(&h) {
                    targets.push(h);
                }
            }
        }
    } else if force_untracked {
        targets = find_native_taskbars();
        let cached = LAST_SHELL_TRAY.load(Ordering::SeqCst);
        if cached != 0 {
            let h = HWND(cached as *mut _);
            if unsafe { IsWindow(h).as_bool() } && !targets.contains(&h) {
                targets.push(h);
            }
        }
    }

    // Restore autohide state BEFORE revealing Shell_TrayWnd so Explorer lands on-screen cleanly.
    let auto_ok = set_native_taskbar_autohide(false);
    let primary_tray = find_explorer_shell_tray();
    let shield = shield_bottom_hwnd.filter(|h| unsafe { !h.0.is_null() && IsWindow(*h).as_bool() });

    for hwnd in &targets {
        unsafe {
            let _ = ShowWindowAsync(*hwnd, SW_SHOW);
            let insert_after = shield.unwrap_or(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST);
            let _ = SetWindowPos(
                *hwnd,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
        }
    }

    let mut all_bars_ok = true;
    let mut unverified_raws: Vec<isize> = Vec::new();
    if !targets.is_empty() {
        let max_polls = if wait_for_xaml_paint { 15 } else { 8 };
        let sleep_ms = if wait_for_xaml_paint { 12 } else { 10 };
        for _ in 0..max_polls {
            let vis_pending = targets
                .iter()
                .any(|h| unsafe { IsWindow(*h).as_bool() && !IsWindowVisible(*h).as_bool() });
            let pos_pending = wait_for_xaml_paint
                && primary_tray
                    .filter(|h| targets.contains(h) && unsafe { IsWindow(*h).as_bool() })
                    .is_some_and(|h| !native_tray_rect_on_screen(h));
            if !vis_pending && !pos_pending {
                break;
            }
            std::thread::sleep(Duration::from_millis(sleep_ms));
        }
        if wait_for_xaml_paint {
            for _ in 0..4 {
                unsafe {
                    let _ = DwmFlush();
                }
            }
        }
        for hwnd in &targets {
            if unsafe { IsWindow(*hwnd).as_bool() && !IsWindowVisible(*hwnd).as_bool() } {
                all_bars_ok = false;
                unverified_raws.push(hwnd.0 as isize);
            }
        }
    }
    if !prev_snap.is_empty() && !unverified_raws.is_empty() {
        let remaining: Vec<(isize, bool)> = prev_snap
            .into_iter()
            .filter(|(raw, was_vis)| *was_vis && unverified_raws.contains(raw))
            .collect();
        if !remaining.is_empty() {
            sync_tracked_native_taskbars(&remaining);
            if let Ok(mut g) = NATIVE_PREV_VISIBLE.lock() {
                *g = remaining;
            }
        }
    } else if all_bars_ok {
        sync_tracked_native_taskbars(&[]);
        if let Ok(mut g) = NATIVE_ORIG_RESERVED.lock() {
            *g = None;
        }
    }

    if all_bars_ok && auto_ok {
        #[cfg(not(test))]
        watchdog::clear_recovery_journal();
    }

    all_bars_ok && auto_ok
}

pub fn is_window_foreground_or_owned(target_hwnd: HWND) -> bool {
    is_window_foreground_or_owned_with_prev(target_hwnd, None)
}

pub(crate) unsafe fn hwnd_matches_target_or_owned(candidate: HWND, target_hwnd: HWND) -> bool {
    if candidate.0.is_null() {
        return false;
    }
    if candidate == target_hwnd
        || GetAncestor(candidate, GA_ROOTOWNER) == target_hwnd
        || GetAncestor(candidate, GA_ROOT) == target_hwnd
        || GetWindow(candidate, GW_OWNER).ok() == Some(target_hwnd)
        || IsChild(target_hwnd, candidate).as_bool()
    {
        return true;
    }
    let desktop = GetDesktopWindow();
    let cand_root_owner = GetAncestor(candidate, GA_ROOTOWNER);
    let target_root_owner = GetAncestor(target_hwnd, GA_ROOTOWNER);
    if !cand_root_owner.0.is_null()
        && cand_root_owner == target_root_owner
        && cand_root_owner != desktop
    {
        return true;
    }

    let mut cur = candidate;
    for _ in 0..6 {
        let parent = GetParent(cur).unwrap_or_default();
        if !parent.0.is_null() {
            if parent == target_hwnd {
                return true;
            }
            cur = parent;
            continue;
        }
        let owner = GetWindow(cur, GW_OWNER).unwrap_or_default();
        if !owner.0.is_null() {
            if owner == target_hwnd {
                return true;
            }
            cur = owner;
            continue;
        }
        break;
    }

    // UWP ApplicationFrameWindow hosts a child Windows.UI.Core.CoreWindow from the real app PID.
    let mut targ_cls = [0u16; 64];
    let tlen = GetClassNameW(target_hwnd, &mut targ_cls);
    if tlen > 0
        && String::from_utf16_lossy(&targ_cls[..tlen as usize]) == "ApplicationFrameWindow"
    {
        let core_cls = to_wide("Windows.UI.Core.CoreWindow");
        let core = FindWindowExW(
            target_hwnd,
            HWND::default(),
            PCWSTR(core_cls.as_ptr()),
            PCWSTR::null(),
        )
        .unwrap_or_default();
        if !core.0.is_null() {
            if core == candidate {
                return true;
            }
            let mut core_pid = 0u32;
            let mut cand_pid = 0u32;
            GetWindowThreadProcessId(core, Some(&mut core_pid));
            GetWindowThreadProcessId(candidate, Some(&mut cand_pid));
            if core_pid != 0 && cand_pid == core_pid {
                let mut cand_cls = [0u16; 64];
                let clen = GetClassNameW(candidate, &mut cand_cls);
                let cname = String::from_utf16_lossy(&cand_cls[..clen as usize]);
                if cname != "ApplicationFrameWindow" {
                    return true;
                }
            }
        }
    }
    false
}

unsafe fn is_distinct_taskbar_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
        return false;
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if (ex & WS_EX_TOOLWINDOW.0) != 0 {
        return false;
    }
    let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
    if !owner.0.is_null() && (ex & WS_EX_APPWINDOW.0) == 0 {
        return false;
    }
    if (ex & WS_EX_APPWINDOW.0) != 0 {
        return true;
    }
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    (style & WS_CAPTION.0) == WS_CAPTION.0 && GetWindowTextLengthW(hwnd) > 0
}

pub fn is_window_foreground_or_owned_with_prev(
    target_hwnd: HWND,
    prev_fg: Option<HWND>,
) -> bool {
    unsafe {
        if target_hwnd.0.is_null()
            || !IsWindow(target_hwnd).as_bool()
            || IsIconic(target_hwnd).as_bool()
        {
            return false;
        }
        let fg = GetForegroundWindow();
        if hwnd_matches_target_or_owned(fg, target_hwnd) {
            return true;
        }
        if let Some(prev) = prev_fg {
            if !prev.0.is_null()
                && IsWindow(prev).as_bool()
                && hwnd_matches_target_or_owned(prev, target_hwnd)
            {
                return true;
            }
        }
        false
    }
}

/// Checks whether `target_hwnd` (or an owned dialog / unowned same-PID auxiliary popup) is foreground.
pub fn is_window_foreground_or_same_app(
    target_hwnd: HWND,
    prev_fg: Option<HWND>,
    sibling_task_hwnds: &[HWND],
) -> bool {
    if is_window_foreground_or_owned_with_prev(target_hwnd, prev_fg) {
        return true;
    }
    unsafe {
        if target_hwnd.0.is_null()
            || !IsWindow(target_hwnd).as_bool()
            || IsIconic(target_hwnd).as_bool()
        {
            return false;
        }
        let mut target_pid = 0u32;
        GetWindowThreadProcessId(target_hwnd, Some(&mut target_pid));
        if target_pid == 0 {
            return false;
        }
        for cand in [GetForegroundWindow(), prev_fg.unwrap_or_default()] {
            if cand.0.is_null()
                || !IsWindow(cand).as_bool()
                || sibling_task_hwnds.contains(&cand)
            {
                continue;
            }
            let mut cand_pid = 0u32;
            GetWindowThreadProcessId(cand, Some(&mut cand_pid));
            if cand_pid == target_pid && !is_distinct_taskbar_window(cand) {
                return true;
            }
        }
        false
    }
}

pub fn force_minimize_window_async(hwnd: HWND, force: bool) -> bool {
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return false;
        }
        if IsIconic(hwnd).as_bool() {
            return true;
        }
        const WS_DISABLED_U32: u32 = 0x0800_0000;
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if (style & WS_DISABLED_U32) != 0 {
            let popup = GetLastActivePopup(hwnd);
            if !popup.0.is_null()
                && popup != hwnd
                && IsWindowVisible(popup).as_bool()
                && !IsIconic(popup).as_bool()
            {
                let _ = ShowWindowAsync(popup, SW_MINIMIZE);
            }
        }
        let cmd = if force { SW_FORCEMINIMIZE } else { SW_MINIMIZE };
        ShowWindowAsync(hwnd, cmd).as_bool()
    }
}

pub fn force_minimize_syscommand(hwnd: HWND) -> bool {
    force_minimize_window_async(hwnd, false)
}

pub fn minimize_task_window(hwnd: HWND) -> bool {
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return false;
        }
        if IsIconic(hwnd).as_bool() {
            return true;
        }
        const WS_DISABLED_U32: u32 = 0x0800_0000;
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if (style & WS_DISABLED_U32) != 0 {
            let popup = GetLastActivePopup(hwnd);
            if !popup.0.is_null()
                && popup != hwnd
                && IsWindowVisible(popup).as_bool()
                && !IsIconic(popup).as_bool()
            {
                let _ = PostMessageW(popup, WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
            }
            return ShowWindowAsync(hwnd, SW_MINIMIZE).as_bool();
        }
        let mut cls = [0u16; 64];
        let clen = GetClassNameW(hwnd, &mut cls);
        let is_uwp_frame =
            clen > 0 && String::from_utf16_lossy(&cls[..clen as usize]) == "ApplicationFrameWindow";
        if is_uwp_frame || (style & WS_MINIMIZEBOX.0) != 0 {
            if PostMessageW(hwnd, WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0)).is_ok() {
                return true;
            }
            return ShowWindowAsync(hwnd, SW_MINIMIZE).as_bool();
        }
        if ShowWindowAsync(hwnd, SW_MINIMIZE).as_bool() {
            return true;
        }
        PostMessageW(hwnd, WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0)).is_ok()
    }
}

pub(crate) fn should_attach_thread_input(cur_tid: u32, other_tid: u32, other_hung: bool) -> bool {
    other_tid != 0 && other_tid != cur_tid && !other_hung
}

pub fn force_activate_window(hwnd: HWND) -> bool {
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return false;
        }
        let _diag = crash_diag::enter_diag_op(crash_diag::DiagOp::ForceActivateWindow, 0);
        let popup = GetLastActivePopup(hwnd);
        let popup_enabled = !popup.0.is_null()
            && IsWindowVisible(popup).as_bool()
            && (GetWindowLongPtrW(popup, GWL_STYLE) as u32 & 0x0800_0000) == 0;
        let target = if popup_enabled {
            popup
        } else {
            hwnd
        };
        let target_hung = IsHungAppWindow(target).as_bool()
            || (target != hwnd && IsHungAppWindow(hwnd).as_bool());
        let was_iconic = IsIconic(hwnd).as_bool();
        let mut restore_ok = true;
        if was_iconic {
            restore_ok &= ShowWindowAsync(hwnd, SW_RESTORE).as_bool();
        }
        if target != hwnd && IsIconic(target).as_bool() {
            restore_ok &= ShowWindowAsync(target, SW_RESTORE).as_bool();
        }

        let mut target_pid = 0u32;
        let target_tid = GetWindowThreadProcessId(target, Some(&mut target_pid));
        if target_pid != 0 {
            let _ = AllowSetForegroundWindow(target_pid);
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);

        let is_target_or_same_app_fg = || {
            GetForegroundWindow() == target
                || is_window_foreground_or_owned(hwnd)
                || is_window_foreground_or_same_app(hwnd, None, &[])
        };
        let mut fg_ok = SetForegroundWindow(target).as_bool();

        if !fg_ok && !is_target_or_same_app_fg() {
            let cur_tid = GetCurrentThreadId();
            let fg_hwnd = GetForegroundWindow();
            let fg_tid = if !fg_hwnd.0.is_null() {
                GetWindowThreadProcessId(fg_hwnd, None)
            } else {
                0
            };
            let fg_hung = !fg_hwnd.0.is_null() && IsHungAppWindow(fg_hwnd).as_bool();
            let attach_fg = should_attach_thread_input(cur_tid, fg_tid, fg_hung);
            let attach_target =
                fg_tid != target_tid && should_attach_thread_input(cur_tid, target_tid, target_hung);
            let attached_fg = attach_fg && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
            let attached_target =
                attach_target && AttachThreadInput(cur_tid, target_tid, true).as_bool();

            if !was_iconic && !target_hung {
                let _ = BringWindowToTop(target);
            }
            if !IsWindowVisible(target).as_bool() {
                if !target_hung {
                    let _ = SetWindowPos(
                        target,
                        HWND_TOP,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS,
                    );
                } else {
                    let _ = ShowWindowAsync(target, SW_SHOW);
                }
            }
            fg_ok = SetForegroundWindow(target).as_bool() || fg_ok;

            if attached_target {
                let _ = AttachThreadInput(cur_tid, target_tid, false);
            }
            if attached_fg {
                let _ = AttachThreadInput(cur_tid, fg_tid, false);
            }
        }

        if !fg_ok && !is_target_or_same_app_fg() {
            send_dummy_mask_key();
            if !was_iconic && !target_hung {
                let _ = BringWindowToTop(target);
            }
            fg_ok = SetForegroundWindow(target).as_bool() || fg_ok;
        }
        if !fg_ok && !is_target_or_same_app_fg() && !target_hung {
            SwitchToThisWindow(target, true);
        }
        restore_ok && (fg_ok || is_target_or_same_app_fg())
    }
}

pub fn set_window_rounded_region(hwnd: HWND, w: i32, h: i32, radius_px: i32) {
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return;
        }
        if radius_px <= 1 || w <= 4 || h <= 4 {
            let _ = SetWindowRgn(hwnd, None, true);
            return;
        }
        let d = (radius_px * 2).min(w).min(h);
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d);
        if !rgn.is_invalid() {
            let _ = SetWindowRgn(hwnd, rgn, true);
        }
    }
}

pub fn refit_maximized_windows() {
    unsafe {
        // Ask top-level windows to re-query SPI_SETWORKAREA gently instead of forcing
        // SWP_FRAMECHANGED on third-party Electron/Chromium/WinUI windows (which corrupts DWM/NCCALCSIZE hit-testing).
        let _ = SendNotifyMessageW(
            HWND_BROADCAST,
            windows::Win32::UI::WindowsAndMessaging::WM_SETTINGCHANGE,
            WPARAM(0x002F),
            LPARAM(0),
        );
    }
}

pub fn ensure_workarea_released_and_refit() {
    let cur_state = send_explorer_appbar_state(ABM_GETSTATE, 0).unwrap_or(0);
    if (cur_state & ABS_AUTOHIDE as usize) == 0 {
        let _ = send_explorer_appbar_state(ABM_SETSTATE, ABS_AUTOHIDE as i64);
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
    let has_stuck_strip = |mons: &[MonitorDesc]| -> bool {
        mons.iter().any(|m| {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if unsafe { GetMonitorInfoW(HMONITOR(m.handle as *mut _), &mut mi).as_bool() } {
                let b_gap = mi.rcMonitor.bottom - mi.rcWork.bottom;
                let t_gap = mi.rcWork.top - mi.rcMonitor.top;
                (24..=160).contains(&b_gap) || (24..=160).contains(&t_gap)
            } else {
                false
            }
        })
    };
    let mons = enumerate_monitors();
    if has_stuck_strip(&mons) {
        if (cur_state & ABS_AUTOHIDE as usize) == 0 {
            let _ = send_explorer_appbar_state(ABM_SETSTATE, ABS_ALWAYSONTOP as i64);
            let _ = send_explorer_appbar_state(ABM_SETSTATE, ABS_AUTOHIDE as i64);
        }
        for h in find_native_taskbars() {
            record_and_hide_native_taskbar(h);
        }
    }
    refit_maximized_windows();
}

pub fn window_exe_name(hwnd: HWND) -> Option<String> {
    if hwnd.0.is_null() {
        return None;
    }
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        static PID_EXE_CACHE: OnceLock<Mutex<HashMap<u32, (Instant, Option<String>)>>> =
            OnceLock::new();
        let cache = PID_EXE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let now = Instant::now();
        if let Ok(guard) = cache.lock() {
            if let Some((ts, name)) = guard.get(&pid) {
                if now.duration_since(*ts) < Duration::from_secs(10) {
                    return name.clone();
                }
            }
        }
        let resolved = (|| {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 520];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = windows::Win32::Foundation::CloseHandle(h);
            if !ok || len == 0 {
                return None;
            }
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            Path::new(&full)
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
        })();
        if let Ok(mut guard) = cache.lock() {
            if guard.len() >= 256 {
                guard.retain(|_, (ts, _)| now.duration_since(*ts) < Duration::from_secs(10));
                if guard.len() >= 256 {
                    guard.clear();
                }
            }
            guard.insert(pid, (now, resolved.clone()));
        }
        resolved
    }
}

pub fn foreground_exe_name_on_monitor(mon: &MonitorDesc) -> Option<String> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || is_our_window(fg) || !IsWindowVisible(fg).as_bool() {
            return None;
        }
        let mut cls = [0u16; 64];
        let len = GetClassNameW(fg, &mut cls);
        if len > 0 {
            let cname = String::from_utf16_lossy(&cls[..len as usize]);
            if cname == "Progman" || cname == "WorkerW" || cname == "Shell_TrayWnd" || cname == "Shell_SecondaryTrayWnd" {
                return None;
            }
        }
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if hmon.0 as isize != mon.handle {
            return None;
        }
        window_exe_name(fg)
    }
}

pub fn list_running_app_exes() -> Vec<String> {
    struct Ctx {
        set: std::collections::BTreeSet<String>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() || is_our_window(hwnd) {
            return BOOL(1);
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 && (ex & WS_EX_APPWINDOW.0) == 0 {
            return BOOL(1);
        }
        if GetWindowTextLengthW(hwnd) <= 0 {
            return BOOL(1);
        }
        if let Some(exe) = window_exe_name(hwnd) {
            if !matches!(
                exe.as_str(),
                "batten.exe"
                    | "explorer.exe"
                    | "applicationframehost.exe"
                    | "textinputhost.exe"
                    | "shellexperiencehost.exe"
                    | "startmenuexperiencehost.exe"
                    | "searchhost.exe"
            ) {
                let ctx = &mut *(lparam.0 as *mut Ctx);
                ctx.set.insert(exe);
            }
        }
        BOOL(1)
    }
    let mut ctx = Ctx {
        set: std::collections::BTreeSet::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.set.into_iter().collect()
}

/// Returns lowercased `.exe` filenames for all accessible running processes (including
/// tray-only background processes with no visible app window).
pub fn list_all_running_process_exes() -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    let self_pid = unsafe { GetCurrentProcessId() };
    let mut cap = 1024usize;
    let mut pids = vec![0u32; cap];
    let mut bytes_returned = 0u32;
    loop {
        let ok = unsafe {
            windows::Win32::System::ProcessStatus::EnumProcesses(
                pids.as_mut_ptr(),
                (pids.len() * std::mem::size_of::<u32>()) as u32,
                &mut bytes_returned,
            )
            .is_ok()
        };
        if !ok {
            return out;
        }
        let filled = bytes_returned as usize / std::mem::size_of::<u32>();
        if filled < pids.len() || cap >= 16_384 {
            pids.truncate(filled);
            break;
        }
        cap = (cap * 2).min(16_384);
        pids.resize(cap, 0);
    }
    let mut buf = [0u16; 520];
    for pid in pids {
        if pid == 0 || pid == self_pid {
            continue;
        }
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                continue;
            };
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = CloseHandle(h);
            if ok && len > 0 {
                let full = String::from_utf16_lossy(&buf[..len as usize]);
                if let Some(name) = Path::new(&full)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                {
                    out.insert(name.to_ascii_lowercase());
                }
            }
        }
    }
    out
}

pub fn is_appbar_registered() -> bool {
    APPBAR_HWND.load(Ordering::SeqCst) != 0
}

pub fn invalidate_appbar_registration() {
    APPBAR_HWND.store(0, Ordering::SeqCst);
    APPBAR_EXPLORER_PID.store(0, Ordering::SeqCst);
    if let Ok(mut g) = APPBAR_LAST_SPEC.lock() {
        *g = None;
    }
}

pub fn appbar_workarea_intact(edge: BarEdge, rect: RECT) -> bool {
    let thickness = if edge.is_vertical() {
        (rect.right - rect.left).max(1)
    } else {
        (rect.bottom - rect.top).max(1)
    };
    let hmon = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() } {
        return true;
    }
    match edge {
        BarEdge::Bottom => (mi.rcMonitor.bottom - mi.rcWork.bottom - thickness).abs() <= 2,
        BarEdge::Top => (mi.rcWork.top - mi.rcMonitor.top - thickness).abs() <= 2,
        BarEdge::Left => (mi.rcWork.left - mi.rcMonitor.left - thickness).abs() <= 2,
        BarEdge::Right => (mi.rcMonitor.right - mi.rcWork.right - thickness).abs() <= 2,
    }
}

pub fn register_appbar(hwnd: HWND, edge: BarEdge, rect: RECT) -> bool {
    let Some(tray) = find_explorer_shell_tray() else {
        return false;
    };
    let tray_pid = explorer_tray_pid(tray);
    let explorer_pid = if tray_pid != 0 {
        tray_pid
    } else {
        explorer_shell_pid()
    };
    let hwnd_raw = hwnd.0 as isize;
    let prev = APPBAR_HWND.load(Ordering::SeqCst);
    let prev_pid = APPBAR_EXPLORER_PID.load(Ordering::SeqCst);
    let explorer_restarted = prev_pid != 0 && explorer_pid != 0 && prev_pid != explorer_pid;
    let thickness = if edge.is_vertical() {
        (rect.right - rect.left).max(1)
    } else {
        (rect.bottom - rect.top).max(1)
    };
    let hmon = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let has_mon = unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() };
    let desired_rect = if has_mon {
        match edge {
            BarEdge::Bottom => RECT {
                left: mi.rcMonitor.left,
                top: mi.rcMonitor.bottom - thickness,
                right: mi.rcMonitor.right,
                bottom: mi.rcMonitor.bottom,
            },
            BarEdge::Top => RECT {
                left: mi.rcMonitor.left,
                top: mi.rcMonitor.top,
                right: mi.rcMonitor.right,
                bottom: mi.rcMonitor.top + thickness,
            },
            BarEdge::Left => RECT {
                left: mi.rcMonitor.left,
                top: mi.rcMonitor.top,
                right: mi.rcMonitor.left + thickness,
                bottom: mi.rcMonitor.bottom,
            },
            BarEdge::Right => RECT {
                left: mi.rcMonitor.right - thickness,
                top: mi.rcMonitor.top,
                right: mi.rcMonitor.right,
                bottom: mi.rcMonitor.bottom,
            },
        }
    } else {
        rect
    };
    let monitor_rect = mi.rcMonitor;

    if prev == hwnd_raw && prev_pid != 0 && (explorer_pid == 0 || prev_pid == explorer_pid) {
        let same_spec = APPBAR_LAST_SPEC
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|(h, e, r)| h == hwnd_raw && e == edge && r == desired_rect);
        if same_spec && (!has_mon || appbar_workarea_intact(edge, desired_rect)) {
            return true;
        }
    }

    if explorer_restarted {
        invalidate_appbar_registration();
    }
    with_proxy_aside(|| unsafe {
        if !explorer_restarted && prev != 0 && prev != hwnd_raw && !unregister_appbar_inner() {
            return false;
        }
        if find_explorer_shell_tray().is_none() || !has_reachable_explorer_shell_tray() {
            return false;
        }
        let need_new = APPBAR_HWND.load(Ordering::SeqCst) != hwnd_raw
            || prev_pid == 0
            || (explorer_pid != 0 && prev_pid != explorer_pid);
        let result = run_bounded_appbar_op("batten-appbar-register", 800, move || {
            let u_edge = match edge {
                BarEdge::Bottom => ABE_BOTTOM,
                BarEdge::Top => ABE_TOP,
                BarEdge::Left => ABE_LEFT,
                BarEdge::Right => ABE_RIGHT,
            };
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: HWND(hwnd_raw as *mut _),
                uCallbackMessage: WM_APP_BAR_CB,
                uEdge: u_edge,
                rc: desired_rect,
                lParam: LPARAM(0),
            };
            if need_new {
                if !has_reachable_explorer_shell_tray() {
                    return false;
                }
                if SHAppBarMessage(ABM_NEW, &mut abd) != 0 {
                    APPBAR_HWND.store(hwnd_raw, Ordering::SeqCst);
                    APPBAR_EXPLORER_PID.store(explorer_pid, Ordering::SeqCst);
                    if let Ok(mut g) = APPBAR_LAST_SPEC.lock() {
                        *g = None;
                    }
                } else if prev != hwnd_raw || explorer_restarted {
                    return false;
                }
            }
            if has_mon {
                abd.rc = monitor_rect;
            }
            if !has_reachable_explorer_shell_tray() {
                return false;
            }
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            if has_mon {
                if edge.is_vertical() {
                    abd.rc.top = monitor_rect.top;
                    abd.rc.bottom = monitor_rect.bottom;
                } else {
                    abd.rc.left = monitor_rect.left;
                    abd.rc.right = monitor_rect.right;
                }
            }
            match edge {
                BarEdge::Bottom => {
                    if has_mon {
                        abd.rc.bottom = monitor_rect.bottom;
                    }
                    abd.rc.top = abd.rc.bottom - thickness;
                }
                BarEdge::Top => {
                    if has_mon {
                        abd.rc.top = monitor_rect.top;
                    }
                    abd.rc.bottom = abd.rc.top + thickness;
                }
                BarEdge::Left => {
                    if has_mon {
                        abd.rc.left = monitor_rect.left;
                    }
                    abd.rc.right = abd.rc.left + thickness;
                }
                BarEdge::Right => {
                    if has_mon {
                        abd.rc.right = monitor_rect.right;
                    }
                    abd.rc.left = abd.rc.right - thickness;
                }
            }
            if !has_reachable_explorer_shell_tray() {
                return false;
            }
            SHAppBarMessage(ABM_SETPOS, &mut abd);
            true
        });
        if result != Some(true) {
            return false;
        }
        APPBAR_HWND.store(hwnd_raw, Ordering::SeqCst);
        APPBAR_EXPLORER_PID.store(explorer_pid, Ordering::SeqCst);
        if let Ok(mut g) = APPBAR_LAST_SPEC.lock() {
            *g = Some((hwnd_raw, edge, desired_rect));
        }
        true
    })
}

unsafe fn unregister_appbar_inner() -> bool {
    let raw = APPBAR_HWND.load(Ordering::SeqCst);
    if raw == 0 || !IsWindow(HWND(raw as *mut _)).as_bool() {
        invalidate_appbar_registration();
        return true;
    }
    if !has_reachable_explorer_shell_tray() {
        return false;
    }
    let removed = run_bounded_appbar_op("batten-appbar-remove", 600, move || {
        if !has_reachable_explorer_shell_tray() {
            return false;
        }
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: HWND(raw as *mut _),
            ..Default::default()
        };
        SHAppBarMessage(ABM_REMOVE, &mut abd);
        true
    });
    // A timeout leaves the registration recorded so subsequent cleanup can retry.
    if removed != Some(true) {
        return false;
    }
    if APPBAR_HWND.compare_exchange(raw, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        APPBAR_EXPLORER_PID.store(0, Ordering::SeqCst);
        if let Ok(mut g) = APPBAR_LAST_SPEC.lock() {
            *g = None;
        }
    }
    true
}

pub fn unregister_appbar() -> bool {
    let raw = APPBAR_HWND.load(Ordering::SeqCst);
    if raw == 0 || !unsafe { IsWindow(HWND(raw as *mut _)).as_bool() } {
        invalidate_appbar_registration();
        return true;
    }
    if find_explorer_shell_tray().is_none() {
        return false;
    }
    with_proxy_aside(|| unsafe { unregister_appbar_inner() })
}

pub fn broadcast_taskbar_created() {
    unsafe {
        let name = to_wide("TaskbarCreated");
        let msg = RegisterWindowMessageW(PCWSTR(name.as_ptr()));
        if msg != 0 {
            let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn restore_explorer_state_from_watchdog(prev_state: Option<i32>) {
    let sanitized = watchdog::sanitize_autohide_state(
        prev_state.unwrap_or(ABS_ALWAYSONTOP as i32),
    );
    let _ = NATIVE_PREV_STATE.compare_exchange(-1, sanitized, Ordering::SeqCst, Ordering::SeqCst);
}

pub fn restore_native_taskbar_now() {
    crate::services::notif_takeover::emergency_restore_notif_takeover();
    let _ = unregister_appbar();
    let _ = restore_native_taskbar_inner(true);
}

pub fn restore_native_taskbar_if_taken_over() {
    if has_active_native_takeover_state() {
        let _ = unregister_appbar();
        let _ = restore_native_taskbar_inner(false);
    }
}

pub struct NativeTaskbarGuard {
    armed: bool,
}

impl NativeTaskbarGuard {
    pub fn new() -> Self {
        Self { armed: true }
    }

    pub fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for NativeTaskbarGuard {
    fn drop(&mut self) {
        if self.armed && has_active_native_takeover_state() {
            restore_native_taskbar_if_taken_over();
        }
    }
}

unsafe extern "system" fn seh_restore_taskbar_filter(info: *const std::ffi::c_void) -> i32 {
    for slot in &TRACKED_NATIVE_TASKBARS {
        let raw = slot.load(Ordering::Relaxed);
        if raw != 0 {
            let _ = ShowWindowAsync(HWND(raw as *mut _), SW_SHOW);
        }
    }
    let last_tray = LAST_SHELL_TRAY.load(Ordering::Relaxed);
    if last_tray != 0 {
        let _ = ShowWindowAsync(HWND(last_tray as *mut _), SW_SHOW);
    }
    crash_diag::log_seh_exception_no_alloc(info);
    0 // EXCEPTION_CONTINUE_SEARCH
}

pub fn install_panic_restore_hook() {
    crash_diag::init_crash_log_path();
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_native_taskbar_now();
        crash_diag::log_panic_info(info);
        prev(info);
    }));
    unsafe {
        if let Ok(hmod) = GetModuleHandleW(windows::core::w!("kernel32.dll")) {
            if let Some(p) = windows::Win32::System::LibraryLoader::GetProcAddress(
                hmod,
                windows::core::s!("SetUnhandledExceptionFilter"),
            ) {
                type FnSetUef = unsafe extern "system" fn(
                    Option<unsafe extern "system" fn(*const std::ffi::c_void) -> i32>,
                ) -> *const std::ffi::c_void;
                let set_uef: FnSetUef = std::mem::transmute(p);
                let _ = set_uef(Some(seh_restore_taskbar_filter));
            }
        }
    }
}

pub fn is_screenshot_tool_window(exe_lower: Option<&str>, class_name: &str) -> bool {
    let cls_lower = class_name.to_ascii_lowercase();
    if cls_lower.contains("screenclipping")
        || cls_lower.contains("pixpin")
        || cls_lower.contains("snipaste")
        || cls_lower.contains("sharex")
        || cls_lower.contains("qwindowtoolsavebits")
    {
        return true;
    }
    if let Some(exe) = exe_lower {
        if matches!(
            exe,
            "pixpin.exe"
                | "snipaste.exe"
                | "screenclippinghost.exe"
                | "snippingtool.exe"
                | "sharex.exe"
                | "flameshot.exe"
                | "greenshot.exe"
                | "fscapture.exe"
                | "picpick.exe"
                | "lightshot.exe"
                | "captura.exe"
        ) {
            return true;
        }
    }
    false
}

pub(crate) unsafe fn is_window_cloaked_native(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut _ as *mut _,
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
}

unsafe fn win_class_str(hwnd: HWND) -> String {
    let mut cls = [0u16; 96];
    let len = GetClassNameW(hwnd, &mut cls);
    if len > 0 {
        String::from_utf16_lossy(&cls[..len as usize])
    } else {
        String::new()
    }
}

unsafe fn is_large_capture_rect(hwnd: HWND, rc: &RECT, cname: &str) -> bool {
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w < 200 || h < 120 {
        return false;
    }
    let cls_lower = cname.to_ascii_lowercase();
    if cls_lower.contains("screenclipping") || cls_lower.contains("capture") {
        return true;
    }
    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !hmon.0.is_null() && GetMonitorInfoW(hmon, &mut mi).as_bool() {
        let mon_w = (mi.rcMonitor.right - mi.rcMonitor.left).max(1);
        let mon_h = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(1);
        return w * 4 >= mon_w * 3 && h * 4 >= mon_h * 3;
    }
    false
}

unsafe fn is_visible_capture_window(hwnd: HWND) -> bool {
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() || rc.right - rc.left < 200 || rc.bottom - rc.top < 120 {
        return false;
    }
    let class_name = win_class_str(hwnd);
    is_large_capture_rect(hwnd, &rc, &class_name)
        && (is_screenshot_tool_window(None, &class_name)
            || is_screenshot_tool_window(window_exe_name(hwnd).as_deref(), &class_name))
}

pub fn is_screenshot_overlay_active() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && !is_our_window(fg) && IsWindowVisible(fg).as_bool()
            && is_visible_capture_window(fg)
            && !is_window_cloaked_native(fg)
        {
            return true;
        }
        let mut cur = GetTopWindow(None).unwrap_or_default();
        for _ in 0..28 {
            if cur.0.is_null() {
                break;
            }
            if IsWindowVisible(cur).as_bool() {
                let ex = GetWindowLongPtrW(cur, GWL_EXSTYLE) as u32;
                if (ex & WS_EX_TOPMOST.0) == 0 {
                    break;
                }
                if cur != fg && !is_our_window(cur) && is_visible_capture_window(cur)
                    && !is_window_cloaked_native(cur)
                {
                    return true;
                }
            }
            cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
        }
    }
    false
}

pub(crate) fn is_protected_topmost_window_style(
    style: u32,
    ex_style: u32,
    maximized: bool,
    is_fg_or_owned: bool,
) -> bool {
    let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
    if (maximized || (style & WS_MAXIMIZE.0) != 0) && !is_tool_window {
        return false;
    }
    let has_caption = (style & WS_CAPTION.0) == WS_CAPTION.0;
    let has_min_max_box = (style & (WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0)) != 0;
    let has_resizable_sysmenu =
        (style & WS_THICKFRAME.0) != 0 && (style & WS_SYSMENU.0) != 0;
    let is_app_chrome_window =
        !is_tool_window && (has_caption || has_min_max_box || has_resizable_sysmenu);
    if (ex_style & WS_EX_APPWINDOW.0) == 0
        && (is_tool_window || ((style & WS_POPUP.0) != 0 && !is_app_chrome_window))
    {
        return true;
    }
    const WS_EX_NOACTIVATE_U32: u32 = 0x0800_0000;
    if (ex_style & WS_EX_NOACTIVATE_U32) != 0
        && (ex_style & WS_EX_APPWINDOW.0) == 0
        && !is_app_chrome_window
    {
        return true;
    }
    is_fg_or_owned
}

fn is_protected_topmost_candidate(hwnd: HWND) -> bool {
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 };
    if (ex & WS_EX_TOPMOST.0) == 0 {
        return false;
    }
    let cname = unsafe { win_class_str(hwnd) };
    if matches!(
        cname.as_str(),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "FluentBarOverlay" | "BattenBackdrop" | "BattenEdgePreview"
    ) {
        return false;
    }
    if is_our_window(hwnd) {
        return false;
    }
    if crate::taskbar::tray::is_tray_popup_layer(hwnd) {
        return true;
    }
    if cname.contains("IME")
        || cname.contains("Cicero")
        || cname.contains("Candidate")
        || cname.contains("Voice")
        || matches!(
            cname.as_str(),
            "#32768"
                | "tooltips_class32"
                | "MSCTFIME UI"
                | "NotifyIconOverflowWindow"
                | "TopLevelWindowForOverflowXamlIsland"
                | "Xaml_WindowedPopupClass"
                | "InputWindow"
                | "IPTip_Main_Window"
        )
    {
        return true;
    }
    let exe = window_exe_name(hwnd);
    if is_screenshot_tool_window(exe.as_deref(), &cname) {
        return true;
    }
    if matches!(
        exe.as_deref(),
        Some(
            "textinputhost.exe"
                | "inputapp.exe"
                | "ctfmon.exe"
                | "chxime.exe"
                | "shellexperiencehost.exe"
                | "startmenuexperiencehost.exe"
                | "searchhost.exe"
                | "screenclippinghost.exe"
        )
    ) {
        return true;
    }
    unsafe {
        if is_window_covering_its_monitor(hwnd) {
            return false;
        }
        let fg = GetForegroundWindow();
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let maximized = IsZoomed(hwnd).as_bool();
        is_protected_topmost_window_style(style, ex, maximized, cur_eq_fg_or_owned(hwnd, fg))
    }
}

unsafe fn cur_eq_fg_or_owned(hwnd: HWND, fg: HWND) -> bool {
    hwnd == fg || (!fg.0.is_null() && GetWindow(hwnd, GW_OWNER).unwrap_or_default() == fg)
}

pub fn find_lowest_protected_topmost_above(our_hwnd: HWND, scope_rect: RECT) -> Option<HWND> {
    find_lowest_protected_topmost_above_except(our_hwnd, scope_rect, HWND::default())
}

pub(crate) fn find_lowest_protected_topmost_above_except(
    our_hwnd: HWND,
    scope_rect: RECT,
    excluded: HWND,
) -> Option<HWND> {
    unsafe {
        let mut cur = GetTopWindow(None).unwrap_or_default();
        let mut lowest: Option<HWND> = None;
        for _ in 0..72 {
            if cur.0.is_null() {
                break;
            }
            if cur == our_hwnd || cur == excluded {
                cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
                continue;
            }
            if IsWindowVisible(cur).as_bool() && !is_window_cloaked_native(cur) {
                let ex = GetWindowLongPtrW(cur, GWL_EXSTYLE) as u32;
                if (ex & WS_EX_TOPMOST.0) == 0 {
                    break;
                }
                if is_our_window(cur) {
                    let cname = win_class_str(cur);
                    if (cname.starts_with("Batten") || cname.starts_with("FluentBar"))
                        && cname != "FluentBarOverlay"
                        && cname != "BattenBackdrop"
                        && cname != "BattenEdgePreview"
                    {
                        lowest = Some(cur);
                    }
                } else {
                    let mut rc = RECT::default();
                    let mut inter = RECT::default();
                    if GetWindowRect(cur, &mut rc).is_ok()
                        && windows::Win32::Graphics::Gdi::IntersectRect(&mut inter, &rc, &scope_rect)
                            .as_bool()
                        && is_protected_topmost_candidate(cur)
                    {
                        lowest = Some(cur);
                    }
                }
            }
            cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
        }
        lowest
    }
}

pub fn has_protected_topmost_above(our_hwnd: HWND, bar_rect: RECT) -> bool {
    find_lowest_protected_topmost_above(our_hwnd, bar_rect).is_some()
}

pub fn pick_lower_in_z_order(a: HWND, b: HWND) -> HWND {
    if a == b || a.0.is_null() {
        return b;
    }
    if b.0.is_null() {
        return a;
    }
    unsafe {
        let mut cur = GetTopWindow(None).unwrap_or_default();
        for _ in 0..256 {
            if cur.0.is_null() {
                break;
            }
            if cur == a {
                return b;
            }
            if cur == b {
                return a;
            }
            cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
        }
    }
    b
}

pub fn is_excluded_fullscreen_window(exe_lower: Option<&str>, class_name: &str, ex_style: u32) -> bool {
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 && (ex_style & WS_EX_APPWINDOW.0) == 0 {
        return true;
    }
    if matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Xaml_WindowedPopupClass"
            | "ApplicationFrameInputSinkWindow"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostIslandWindow"
            | "MultitaskingViewFrame"
            | "TaskSwitcherWnd"
    ) {
        return true;
    }
    if is_screenshot_tool_window(exe_lower, class_name) {
        return true;
    }
    if exe_lower == Some("batten.exe") && class_name != "FluentBarSettingsV3" {
        return true;
    }
    false
}

pub fn is_shell_taskbar_summon_foreground(exe_lower: Option<&str>, class_name: &str, _ex_style: u32) -> bool {
    if matches!(class_name, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
        return true;
    }
    if matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "MultitaskingViewFrame"
            | "TaskSwitcherWnd"
            | "XamlExplorerHostIslandWindow"
            | "ApplicationFrameInputSinkWindow"
    ) || is_screenshot_tool_window(exe_lower, class_name)
    {
        return false;
    }
    matches!(
        exe_lower,
        Some(
            "startmenuexperiencehost.exe"
                | "searchhost.exe"
                | "searchapp.exe"
                | "shellexperiencehost.exe"
        )
    )
}

fn is_maximized_framed_window(maximized: bool, style: u32) -> bool {
    maximized && ((style & WS_CAPTION.0) == WS_CAPTION.0 || (style & WS_THICKFRAME.0) != 0)
}

pub(crate) fn monitor_has_reserved_work_area(mon_bounds: RECT, work_area: RECT) -> bool {
    work_area.right > work_area.left
        && work_area.bottom > work_area.top
        && ((work_area.left - mon_bounds.left) >= 16
            || (work_area.top - mon_bounds.top) >= 16
            || (mon_bounds.right - work_area.right) >= 16
            || (mon_bounds.bottom - work_area.bottom) >= 16)
}

pub(crate) fn is_maximized_non_fullscreen_window(
    maximized: bool,
    style: u32,
    visible_rc: RECT,
    mon_bounds: RECT,
    work_area: RECT,
) -> bool {
    if !is_maximized_framed_window(maximized, style) {
        return false;
    }
    !(monitor_has_reserved_work_area(mon_bounds, work_area)
        && rect_covers_monitor_bounds(visible_rc, mon_bounds))
}

unsafe fn window_visible_bounds(hwnd: HWND, fallback: RECT) -> RECT {
    let mut ext = RECT::default();
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut ext as *mut _ as *mut _,
        std::mem::size_of::<RECT>() as u32,
    )
    .is_ok()
        && ext.right > ext.left
        && ext.bottom > ext.top
    {
        ext
    } else {
        fallback
    }
}

pub(crate) fn rect_covers_monitor_bounds(rc: RECT, mon_bounds: RECT) -> bool {
    rc.left <= mon_bounds.left + 2
        && rc.top <= mon_bounds.top + 2
        && rc.right >= mon_bounds.right - 2
        && rc.bottom >= mon_bounds.bottom - 2
}

pub(crate) fn rect_intersects_monitor_meaningfully(rc: RECT, mon_bounds: RECT) -> bool {
    let iw = (rc.right.min(mon_bounds.right) - rc.left.max(mon_bounds.left)).max(0);
    let ih = (rc.bottom.min(mon_bounds.bottom) - rc.top.max(mon_bounds.top)).max(0);
    iw >= 64 && ih >= 64
}

unsafe fn is_window_covering_its_monitor(hwnd: HWND) -> bool {
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() {
        return false;
    }
    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if hmon.0.is_null() {
        return false;
    }
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
        return false;
    }
    rect_covers_monitor_bounds(rc, mi.rcMonitor)
}

unsafe fn is_desktop_shell_host(hwnd: HWND) -> bool {
    if hwnd.0.is_null() || is_window_cloaked_native(hwnd) {
        return false;
    }
    let mut cls = [0u16; 32];
    let len = GetClassNameW(hwnd, &mut cls);
    if len != 7 {
        return false;
    }
    const PROGMAN: [u16; 7] = [0x0050, 0x0072, 0x006F, 0x0067, 0x006D, 0x0061, 0x006E];
    const WORKERW: [u16; 7] = [0x0057, 0x006F, 0x0072, 0x006B, 0x0065, 0x0072, 0x0057];
    if cls[..7] != PROGMAN && cls[..7] != WORKERW {
        return false;
    }
    FindWindowExW(
        hwnd,
        HWND::default(),
        windows::core::w!("SHELLDLL_DefView"),
        PCWSTR::null(),
    )
    .is_ok_and(|child| !child.0.is_null())
}

unsafe fn window_class_and_exe_if_fullscreen_candidate(hwnd: HWND) -> Option<(u32, u32, RECT)> {
    if hwnd.0.is_null()
        || is_our_chrome_window(hwnd)
        || !IsWindow(hwnd).as_bool()
        || !IsWindowVisible(hwnd).as_bool()
        || IsIconic(hwnd).as_bool()
        || is_window_cloaked_native(hwnd)
    {
        return None;
    }
    let mut cls = [0u16; 96];
    let len = GetClassNameW(hwnd, &mut cls);
    let cname = if len > 0 {
        String::from_utf16_lossy(&cls[..len as usize])
    } else {
        String::new()
    };
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let exe = window_exe_name(hwnd);
    if is_excluded_fullscreen_window(exe.as_deref(), &cname, ex_style) {
        return None;
    }
    const WS_EX_TRANSPARENT_U32: u32 = 0x0000_0020;
    const WS_EX_NOACTIVATE_U32: u32 = 0x0800_0000;
    if (ex_style & (WS_EX_TRANSPARENT_U32 | WS_EX_NOACTIVATE_U32)) != 0
        && (ex_style & WS_EX_APPWINDOW.0) == 0
    {
        return None;
    }
    if (ex_style & WS_EX_LAYERED.0) != 0
        && (ex_style & WS_EX_TOPMOST.0) != 0
        && (ex_style & WS_EX_APPWINDOW.0) == 0
    {
        return None;
    }
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() {
        return None;
    }
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    Some((style, ex_style, rc))
}

unsafe fn hwnd_looks_fullscreen_on_monitor_with_work_area(
    hwnd: HWND,
    mon: &MonitorDesc,
    work_area: RECT,
) -> bool {
    let Some((style, _ex_style, rc)) = window_class_and_exe_if_fullscreen_candidate(hwnd) else {
        return false;
    };
    if !rect_covers_monitor_bounds(rc, mon.bounds) {
        return false;
    }
    let maximized = IsZoomed(hwnd).as_bool();
    if !is_maximized_framed_window(maximized, style) {
        return true;
    }
    let visible_rc = window_visible_bounds(hwnd, rc);
    !is_maximized_non_fullscreen_window(maximized, style, visible_rc, mon.bounds, work_area)
}

unsafe fn hwnd_looks_fullscreen_on_monitor(hwnd: HWND, mon: &MonitorDesc) -> bool {
    hwnd_looks_fullscreen_on_monitor_with_work_area(hwnd, mon, mon.work_area())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FullscreenZScanStep {
    FullscreenMatch,
    BlockedByNonFullscreen,
    SkipFloatingTopmost,
}

pub(crate) fn classify_fullscreen_z_scan_window(
    covers_monitor: bool,
    is_maximized_framed: bool,
    is_topmost: bool,
    is_foreground: bool,
) -> FullscreenZScanStep {
    if covers_monitor && !is_maximized_framed {
        FullscreenZScanStep::FullscreenMatch
    } else if !is_topmost || is_foreground {
        FullscreenZScanStep::BlockedByNonFullscreen
    } else {
        FullscreenZScanStep::SkipFloatingTopmost
    }
}

pub fn active_fullscreen_hwnd_on_monitor_ex(
    mon: &MonitorDesc,
    allow_background_z_scan: bool,
) -> Option<HWND> {
    let work_area = mon.work_area();
    unsafe {
        let fg = GetForegroundWindow();
        if hwnd_looks_fullscreen_on_monitor_with_work_area(fg, mon, work_area) {
            return Some(fg);
        }
        if !fg.0.is_null()
            && !is_our_chrome_window(fg)
            && IsWindowVisible(fg).as_bool()
            && !IsIconic(fg).as_bool()
            && !is_window_cloaked_native(fg)
            && MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST).0 as isize == mon.handle
        {
            let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
            if !is_maximized_framed_window(IsZoomed(fg).as_bool(), style) {
                #[link(name = "shell32")]
                extern "system" {
                    fn SHQueryUserNotificationState(pquns: *mut i32) -> windows::core::HRESULT;
                }
                let mut quns = 0i32;
                // QUNS_BUSY can also describe presentation settings, independently of this window.
                if SHQueryUserNotificationState(&mut quns).is_ok()
                    && quns == windows::Win32::UI::Shell::QUNS_RUNNING_D3D_FULL_SCREEN.0
                {
                    let mut cls = [0u16; 96];
                    let len = GetClassNameW(fg, &mut cls);
                    let cname = if len > 0 {
                        String::from_utf16_lossy(&cls[..len as usize])
                    } else {
                        String::new()
                    };
                    let ex_style = GetWindowLongPtrW(fg, GWL_EXSTYLE) as u32;
                    let exe = window_exe_name(fg);
                    if !is_excluded_fullscreen_window(exe.as_deref(), &cname, ex_style) {
                        return Some(fg);
                    }
                }
            }
        }
        if allow_background_z_scan {
            let mut cur = GetTopWindow(None).unwrap_or_default();
            let mut walked = 0usize;
            let mut inspected_visible = 0usize;
            while !cur.0.is_null() && walked < 4096 && inspected_visible < 128 {
                walked += 1;
                if IsWindowVisible(cur).as_bool() && !IsIconic(cur).as_bool() {
                    let mut rc_pre = RECT::default();
                    if GetWindowRect(cur, &mut rc_pre).is_ok()
                        && rect_intersects_monitor_meaningfully(rc_pre, mon.bounds)
                    {
                        inspected_visible += 1;
                        if is_desktop_shell_host(cur) {
                            // Desktop sits at HWND_BOTTOM behind normal/fullscreen windows unless Win+D raised it.
                            break;
                        }
                        if let Some((style, ex_style, rc)) = window_class_and_exe_if_fullscreen_candidate(cur) {
                            if rect_intersects_monitor_meaningfully(rc, mon.bounds) {
                                let covers_mon = rect_covers_monitor_bounds(rc, mon.bounds);
                                if !covers_mon
                                    && !rect_intersects_monitor_meaningfully(
                                        window_visible_bounds(cur, rc),
                                        mon.bounds,
                                    )
                                {
                                    cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
                                    continue;
                                }
                                let maximized = IsZoomed(cur).as_bool();
                                let is_max_non_fs = if covers_mon && is_maximized_framed_window(maximized, style) {
                                    let visible_rc = window_visible_bounds(cur, rc);
                                    is_maximized_non_fullscreen_window(
                                        maximized,
                                        style,
                                        visible_rc,
                                        mon.bounds,
                                        work_area,
                                    )
                                } else {
                                    is_maximized_framed_window(maximized, style)
                                };
                                let step = classify_fullscreen_z_scan_window(
                                    covers_mon,
                                    is_max_non_fs,
                                    (ex_style & WS_EX_TOPMOST.0) != 0,
                                    cur == fg,
                                );
                                match step {
                                    FullscreenZScanStep::FullscreenMatch => return Some(cur),
                                    FullscreenZScanStep::BlockedByNonFullscreen => break,
                                    FullscreenZScanStep::SkipFloatingTopmost => {}
                                }
                            }
                        }
                    }
                }
                cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
            }
        }
    }
    None
}

pub fn active_fullscreen_hwnd_on_monitor(mon: &MonitorDesc) -> Option<HWND> {
    active_fullscreen_hwnd_on_monitor_ex(mon, true)
}

pub fn is_fullscreen_active_on_monitor(mon: &MonitorDesc) -> bool {
    active_fullscreen_hwnd_on_monitor(mon).is_some()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MonitorWindowOccupancy {
    pub has_maximized: bool,
    pub overlaps_bar: bool,
}

pub(crate) fn classify_window_occupancy(
    win_rc: RECT,
    bar_rc: RECT,
    mon_bounds: RECT,
    mon_work: RECT,
    is_zoomed: bool,
) -> (bool, bool) {
    let inter_w = win_rc.right.min(bar_rc.right) - win_rc.left.max(bar_rc.left);
    let inter_h = win_rc.bottom.min(bar_rc.bottom) - win_rc.top.max(bar_rc.top);
    let overlaps_bar = inter_w >= 2 && inter_h >= 2;
    let win_w = (win_rc.right - win_rc.left).max(0);
    let win_h = (win_rc.bottom - win_rc.top).max(0);
    let work_w = (mon_work.right - mon_work.left).max(1);
    let work_h = (mon_work.bottom - mon_work.top).max(1);
    let fills_work = win_w >= (work_w * 96) / 100
        && win_h >= (work_h * 92) / 100
        && rect_intersects_monitor_meaningfully(win_rc, mon_bounds);
    (is_zoomed || fills_work, overlaps_bar)
}

pub fn query_monitor_window_occupancy(mon: &MonitorDesc, bar_rc: RECT) -> MonitorWindowOccupancy {
    use windows::Win32::UI::WindowsAndMessaging::{GetLayeredWindowAttributes, LWA_ALPHA};
    let mut out = MonitorWindowOccupancy::default();
    let mon_work = mon.work_area();
    unsafe {
        let mut cur = GetTopWindow(None).unwrap_or_default();
        let mut checked = 0usize;
        while !cur.0.is_null() && checked < 128 {
            let next = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
            checked += 1;
            let hwnd = cur;
            cur = next;
            if is_our_chrome_window(hwnd)
                || !IsWindowVisible(hwnd).as_bool()
                || IsIconic(hwnd).as_bool()
                || is_window_cloaked_native(hwnd)
            {
                continue;
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_TOOLWINDOW.0) != 0 && (ex & WS_EX_APPWINDOW.0) == 0 {
                continue;
            }
            if (ex & WS_EX_LAYERED.0) != 0 {
                let mut alpha = 255u8;
                let mut flags = windows::Win32::UI::WindowsAndMessaging::LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
                if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)).is_ok()
                    && (flags.0 & LWA_ALPHA.0) != 0
                    && alpha == 0
                {
                    continue;
                }
            }
            let cname = win_class_str(hwnd);
            if matches!(
                cname.as_str(),
                "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Progman"
                    | "WorkerW"
                    | "Windows.UI.Core.CoreWindow"
                    | "ApplicationManager_ImmersiveShellWindow"
                    | "ApplicationManager_DesktopShellWindow"
                    | "EdgeUiInputTopWndClass"
                    | "EdgeUiInputWndClass"
                    | "NativeHWNDHost"
                    | "ForegroundStaging"
            ) {
                continue;
            }
            let mut rc = RECT::default();
            let got_dwm = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut rc as *mut _ as *mut _,
                std::mem::size_of::<RECT>() as u32,
            )
            .is_ok();
            if !got_dwm && GetWindowRect(hwnd, &mut rc).is_err() {
                continue;
            }
            if (rc.right - rc.left) < 80 || (rc.bottom - rc.top) < 60 {
                continue;
            }
            if !rect_intersects_monitor_meaningfully(rc, mon.bounds) {
                continue;
            }
            let same_mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize == mon.handle;
            let zoomed = same_mon && IsZoomed(hwnd).as_bool();
            let (is_max, overlaps) = classify_window_occupancy(rc, bar_rc, mon.bounds, mon_work, zoomed);
            out.has_maximized |= is_max;
            out.overlaps_bar |= overlaps;
            if out.has_maximized && out.overlaps_bar {
                break;
            }
        }
    }
    out
}

pub(crate) fn is_remote_control_exe(exe_lower: &str) -> bool {
    matches!(
        exe_lower,
        "rustdesk.exe"
            | "uuremote.exe"
            | "todesk.exe"
            | "sunloginclient.exe"
            | "parsec.exe"
            | "parsecd.exe"
            | "teamviewer.exe"
            | "anydesk.exe"
            | "moonlight.exe"
    )
}

pub fn is_remote_control_session_active() -> bool {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};
    unsafe {
        if GetSystemMetrics(SM_REMOTESESSION) != 0 {
            return true;
        }
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        if snap.is_invalid() {
            return false;
        }
        let mut pe = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = false;
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let len = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                let name = String::from_utf16_lossy(&pe.szExeFile[..len]).to_ascii_lowercase();
                if is_remote_control_exe(&name) {
                    found = true;
                    break;
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

pub fn is_hwnd_still_fullscreen_on_monitor(hwnd: HWND, mon: &MonitorDesc) -> bool {
    unsafe { hwnd_looks_fullscreen_on_monitor(hwnd, mon) }
}

pub fn is_summoned_fullscreen_hwnd_alive_on_monitor(hwnd: HWND, mon: &MonitorDesc) -> bool {
    unsafe {
        if hwnd.0.is_null()
            || is_our_chrome_window(hwnd)
            || !IsWindow(hwnd).as_bool()
            || !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || is_window_cloaked_native(hwnd)
        {
            return false;
        }
        if MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize == mon.handle {
            return true;
        }
        let mut rc = RECT::default();
        GetWindowRect(hwnd, &mut rc).is_ok()
            && rect_intersects_monitor_meaningfully(rc, mon.bounds)
    }
}

pub fn is_current_process_elevated() -> bool {
    use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut tok = windows::Win32::Foundation::HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            tok,
            TokenElevation,
            Some(&mut elev as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(tok);
        ok && elev.TokenIsElevated != 0
    }
}

pub fn is_window_elevated(hwnd: HWND) -> bool {
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, HANDLE};
    use windows::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel,
        TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::OpenProcessToken;
    if hwnd.0.is_null() {
        return false;
    }
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let h = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) => h,
            Err(_) => return GetLastError() == ERROR_ACCESS_DENIED,
        };
        let mut tok = HANDLE::default();
        if OpenProcessToken(h, TOKEN_QUERY, &mut tok).is_err() {
            let denied = GetLastError() == ERROR_ACCESS_DENIED;
            let _ = CloseHandle(h);
            return denied;
        }
        let _ = CloseHandle(h);
        let mut need_len = 0u32;
        let _ = GetTokenInformation(tok, TokenIntegrityLevel, None, 0, &mut need_len);
        if need_len == 0 {
            let _ = CloseHandle(tok);
            return false;
        }
        let mut buf = vec![0u64; (need_len as usize).div_ceil(8)];
        let buf_bytes = (buf.len() * 8) as u32;
        let ok = GetTokenInformation(
            tok,
            TokenIntegrityLevel,
            Some(buf.as_mut_ptr() as *mut _),
            buf_bytes,
            &mut need_len,
        )
        .is_ok();
        let _ = CloseHandle(tok);
        if !ok || (need_len as usize) < std::mem::size_of::<TOKEN_MANDATORY_LABEL>() {
            return false;
        }
        let label = &*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL);
        if label.Label.Sid.0.is_null() {
            return false;
        }
        let cnt = *GetSidSubAuthorityCount(label.Label.Sid);
        if cnt == 0 {
            return false;
        }
        let rid = *GetSidSubAuthority(label.Label.Sid, (cnt - 1) as u32);
        rid >= 0x3000
    }
}

fn combine_handoff_flags(handoff_hwnd: HWND, extra_flags: &str) -> String {
    let extra = extra_flags.trim();
    if handoff_hwnd.0.is_null() {
        extra.to_string()
    } else if extra.is_empty() {
        format!("--handoff-hwnd {}", handoff_hwnd.0 as isize)
    } else {
        format!("{extra} --handoff-hwnd {}", handoff_hwnd.0 as isize)
    }
}

pub fn restart_as_admin() -> bool {
    restart_as_admin_with_flags("")
}

pub fn restart_as_admin_for_hwnd_with_flags(handoff_hwnd: HWND, extra_flags: &str) -> bool {
    restart_as_admin_with_flags(&combine_handoff_flags(handoff_hwnd, extra_flags))
}

pub fn restart_as_admin_for_handoff(
    handoff_hwnd: Option<HWND>,
    wait_pid: Option<u32>,
    extra_flags: &str,
) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let pid = wait_pid.unwrap_or_else(std::process::id);
    let combined = match handoff_hwnd {
        Some(h) if !h.0.is_null() => combine_handoff_flags(h, extra_flags),
        _ => extra_flags.trim().to_string(),
    };
    let arg_str = if combined.is_empty() {
        format!("--replace-existing --wait-pid {pid}")
    } else {
        format!("--replace-existing --wait-pid {pid} {combined}")
    };
    let op = to_wide("runas");
    let file = to_wide(&exe.to_string_lossy());
    let params = to_wide(&arg_str);
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

pub fn restart_as_admin_with_flags(extra_flags: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let extra = extra_flags.trim();
    let arg_str = if extra.is_empty() {
        format!("--replace-existing --wait-pid {}", std::process::id())
    } else {
        format!("--replace-existing --wait-pid {} {}", std::process::id(), extra)
    };
    let op = to_wide("runas");
    let file = to_wide(&exe.to_string_lossy());
    let params = to_wide(&arg_str);
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

pub fn restart_same_privilege() -> bool {
    restart_same_privilege_with_flags("")
}

pub fn restart_same_privilege_for_hwnd(handoff_hwnd: HWND) -> bool {
    restart_same_privilege_for_hwnd_with_flags(handoff_hwnd, "")
}

pub fn restart_same_privilege_for_hwnd_with_flags(handoff_hwnd: HWND, extra_flags: &str) -> bool {
    restart_same_privilege_with_flags(&combine_handoff_flags(handoff_hwnd, extra_flags))
}

pub fn restart_same_privilege_with_flags(extra_flags: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    launch_exe_same_privilege_with_flags(&exe, extra_flags)
}

pub fn launch_exe_same_privilege_for_hwnd_with_flags(
    exe: &Path,
    handoff_hwnd: HWND,
    extra_flags: &str,
) -> bool {
    launch_exe_same_privilege_with_flags(exe, &combine_handoff_flags(handoff_hwnd, extra_flags))
}

pub fn launch_exe_same_privilege_with_flags(exe: &Path, extra_flags: &str) -> bool {
    let extra = extra_flags.trim();
    let arg_str = if extra.is_empty() {
        format!("--replace-existing --wait-pid {}", std::process::id())
    } else {
        format!("--replace-existing --wait-pid {} {}", std::process::id(), extra)
    };
    let op = to_wide("open");
    let file = to_wide(&exe.to_string_lossy());
    let params = to_wide(&arg_str);
    let dir_wide = exe.parent().map(|p| to_wide(&p.to_string_lossy()));
    let dir_ptr = dir_wide
        .as_ref()
        .map(|w| PCWSTR(w.as_ptr()))
        .unwrap_or(PCWSTR::null());
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params.as_ptr()),
            dir_ptr,
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

pub fn launch_installer_same_privilege(installer: &Path, args: &str) -> bool {
    let op = to_wide("open");
    let file = to_wide(&installer.to_string_lossy());
    let params = to_wide(args);
    let dir_wide = installer.parent().map(|p| to_wide(&p.to_string_lossy()));
    let dir_ptr = dir_wide
        .as_ref()
        .map(|w| PCWSTR(w.as_ptr()))
        .unwrap_or(PCWSTR::null());
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params.as_ptr()),
            dir_ptr,
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

pub fn pick_update_exe_file(owner: HWND, zh: bool) -> Option<PathBuf> {
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let mut file_buf = [0u16; 520];
    let filter = to_wide(if zh {
        "Batten 可执行文件 (*.exe)\0*.exe\0所有文件 (*.*)\0*.*\0\0"
    } else {
        "Batten Executable (*.exe)\0*.exe\0All Files (*.*)\0*.*\0\0"
    });
    let title = to_wide(if zh {
        "选择 Batten 更新安装包 (.exe)"
    } else {
        "Select Batten Update Executable (.exe)"
    });
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut ofn).as_bool() } {
        let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let path = String::from_utf16_lossy(&file_buf[..len]);
        if !path.trim().is_empty() {
            return Some(PathBuf::from(path));
        }
    }
    None
}

pub fn pick_notif_sound_wav_file(owner: HWND, zh: bool) -> Option<PathBuf> {
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let mut file_buf = [0u16; 520];
    let filter = to_wide(if zh {
        "WAV 音频文件 (*.wav)\0*.wav\0所有文件 (*.*)\0*.*\0\0"
    } else {
        "WAV Audio (*.wav)\0*.wav\0All Files (*.*)\0*.*\0\0"
    });
    let title = to_wide(if zh {
        "选择自定义提示音 (.wav)"
    } else {
        "Select Custom Notification Sound (.wav)"
    });
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut ofn).as_bool() } {
        let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let path = String::from_utf16_lossy(&file_buf[..len]);
        if !path.trim().is_empty() {
            return Some(PathBuf::from(path));
        }
    }
    None
}

pub fn restart_as_standard_user() -> bool {
    restart_as_standard_user_with_flags("")
}

pub fn restart_as_standard_user_for_hwnd_with_flags(handoff_hwnd: HWND, extra_flags: &str) -> bool {
    restart_as_standard_user_with_flags(&combine_handoff_flags(handoff_hwnd, extra_flags))
}

pub fn restart_as_standard_user_with_flags(extra_flags: &str) -> bool {
    use windows::Win32::Security::{TOKEN_DUPLICATE, TOKEN_QUERY};
    use windows::Win32::System::Threading::{OpenProcessToken, PROCESS_INFORMATION, STARTUPINFOW};

    #[link(name = "advapi32")]
    extern "system" {
        fn DuplicateTokenEx(
            hExistingToken: HANDLE,
            dwDesiredAccess: u32,
            lpTokenAttributes: *const std::ffi::c_void,
            ImpersonationLevel: i32,
            TokenType: i32,
            phNewToken: *mut HANDLE,
        ) -> BOOL;
        fn CreateProcessWithTokenW(
            hToken: HANDLE,
            dwLogonFlags: u32,
            lpApplicationName: PCWSTR,
            lpCommandLine: PWSTR,
            dwCreationFlags: u32,
            lpEnvironment: *const std::ffi::c_void,
            lpCurrentDirectory: PCWSTR,
            lpStartupInfo: *const STARTUPINFOW,
            lpProcessInformation: *mut PROCESS_INFORMATION,
        ) -> BOOL;
    }

    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    unsafe {
        let shell = GetShellWindow();
        if shell.0.is_null() {
            return false;
        }
        let mut shell_pid = 0u32;
        GetWindowThreadProcessId(shell, Some(&mut shell_pid));
        if shell_pid == 0 {
            return false;
        }
        let Ok(h_proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, shell_pid) else {
            return false;
        };
        let mut h_tok = HANDLE::default();
        let tok_ok = OpenProcessToken(h_proc, TOKEN_DUPLICATE | TOKEN_QUERY, &mut h_tok).is_ok();
        let _ = CloseHandle(h_proc);
        if !tok_ok || h_tok.0.is_null() {
            return false;
        }
        let mut h_primary = HANDLE::default();
        // TOKEN_ASSIGN_PRIMARY | TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_SESSIONID
        let desired = 0x0001 | 0x0002 | 0x0008 | 0x0080 | 0x0100;
        let dup_ok = DuplicateTokenEx(
            h_tok,
            desired,
            std::ptr::null(),
            2, // SecurityImpersonation
            1, // TokenPrimary
            &mut h_primary,
        )
        .as_bool();
        let _ = CloseHandle(h_tok);
        if !dup_ok || h_primary.0.is_null() {
            return false;
        }
        let extra = extra_flags.trim();
        let arg_str = if extra.is_empty() {
            format!("\"{}\" --replace-existing --wait-pid {}", exe.display(), std::process::id())
        } else {
            format!(
                "\"{}\" --replace-existing --wait-pid {} {}",
                exe.display(),
                std::process::id(),
                extra
            )
        };
        let mut cmd = to_wide(&arg_str);
        let si = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        let ok = CreateProcessWithTokenW(
            h_primary,
            0,
            PCWSTR::null(),
            PWSTR(cmd.as_mut_ptr()),
            0,
            std::ptr::null(),
            PCWSTR::null(),
            &si,
            &mut pi,
        )
        .as_bool();
        let _ = CloseHandle(h_primary);
        if ok {
            if !pi.hThread.0.is_null() {
                let _ = CloseHandle(pi.hThread);
            }
            if !pi.hProcess.0.is_null() {
                let _ = CloseHandle(pi.hProcess);
            }
        }
        ok
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayTopology {
    Internal,
    Clone,
    Extend,
    External,
}

pub fn query_display_topology() -> Option<DisplayTopology> {
    for _ in 0..3 {
        let mut n_paths = 0u32;
        let mut n_modes = 0u32;
        unsafe {
            if GetDisplayConfigBufferSizes(QDC_DATABASE_CURRENT, &mut n_paths, &mut n_modes)
                != ERROR_SUCCESS
            {
                return None;
            }
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); (n_paths as usize).max(1)];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); (n_modes as usize).max(1)];
            let mut topo = DISPLAYCONFIG_TOPOLOGY_ID::default();
            let rc = QueryDisplayConfig(
                QDC_DATABASE_CURRENT,
                &mut n_paths,
                paths.as_mut_ptr(),
                &mut n_modes,
                modes.as_mut_ptr(),
                Some(&mut topo),
            );
            if rc == ERROR_SUCCESS {
                return match topo.0 as u32 {
                    1 => Some(DisplayTopology::Internal),
                    2 => Some(DisplayTopology::Clone),
                    4 => Some(DisplayTopology::Extend),
                    8 => Some(DisplayTopology::External),
                    _ => None,
                };
            }
            if rc != ERROR_INSUFFICIENT_BUFFER {
                return None;
            }
        }
    }
    None
}

pub fn set_display_topology(topo: DisplayTopology) -> bool {
    let (flag, arg) = match topo {
        DisplayTopology::Internal => (SDC_TOPOLOGY_INTERNAL, "/internal"),
        DisplayTopology::Clone => (SDC_TOPOLOGY_CLONE, "/clone"),
        DisplayTopology::Extend => (SDC_TOPOLOGY_EXTEND, "/extend"),
        DisplayTopology::External => (SDC_TOPOLOGY_EXTERNAL, "/external"),
    };
    let rc = unsafe { SetDisplayConfig(None, None, flag | SDC_APPLY) };
    if rc == 0 {
        return true;
    }
    try_shell_open("DisplaySwitch.exe", Some(arg))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileManagerOverride {
    pub exe_path: String,
    pub exe_key: String,
    pub display_name: String,
    pub home_args: Option<String>,
    pub folder_args: Option<String>,
}

fn expand_percent_env_vars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if !var_name.is_empty() && !var_name.contains(['\\', '/', '"', ' ']) {
                if let Ok(val) = std::env::var(var_name) {
                    out.push_str(&val);
                    rest = &after_start[end + 1..];
                    continue;
                }
            }
            out.push('%');
            out.push_str(var_name);
            out.push('%');
            rest = &after_start[end + 1..];
        } else {
            out.push('%');
            out.push_str(after_start);
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Parses a Windows shell registry `command` value into `(exe_path, remaining_args)`.
pub fn parse_registry_command_line(raw: &str) -> Option<(String, Option<String>)> {
    let expanded = expand_percent_env_vars(raw.trim());
    let s = expanded.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(after_quote) = s.strip_prefix('"') {
        let close = after_quote.find('"')?;
        let exe = after_quote[..close].trim().to_string();
        if exe.is_empty() {
            return None;
        }
        let rem = after_quote[close + 1..].trim();
        let args = if rem.is_empty() {
            None
        } else {
            Some(rem.to_string())
        };
        return Some((exe, args));
    }
    let lower = s.to_ascii_lowercase();
    if let Some(exe_idx) = lower.find(".exe") {
        let split_at = exe_idx + 4;
        if s[split_at..].is_empty()
            || s[split_at..].chars().next().is_some_and(|c| c.is_whitespace())
        {
            let exe = s[..split_at].trim().to_string();
            let rem = s[split_at..].trim();
            let args = if rem.is_empty() {
                None
            } else {
                Some(rem.to_string())
            };
            return Some((exe, args));
        }
    }
    let (exe, rem) = match s.split_once(char::is_whitespace) {
        Some((e, r)) => (e.trim().to_string(), r.trim()),
        None => (s.to_string(), ""),
    };
    if exe.is_empty() {
        return None;
    }
    Some((
        exe,
        if rem.is_empty() {
            None
        } else {
            Some(rem.to_string())
        },
    ))
}

/// Expands a registry folder command template (e.g. `"%1"`, `%V`, `--open "%L"`) with `folder`.
pub fn expand_folder_command_args(template: Option<&str>, folder: &str) -> String {
    let quoted = format!("\"{folder}\"");
    let Some(raw) = template.map(str::trim).filter(|t| !t.is_empty()) else {
        return quoted;
    };
    let mut replaced = raw.to_string();
    let mut did_replace = false;
    for tok in ["\"%1\"", "\"%V\"", "\"%v\"", "\"%L\"", "\"%l\""] {
        if replaced.contains(tok) {
            replaced = replaced.replace(tok, &quoted);
            did_replace = true;
        }
    }
    for tok in ["%1", "%V", "%v", "%L", "%l"] {
        if replaced.contains(tok) {
            replaced = replaced.replace(tok, &quoted);
            did_replace = true;
        }
    }
    if did_replace {
        replaced
    } else {
        format!("{replaced} {quoted}")
    }
}

/// Checks whether `path` refers to the built-in Windows File Explorer shortcut or AUMID.
pub fn is_file_explorer_shortcut_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.eq_ignore_ascii_case("Microsoft.Windows.Explorer") {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.ends_with("\\file explorer.lnk")
        || lower == "file explorer.lnk"
        || trimmed.ends_with("\\文件资源管理器.lnk")
        || trimmed == "文件资源管理器.lnk"
}

fn read_hkcu_default_sz(subkey: &str) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY, REG_EXPAND_SZ, REG_VALUE_TYPE};
    let sub_w = to_wide(subkey);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut val_type = REG_VALUE_TYPE::default();
        let mut bytes: u32 = 0;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR::null(),
            None,
            Some(&mut val_type),
            None,
            Some(&mut bytes),
        )
        .is_ok();
        let out = if ok
            && bytes >= 2
            && (val_type == REG_SZ || val_type == REG_EXPAND_SZ)
        {
            let mut buf = vec![0u16; (bytes as usize + 1) / 2 + 1];
            let mut sz = (buf.len() * 2) as u32;
            if RegQueryValueExW(
                hkey,
                PCWSTR::null(),
                None,
                Some(&mut val_type),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut sz),
            )
            .is_ok()
            {
                let u16_len = ((sz as usize) / 2).min(buf.len());
                let nul_end = buf[..u16_len]
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(u16_len);
                let s = String::from_utf16_lossy(&buf[..nul_end]).trim().to_string();
                if s.is_empty() {
                    None
                } else {
                    Some(s)
                }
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

fn is_third_party_file_manager_exe(exe_path: &str) -> bool {
    let p = Path::new(exe_path);
    if !p.is_file() {
        return false;
    }
    let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let lower = fname.to_ascii_lowercase();
    lower.ends_with(".exe")
        && !matches!(
            lower.as_str(),
            "explorer.exe"
                | "cmd.exe"
                | "rundll32.exe"
                | "conhost.exe"
                | "powershell.exe"
                | "pwsh.exe"
                | "wscript.exe"
        )
}

fn capitalize_stem_display_name(exe_path: &str) -> String {
    let stem = Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Explorer");
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {
            format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
        }
        Some(_) => stem.to_string(),
        None => "Explorer".to_string(),
    }
}

/// Detects whether a third-party file manager (e.g. Arke, Files, DOpus, OneCommander)
/// has overridden File Explorer or `Folder\shell\open` under `HKCU\Software\Classes`.
pub fn detect_file_manager_override() -> Option<FileManagerOverride> {
    let clsid_cmd = read_hkcu_default_sz(
        "Software\\Classes\\CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\\shell\\opennewwindow\\command",
    )
    .or_else(|| {
        read_hkcu_default_sz(
            "Software\\Classes\\CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\\shell\\open\\command",
        )
    });
    let folder_cmd = read_hkcu_default_sz("Software\\Classes\\Folder\\shell\\open\\command")
        .or_else(|| read_hkcu_default_sz("Software\\Classes\\Directory\\shell\\open\\command"));

    let parsed_clsid = clsid_cmd
        .as_deref()
        .and_then(parse_registry_command_line)
        .filter(|(exe, _)| is_third_party_file_manager_exe(exe));
    let parsed_folder = folder_cmd
        .as_deref()
        .and_then(parse_registry_command_line)
        .filter(|(exe, _)| is_third_party_file_manager_exe(exe));

    let (exe_path, primary_args) = parsed_clsid.clone().or_else(|| parsed_folder.clone())?;
    let exe_key = Path::new(&exe_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("explorer.exe")
        .to_ascii_lowercase();
    let display_name = capitalize_stem_display_name(&exe_path);

    let has_folder_placeholder = |s: &str| {
        s.contains("%1")
            || s.contains("%V")
            || s.contains("%v")
            || s.contains("%L")
            || s.contains("%l")
    };
    let home_args = primary_args.filter(|a| !has_folder_placeholder(a));
    let folder_args = parsed_folder
        .filter(|(f_exe, _)| f_exe.eq_ignore_ascii_case(&exe_path))
        .and_then(|(_, f_args)| f_args)
        .or_else(|| Some("\"%1\"".to_string()));

    Some(FileManagerOverride {
        exe_path,
        exe_key,
        display_name,
        home_args,
        folder_args,
    })
}

struct ComStaGuard(bool);

impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

pub(crate) unsafe fn acquire_explorer_shell_dispatch_in_com() -> Option<IShellDispatch2> {
    use core::ffi::c_void;
    use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl};

    #[repr(C)]
    struct ShellBrowserVtbl {
        base: IUnknown_Vtbl,
        _get_window: usize,
        _context_sensitive_help: usize,
        _insert_menus_sb: usize,
        _set_menu_sb: usize,
        _remove_menus_sb: usize,
        _set_status_text_sb: usize,
        _enable_modeless_sb: usize,
        _translate_accelerator_sb: usize,
        _browse_object: usize,
        _get_view_state_stream: usize,
        _get_control_window: usize,
        _send_control_msg: usize,
        query_active_shell_view:
            unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
        _on_view_window_active: usize,
        _set_toolbar_items: usize,
    }

    #[repr(C)]
    struct ShellViewVtbl {
        base: IUnknown_Vtbl,
        _get_window: usize,
        _context_sensitive_help: usize,
        _translate_accelerator: usize,
        _enable_modeless: usize,
        _ui_activate: usize,
        _refresh: usize,
        _create_view_window: usize,
        _destroy_view_window: usize,
        _get_current_info: usize,
        _add_property_sheet_pages: usize,
        _save_view_state: usize,
        _select_item: usize,
        get_item_object:
            unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void) -> HRESULT,
    }

    const IID_ISHELLBROWSER: GUID = GUID::from_u128(0x000214e2_0000_0000_c000_000000000046);

    let shell_windows =
        CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()?;
    let empty = VARIANT::default();
    let mut desktop_hwnd = 0i32;
    let desktop_disp = shell_windows
        .FindWindowSW(
            &empty,
            &empty,
            SWC_DESKTOP,
            &mut desktop_hwnd,
            SWFO_NEEDDISPATCH,
        )
        .ok()?;
    let sp = desktop_disp.cast::<IServiceProvider>().ok()?;
    let mut browser_raw: *mut c_void = std::ptr::null_mut();
    let hr = (Interface::vtable(&sp).QueryService)(
        sp.as_raw(),
        &SID_STopLevelBrowser,
        &IID_ISHELLBROWSER,
        &mut browser_raw,
    );
    if hr.is_err() || browser_raw.is_null() {
        return None;
    }
    let browser = IUnknown::from_raw(browser_raw);

    let mut view_raw: *mut c_void = std::ptr::null_mut();
    let bvtbl = &*(*(browser.as_raw() as *const *const ShellBrowserVtbl));
    let hr = (bvtbl.query_active_shell_view)(browser.as_raw(), &mut view_raw);
    if hr.is_err() || view_raw.is_null() {
        return None;
    }
    let view = IUnknown::from_raw(view_raw);

    // IShellView::GetItemObject(SVGIO_BACKGROUND) requires IDispatch::IID on the desktop view;
    // requesting IShellFolderViewDual::IID directly returns E_NOINTERFACE.
    let mut view_disp_raw: *mut c_void = std::ptr::null_mut();
    let vvtbl = &*(*(view.as_raw() as *const *const ShellViewVtbl));
    let hr = (vvtbl.get_item_object)(
        view.as_raw(),
        SVGIO_BACKGROUND.0 as u32,
        &IDispatch::IID,
        &mut view_disp_raw,
    );
    if hr.is_err() || view_disp_raw.is_null() {
        return None;
    }
    let view_disp = IDispatch::from_raw(view_disp_raw);
    let view_dual: IShellFolderViewDual = view_disp.cast().ok()?;
    let app_disp = view_dual.Application().ok()?;
    app_disp.cast::<IShellDispatch2>().ok()
}

/// Executes a target via the desktop Explorer's `IShellDispatch2::ShellExecute`
/// so launched apps & COM verbs run cleanly at Medium IL with HKCU class visibility.
fn shell_exec_via_explorer_with_show(
    target: &str,
    args: Option<&str>,
    dir: Option<&str>,
    verb: Option<&str>,
    show_cmd: i32,
) -> bool {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let com_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _com_guard = ComStaGuard(com_hr.is_ok());
        let Some(shell_disp) = acquire_explorer_shell_dispatch_in_com() else {
            return false;
        };
        let v_args = args.map(VARIANT::from).unwrap_or_default();
        let v_dir = dir.map(VARIANT::from).unwrap_or_default();
        let v_verb = verb.map(VARIANT::from).unwrap_or_default();
        let v_show = VARIANT::from(show_cmd);
        shell_disp
            .ShellExecute(&BSTR::from(target), &v_args, &v_dir, &v_verb, &v_show)
            .is_ok()
    }
}

pub fn shell_exec_via_explorer(
    target: &str,
    args: Option<&str>,
    dir: Option<&str>,
    verb: Option<&str>,
) -> bool {
    shell_exec_via_explorer_with_show(target, args, dir, verb, SW_SHOWNORMAL.0)
}

pub fn shell_exec_via_explorer_hidden(
    target: &str,
    args: Option<&str>,
    dir: Option<&str>,
    verb: Option<&str>,
) -> bool {
    shell_exec_via_explorer_with_show(target, args, dir, verb, SW_HIDE.0)
}

/// Launches the active file manager (third-party override if present, else File Explorer).
pub fn open_default_file_manager() -> bool {
    if let Some(ov) = detect_file_manager_override() {
        let dir = Path::new(&ov.exe_path)
            .parent()
            .filter(|p| p.is_dir())
            .map(|p| p.to_string_lossy().to_string());
        if is_current_process_elevated()
            && shell_exec_via_explorer(
                &ov.exe_path,
                ov.home_args.as_deref(),
                dir.as_deref(),
                None,
            )
        {
            return true;
        }
        return try_shell_open_raw(&ov.exe_path, ov.home_args.as_deref());
    }
    if is_current_process_elevated() && shell_exec_via_explorer("explorer.exe", None, None, None) {
        return true;
    }
    try_shell_open_raw("explorer.exe", None)
}

/// Launches a protocol URI (`ntqq-notification://...`, `ms-settings:...`, etc.) at Medium IL
/// via desktop Explorer when running elevated, falling back to `ShellExecuteW`.
pub fn shell_open_uri_deelevated(uri: &str) -> bool {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return false;
    }
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    if is_current_process_elevated()
        && (shell_exec_via_explorer(trimmed, None, None, Some("open"))
            || shell_exec_via_explorer(trimmed, None, None, None))
    {
        return true;
    }
    try_shell_open_raw(trimmed, None)
}

/// Launches `target` at Medium IL via Explorer when elevated, falling back to `ShellExecuteW`.
pub fn shell_open_deelevated(target: &str, args: Option<&str>) -> bool {
    shell_open_deelevated_in_dir(target, args, None)
}

/// Launches `target` in an optional `working_dir` at Medium IL via Explorer when elevated, falling back to `ShellExecuteW`.
pub fn shell_open_deelevated_in_dir(
    target: &str,
    args: Option<&str>,
    working_dir: Option<&str>,
) -> bool {
    shell_open_deelevated_in_dir_with_show(target, args, working_dir, false)
}

/// Launches `target` hidden (`SW_HIDE`) in an optional `working_dir` at Medium IL via Explorer when elevated,
/// falling back to `ShellExecuteW`. Intended for background helper daemons (e.g. IME watchdogs/servers).
pub fn shell_open_deelevated_hidden(
    target: &str,
    args: Option<&str>,
    working_dir: Option<&str>,
) -> bool {
    shell_open_deelevated_in_dir_with_show(target, args, working_dir, true)
}

fn shell_open_deelevated_in_dir_with_show(
    target: &str,
    args: Option<&str>,
    working_dir: Option<&str>,
    hidden: bool,
) -> bool {
    if !hidden && args.is_none() && is_file_explorer_shortcut_path(target) {
        return open_default_file_manager();
    }
    let resolved_dir = working_dir
        .map(str::trim)
        .filter(|d| !d.is_empty() && Path::new(d).is_dir())
        .map(str::to_string)
        .or_else(|| {
            Path::new(target)
                .parent()
                .filter(|p| p.is_dir())
                .map(|p| p.to_string_lossy().to_string())
        });
    let lower = target.to_ascii_lowercase();
    if is_current_process_elevated() && !target.contains("://") && !lower.starts_with("ms-") {
        let ok = if hidden {
            shell_exec_via_explorer_hidden(target, args, resolved_dir.as_deref(), None)
        } else {
            shell_exec_via_explorer(target, args, resolved_dir.as_deref(), None)
        };
        if ok {
            return true;
        }
    }
    try_shell_open_raw_in_dir_with_show(
        target,
        args,
        resolved_dir.as_deref(),
        if hidden { SW_HIDE } else { SW_SHOWNORMAL },
    )
}

fn try_shell_open_raw(target: &str, args: Option<&str>) -> bool {
    let dir = Path::new(target)
        .parent()
        .filter(|p| p.is_dir())
        .map(|p| p.to_string_lossy().to_string());
    try_shell_open_raw_in_dir(target, args, dir.as_deref())
}

fn try_shell_open_raw_in_dir(
    target: &str,
    args: Option<&str>,
    working_dir: Option<&str>,
) -> bool {
    try_shell_open_raw_in_dir_with_show(target, args, working_dir, SW_SHOWNORMAL)
}

fn try_shell_open_raw_in_dir_with_show(
    target: &str,
    args: Option<&str>,
    working_dir: Option<&str>,
    show_cmd: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD,
) -> bool {
    let op = to_wide("open");
    let file = to_wide(target);
    let params = args.map(to_wide);
    let dir = working_dir
        .map(str::trim)
        .filter(|d| !d.is_empty() && Path::new(d).is_dir())
        .map(to_wide);
    unsafe {
        if show_cmd != SW_HIDE {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
        }
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            params.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            dir.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            show_cmd,
        );
        (res.0 as isize) > 32
    }
}

pub fn try_shell_open(target: &str, args: Option<&str>) -> bool {
    if args.is_none() && is_file_explorer_shortcut_path(target) {
        return open_default_file_manager();
    }
    try_shell_open_raw(target, args)
}

pub fn shell_open(target: &str, args: Option<&str>) {
    let _ = try_shell_open(target, args);
}

pub fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    use windows::Win32::Foundation::{GlobalFree, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_UNICODETEXT_U32: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return false;
        }
        if EmptyClipboard().is_err() {
            let _ = CloseClipboard();
            return false;
        }
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hmem);
        let ok = SetClipboardData(CF_UNICODETEXT_U32, HANDLE(hmem.0)).is_ok();
        if !ok {
            let _ = GlobalFree(HGLOBAL(hmem.0));
        }
        let _ = CloseClipboard();
        ok
    }
}

pub fn read_text_from_clipboard(hwnd: HWND) -> Option<String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT_U32: u32 = 13;
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return None;
        }
        let result = (|| {
            let hdata = GetClipboardData(CF_UNICODETEXT_U32).ok()?;
            if hdata.0.is_null() {
                return None;
            }
            let hmem = HGLOBAL(hdata.0);
            let byte_sz = GlobalSize(hmem);
            let max_u16 = (byte_sz / std::mem::size_of::<u16>()).clamp(1, 4096);
            let ptr = GlobalLock(hmem) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let slice = std::slice::from_raw_parts(ptr, max_u16);
            let len = slice.iter().position(|&c| c == 0).unwrap_or(max_u16);
            let text = String::from_utf16_lossy(&slice[..len]);
            let _ = GlobalUnlock(hmem);
            Some(text)
        })();
        let _ = CloseClipboard();
        result
    }
}

pub fn shell_open_folder(folder: &Path) {
    let folder_str = folder.to_string_lossy().to_string();
    if is_current_process_elevated()
        && shell_exec_via_explorer(&folder_str, None, None, Some("open"))
    {
        return;
    }
    if let Some(ov) = detect_file_manager_override() {
        let expanded = expand_folder_command_args(ov.folder_args.as_deref(), &folder_str);
        let dir = Path::new(&ov.exe_path)
            .parent()
            .filter(|p| p.is_dir())
            .map(|p| p.to_string_lossy().to_string());
        if is_current_process_elevated()
            && shell_exec_via_explorer(&ov.exe_path, Some(&expanded), dir.as_deref(), None)
        {
            return;
        }
        if try_shell_open_raw(&ov.exe_path, Some(&expanded)) {
            return;
        }
    }
    shell_open(&folder_str, None);
}

pub fn shell_reveal_in_file_manager(path: &Path) {
    if path.to_string_lossy().starts_with("appsfolder:") {
        shell_open_deelevated("explorer.exe", Some("shell:AppsFolder"));
        return;
    }
    if path.is_dir() {
        shell_open_folder(path);
        return;
    }
    if detect_file_manager_override().is_none() && path.exists() {
        let arg = format!("/select,\"{}\"", path.to_string_lossy());
        if is_current_process_elevated()
            && shell_exec_via_explorer("explorer.exe", Some(&arg), None, None)
        {
            return;
        }
        if try_shell_open_raw("explorer.exe", Some(&arg)) {
            return;
        }
    }
    if let Some(parent) = path.parent() {
        if parent.is_dir() {
            shell_open_folder(parent);
            return;
        }
    }
    shell_open(&path.to_string_lossy(), None);
}

pub fn shell_run_as_admin(target: &str) -> bool {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("appsfolder:") {
        return shell_activate_aumid(trimmed);
    }
    let op = to_wide("runas");
    let file = to_wide(trimmed);
    let dir = Path::new(trimmed)
        .parent()
        .filter(|p| p.is_dir())
        .map(|p| to_wide(&p.to_string_lossy()));
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            dir.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

pub fn shell_show_properties(path: &Path) -> bool {
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW};
    let path_str = path.to_string_lossy();
    if path_str.trim().is_empty() {
        return false;
    }
    let verb = to_wide("properties");
    let file = to_wide(path_str.as_ref());
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let com_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _com_guard = ComStaGuard(com_hr.is_ok());
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_INVOKEIDLIST,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut sei).is_ok()
    }
}

pub fn shell_activate_aumid(aumid_or_prefixed: &str) -> bool {
    shell_activate_aumid_with_args(aumid_or_prefixed, None)
}

pub fn shell_activate_aumid_with_args(aumid_or_prefixed: &str, args: Option<&str>) -> bool {
    use windows::Win32::System::Com::CLSCTX_LOCAL_SERVER;
    use windows::Win32::UI::Shell::{
        ApplicationActivationManager, IApplicationActivationManager, AO_NONE,
    };
    let aumid = aumid_or_prefixed
        .trim()
        .strip_prefix("appsfolder:")
        .unwrap_or(aumid_or_prefixed.trim());
    if aumid.is_empty() {
        return false;
    }
    let trimmed_args = args.map(str::trim).filter(|s| !s.is_empty());
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let com_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _com_guard = ComStaGuard(com_hr.is_ok());
        if let Ok(mgr) = CoCreateInstance::<_, IApplicationActivationManager>(
            &ApplicationActivationManager,
            None,
            CLSCTX_LOCAL_SERVER,
        ) {
            let aumid_w = to_wide(aumid);
            let args_w = trimmed_args.map(to_wide);
            let args_ptr = args_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
            if mgr
                .ActivateApplication(PCWSTR(aumid_w.as_ptr()), args_ptr, AO_NONE)
                .is_ok()
            {
                return true;
            }
        }
    }
    let arg = format!("shell:AppsFolder\\{aumid}");
    shell_open_deelevated("explorer.exe", Some(&arg))
}

pub fn launch_app_or_shortcut(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("appsfolder:") {
        return shell_activate_aumid(trimmed);
    }
    shell_open_deelevated(trimmed, None)
}

fn current_user_sid_string() -> Option<String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{
        GetTokenInformation, TokenUser, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return None;
        }
        let mut buf =
            [0u64; (std::mem::size_of::<TOKEN_USER>() + SECURITY_MAX_SID_SIZE as usize).div_ceil(8)];
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            std::mem::size_of_val(&buf) as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        if !ok || (ret_len as usize) < std::mem::size_of::<TOKEN_USER>() {
            return None;
        }
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_pw = PWSTR::null();
        if ConvertSidToStringSidW(tu.User.Sid, &mut sid_pw).is_err() || sid_pw.0.is_null() {
            return None;
        }
        let s = sid_pw.to_string().ok();
        let _ = LocalFree(HLOCAL(sid_pw.0.cast()));
        s
    }
}

pub fn find_user_account_picture_path() -> Option<PathBuf> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    if let Some(sid) = current_user_sid_string() {
        let subkey = format!(
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AccountPicture\\Users\\{sid}"
        );
        let sub_w = to_wide(&subkey);
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey)
                .is_ok()
            {
                for val_name in ["Image96", "Image192", "Image208", "Image48", "Image40"] {
                    let vn_w = to_wide(val_name);
                    let mut buf = [0u16; 520];
                    let mut bytes = (buf.len() * 2) as u32;
                    if RegGetValueW(
                        hkey,
                        None,
                        PCWSTR(vn_w.as_ptr()),
                        RRF_RT_REG_SZ,
                        None,
                        Some(buf.as_mut_ptr().cast()),
                        Some(&mut bytes),
                    )
                    .is_ok()
                    {
                        let n = (bytes as usize / 2).saturating_sub(1).min(buf.len());
                        let p = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
                        if p.is_file() {
                            let _ = RegCloseKey(hkey);
                            return Some(p);
                        }
                    }
                }
                let _ = RegCloseKey(hkey);
            }
        }
    }
    if let Some(pd) = std::env::var_os("ProgramData").map(PathBuf::from) {
        let dir = pd.join("Microsoft").join("User Account Pictures");
        for file in ["user-192.png", "user-48.png", "user.png"] {
            let p = dir.join(file);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn send_key_combo(keys: &[VIRTUAL_KEY]) {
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
    send_key_combo(&[VK_LWIN, VK_D]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualDesktopInfo {
    pub index: usize,
    pub guid: [u8; 16],
    pub name: String,
    pub is_current: bool,
}

fn format_guid_bytes_braced(b: &[u8]) -> Option<String> {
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

fn query_hkcu_dword_from_key(hkey: windows::Win32::System::Registry::HKEY, value_name: &str) -> Option<u32> {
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

fn read_hkcu_dword(subkey: &str, value_name: &str) -> Option<u32> {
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

fn read_hkcu_binary(subkey: &str, value_name: &str) -> Option<Vec<u8>> {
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

fn read_hkcu_string(subkey: &str, value_name: &str) -> Option<String> {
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
    static VDM_CACHE: std::cell::RefCell<Option<windows::Win32::UI::Shell::IVirtualDesktopManager>> =
        const { std::cell::RefCell::new(None) };
}

/// Drops the thread-local `IVirtualDesktopManager` COM proxy before `CoUninitialize`.
pub fn clear_virtual_desktop_manager_cache() {
    VDM_CACHE.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

fn with_virtual_desktop_manager<T>(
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

// Stable startup identities let portable and installed upgrades update the existing entry.
const AUTOSTART_TASK_NAME: &str = "FluentBar_Autostart";
const AUTOSTART_RUN_VALUE: &str = "FluentBar";
const AUTOSTART_RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const CREATE_NO_WINDOW_FLAG: u32 = 0x0800_0000;

fn run_schtasks(args: &[&str]) -> std::io::Result<std::process::Output> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW_FLAG)
        .output()
}

fn is_autostart_task_registered() -> bool {
    run_schtasks(&["/Query", "/TN", AUTOSTART_TASK_NAME])
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn autostart_supports_elevated_task() -> bool {
    crate::services::install::inspect_current_exe_security()
        == crate::services::install::PathSecurity::Protected
}

fn write_autostart_run_key(exe: &Path, force_standard_user: bool) -> Result<(), String> {
    let sub = to_wide(AUTOSTART_RUN_SUBKEY);
    let val = to_wide(AUTOSTART_RUN_VALUE);
    unsafe {
        let mut hkey = Default::default();
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            0,
            KEY_WRITE | KEY_READ,
            &mut hkey,
        )
        .ok()
        .map_err(|e| format!("RegOpenKeyExW: {e}"))?;
        let cmd = if force_standard_user {
            format!("\"{}\" --autostart --standard-user", exe.display())
        } else {
            format!("\"{}\" --autostart", exe.display())
        };
        let wide = to_wide(&cmd);
        let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
        let res = RegSetValueExW(hkey, PCWSTR(val.as_ptr()), 0, REG_SZ, Some(bytes))
            .ok()
            .map_err(|e| format!("RegSetValueExW: {e}"));
        let _ = RegCloseKey(hkey);
        res
    }
}

fn delete_autostart_run_key() -> Result<(), String> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    let sub = to_wide(AUTOSTART_RUN_SUBKEY);
    let val = to_wide(AUTOSTART_RUN_VALUE);
    unsafe {
        let mut hkey = Default::default();
        if let Err(e) = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            0,
            KEY_WRITE | KEY_READ,
            &mut hkey,
        )
        .ok()
        {
            return if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() {
                Ok(())
            } else {
                Err(format!("RegOpenKeyExW: {e}"))
            };
        }
        let result = RegDeleteValueW(hkey, PCWSTR(val.as_ptr())).ok();
        let _ = RegCloseKey(hkey);
        match result {
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(()),
            other => other.map_err(|e| format!("RegDeleteValueW: {e}")),
        }
    }
}

fn delete_autostart_task_if_registered() -> Result<(), String> {
    if is_autostart_task_registered() {
        let result = run_schtasks(&["/Delete", "/TN", AUTOSTART_TASK_NAME, "/F"])
            .map_err(|err| err.to_string())?;
        if !result.status.success() && is_autostart_task_registered() {
            return Err(format!("schtasks /Delete: {}", result.status));
        }
    }
    Ok(())
}

fn has_legacy_run_autostart() -> Result<bool, String> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    let sub = to_wide(AUTOSTART_RUN_SUBKEY);
    let val = to_wide(AUTOSTART_RUN_VALUE);
    unsafe {
        let mut hkey = Default::default();
        if let Err(e) = RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), 0, KEY_READ, &mut hkey).ok() {
            if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() {
                return Ok(false);
            }
            return Err(format!("RegOpenKeyExW: {e}"));
        }
        let q = RegQueryValueExW(hkey, PCWSTR(val.as_ptr()), None, None, None, None).ok();
        let _ = RegCloseKey(hkey);
        match q {
            Ok(()) => Ok(true),
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(false),
            Err(e) => Err(format!("RegQueryValueExW: {e}")),
        }
    }
}

pub fn set_autostart_registry(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let protected_dir = autostart_supports_elevated_task();
        let prefer_elevated = protected_dir && crate::config::Config::load().run_as_admin;
        if is_current_process_elevated() && prefer_elevated {
            let cmd = format!("\"{}\" --autostart", exe.display());
            if let Ok(out) = run_schtasks(&[
                "/Create",
                "/TN",
                AUTOSTART_TASK_NAME,
                "/TR",
                &cmd,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/F",
            ]) {
                if out.status.success() {
                    return delete_autostart_run_key();
                }
            }
        }
        // Never leave a HIGHEST scheduled task pointing to a user-writable folder.
        delete_autostart_task_if_registered()?;
        write_autostart_run_key(&exe, !prefer_elevated)
    } else {
        delete_autostart_task_if_registered()?;
        delete_autostart_run_key()
    }
}

pub fn migrate_autostart_to_scheduled_task_if_needed() {
    if !is_current_process_elevated()
        || !autostart_supports_elevated_task()
        || is_autostart_task_registered()
    {
        return;
    }
    if has_legacy_run_autostart().unwrap_or(false) {
        let _ = set_autostart_registry(true);
    }
}

/// Refreshes the autostart target to the current executable when autostart is already enabled.
pub fn refresh_autostart_target_if_enabled() -> Result<bool, String> {
    if try_is_autostart_enabled()? {
        set_autostart_registry(true)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub fn try_is_autostart_enabled() -> Result<bool, String> {
    if is_autostart_task_registered() {
        return Ok(true);
    }
    has_legacy_run_autostart()
}

pub fn is_autostart_enabled() -> bool {
    try_is_autostart_enabled().unwrap_or(false)
}

/// Syncs the global keyboard hook with `HotkeyConfig`.
/// When NO hotkey is enabled (default), NO keyboard hook thread runs at all.
pub fn sync_global_hotkey_hook(main_hwnd: HWND, cfg: &HotkeyConfig) {
    MAIN_HWND_RAW.store(main_hwnd.0 as isize, Ordering::SeqCst);
    sync_hook_atomics(cfg);
    if let Ok(mut g) = HOOK_CFG.lock() {
        *g = cfg.clone();
    }

    if !cfg.any_active() && !WIN_WAKE_ON_KEY.load(Ordering::Acquire) && !NATIVE_HIDDEN.load(Ordering::Acquire) {
        HOTKEY_RESYNC_NEEDED.store(false, Ordering::SeqCst);
        reset_win_tap_state();
        stop_global_hotkey_hook();
        return;
    }

    let Ok(mut state_guard) = HOOK_STATE.lock() else {
        return;
    };
    if let Some(st) = state_guard.as_mut() {
        if st.active.load(Ordering::Acquire) && st.cancel.load(Ordering::Acquire) {
            let mut last_posted = 0u32;
            for _ in 0..20 {
                let tid = st.tid.load(Ordering::Acquire);
                if tid != 0 && tid != last_posted {
                    last_posted = tid;
                    unsafe {
                        let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                    }
                }
                if !st.active.load(Ordering::Acquire) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if !st.active.load(Ordering::Acquire) {
            if let Some(mut old) = state_guard.take() {
                if let Some(h) = old.handle.take() {
                    let _ = h.join();
                }
            }
        } else {
            reset_win_tap_state();
            if st.cancel.load(Ordering::Acquire) {
                HOTKEY_RESYNC_NEEDED.store(true, Ordering::SeqCst);
            }
            return;
        }
    }

    reset_win_tap_state();
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<u32>(1);
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let cancel_t = std::sync::Arc::clone(&cancel);
    let active = std::sync::Arc::new(AtomicBool::new(true));
    let active_t = std::sync::Arc::clone(&active);
    let tid_slot = std::sync::Arc::new(AtomicU32::new(0));
    let tid_t = std::sync::Arc::clone(&tid_slot);
    if let Ok(handle) = std::thread::Builder::new()
        .name("batten-hotkey-hook".into())
        .spawn(move || unsafe {
            struct ActiveReset(std::sync::Arc<AtomicBool>);
            impl Drop for ActiveReset {
                fn drop(&mut self) {
                    HOOK_THREAD_ACTIVE.store(false, Ordering::SeqCst);
                    self.0.store(false, Ordering::SeqCst);
                }
            }
            let _active_guard = ActiveReset(active_t);
            let tid = GetCurrentThreadId();
            let mut msg = MSG::default();
            // Ensure thread message queue is created before publishing tid or signaling readiness
            let _ = PeekMessageW(&mut msg, HWND::default(), WM_USER, WM_USER, PM_NOREMOVE);
            tid_t.store(tid, Ordering::SeqCst);
            if cancel_t.load(Ordering::SeqCst) {
                let _ = ready_tx.send(0);
                return;
            }
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let hmod = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            if let Ok(hhk) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hmod, 0) {
                if cancel_t.load(Ordering::SeqCst) {
                    let _ = UnhookWindowsHookEx(hhk);
                    let _ = ready_tx.send(0);
                    return;
                }
                HOOK_THREAD_ACTIVE.store(true, Ordering::SeqCst);
                let _ = ready_tx.send(tid);
                while !cancel_t.load(Ordering::Acquire) && GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {}
                HOOK_THREAD_ACTIVE.store(false, Ordering::SeqCst);
                let _ = UnhookWindowsHookEx(hhk);
            } else {
                let _ = ready_tx.send(0);
            }
        })
    {
        if let Ok(tid) = ready_rx.recv_timeout(Duration::from_secs(1)) {
            if tid != 0 {
                *state_guard = Some(HookThreadState {
                    tid: tid_slot,
                    cancel,
                    active,
                    handle: Some(handle),
                });
                HOTKEY_RESYNC_NEEDED.store(false, Ordering::SeqCst);
                return;
            }
            let _ = handle.join();
            HOTKEY_RESYNC_NEEDED.store(true, Ordering::SeqCst);
        } else {
            // Timed out waiting for thread startup; retain ownership and request resync once thread unwinds
            cancel.store(true, Ordering::SeqCst);
            HOTKEY_RESYNC_NEEDED.store(true, Ordering::SeqCst);
            let tid = tid_slot.load(Ordering::Acquire);
            if tid != 0 {
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
            *state_guard = Some(HookThreadState {
                tid: tid_slot,
                cancel,
                active,
                handle: Some(handle),
            });
        }
    } else {
        HOTKEY_RESYNC_NEEDED.store(true, Ordering::SeqCst);
    }
}

pub fn stop_global_hotkey_hook() {
    HOTKEY_RESYNC_NEEDED.store(false, Ordering::SeqCst);
    reset_win_tap_state();
    let Ok(mut state_guard) = HOOK_STATE.lock() else {
        return;
    };
    let Some(st) = state_guard.as_mut() else {
        return;
    };
    st.cancel.store(true, Ordering::SeqCst);
    let mut last_posted_tid = 0u32;
    for _ in 0..20 {
        let tid = st.tid.load(Ordering::Acquire);
        if tid != 0 && tid != last_posted_tid {
            last_posted_tid = tid;
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if !st.active.load(Ordering::Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if !st.active.load(Ordering::Acquire) {
        if let Some(mut st) = state_guard.take() {
            if let Some(h) = st.handle.take() {
                let _ = h.join();
            }
        }
    }
}

pub fn poll_hotkey_resync() {
    if !HOTKEY_RESYNC_NEEDED.load(Ordering::Acquire) {
        return;
    }
    let ready_to_reinstall = {
        let Ok(mut guard) = HOOK_STATE.lock() else {
            return;
        };
        if let Some(st) = guard.as_mut() {
            if st.active.load(Ordering::Acquire) {
                let tid = st.tid.load(Ordering::Acquire);
                if tid != 0 {
                    unsafe {
                        let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                    }
                }
                false
            } else {
                if let Some(h) = st.handle.take() {
                    let _ = h.join();
                }
                *guard = None;
                true
            }
        } else {
            true
        }
    };
    if ready_to_reinstall {
        let main_hwnd = HWND(MAIN_HWND_RAW.load(Ordering::Acquire) as *mut _);
        if let Ok(cfg_guard) = HOOK_CFG.lock() {
            let cfg = cfg_guard.clone();
            drop(cfg_guard);
            sync_global_hotkey_hook(main_hwnd, &cfg);
        }
    }
}

fn is_vk_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 }
}

pub fn is_primary_mouse_button_down() -> bool {
    let swapped = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows::Win32::UI::WindowsAndMessaging::SM_SWAPBUTTON,
        ) != 0
    };
    let vk = if swapped {
        windows::Win32::UI::Input::KeyboardAndMouse::VK_RBUTTON
    } else {
        windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON
    };
    is_vk_down(vk)
}

fn matches_binding(b: HotkeyBinding, vk: u16, ctrl: bool, alt: bool, shift: bool, win: bool) -> bool {
    b.vk == vk && b.ctrl == ctrl && b.alt == alt && b.shift == shift && b.win == win
}

fn route_taskbar_shortcut(
    chord: HotkeyBinding,
    native_hidden: bool,
    custom: [Option<HotkeyBinding>; 2],
    post_focus: impl FnOnce(bool) -> bool,
) -> bool {
    native_hidden
        && chord.vk == VK_T.0
        && chord.win
        && !chord.ctrl
        && !chord.alt
        && !custom.contains(&Some(chord))
        && post_focus(chord.shift)
}

static WIN_L_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_R_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_L_CLEAN: AtomicBool = AtomicBool::new(false);
static WIN_R_CLEAN: AtomicBool = AtomicBool::new(false);
static WIN_A_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_N_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_S_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_T_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_TAB_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_SPACE_SESSION: AtomicBool = AtomicBool::new(false);
static SHIFT_DOWN_TRACKED: AtomicBool = AtomicBool::new(false);
static SHIFT_CLEAN_TAP: AtomicBool = AtomicBool::new(false);
static CTRL_DOWN_TRACKED: AtomicBool = AtomicBool::new(false);
static CTRL_SHIFT_SWITCH: AtomicBool = AtomicBool::new(false);
static ALT_DOWN_TRACKED: AtomicBool = AtomicBool::new(false);
static ALT_SHIFT_SWITCH: AtomicBool = AtomicBool::new(false);

pub fn clear_win_space_session() {
    WIN_SPACE_SESSION.store(false, Ordering::SeqCst);
}

fn reset_win_tap_state() {
    WIN_L_DOWN.store(false, Ordering::SeqCst);
    WIN_R_DOWN.store(false, Ordering::SeqCst);
    WIN_L_CLEAN.store(false, Ordering::SeqCst);
    WIN_R_CLEAN.store(false, Ordering::SeqCst);
    WIN_A_DOWN.store(false, Ordering::SeqCst);
    WIN_N_DOWN.store(false, Ordering::SeqCst);
    WIN_S_DOWN.store(false, Ordering::SeqCst);
    WIN_T_DOWN.store(false, Ordering::SeqCst);
    WIN_TAB_DOWN.store(false, Ordering::SeqCst);
    WIN_SPACE_SESSION.store(false, Ordering::SeqCst);
    SHIFT_DOWN_TRACKED.store(false, Ordering::SeqCst);
    SHIFT_CLEAN_TAP.store(false, Ordering::SeqCst);
    CTRL_DOWN_TRACKED.store(false, Ordering::SeqCst);
    CTRL_SHIFT_SWITCH.store(false, Ordering::SeqCst);
    ALT_DOWN_TRACKED.store(false, Ordering::SeqCst);
    ALT_SHIFT_SWITCH.store(false, Ordering::SeqCst);
}

const BATTEN_INJECT_EXTRA: usize = 0x4642_494E;
pub const BATTEN_INJECT_EXTRA_INFO: usize = BATTEN_INJECT_EXTRA;
const DUMMY_MASK_VK: u16 = 0xE8;

pub(crate) fn is_ordinary_typing_vk(vk: u16, custom_qs_vk: u16, custom_launcher_vk: u16) -> bool {
    if vk == custom_qs_vk || vk == custom_launcher_vk {
        return false;
    }
    !matches!(
        vk,
        x if x == VK_LWIN.0
            || x == VK_RWIN.0
            || x == VK_SHIFT.0
            || x == VK_LSHIFT.0
            || x == VK_RSHIFT.0
            || x == VK_CONTROL.0
            || x == VK_LCONTROL.0
            || x == VK_RCONTROL.0
            || x == VK_MENU.0
            || x == VK_LMENU.0
            || x == VK_RMENU.0
            || x == VK_CAPITAL.0
            || x == VK_KANA.0
            || x == VK_KANJI.0
            || x == VK_SPACE.0
            || x == VK_TAB.0
            || x == 0x41
            || x == 0x4E
            || x == 0x52
            || x == 0x53
            || x == DUMMY_MASK_VK
    )
}

unsafe fn send_dummy_mask_key() {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(DUMMY_MASK_VK),
                    wScan: 0,
                    dwFlags: KEYBD_EVENT_FLAGS(0),
                    time: 0,
                    dwExtraInfo: BATTEN_INJECT_EXTRA,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(DUMMY_MASK_VK),
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: BATTEN_INJECT_EXTRA,
                },
            },
        },
    ];
    SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let is_injected = (kb.flags.0 & 0x10) != 0;
        if kb.dwExtraInfo == BATTEN_INJECT_EXTRA || is_injected {
            return CallNextHookEx(None, code, wparam, lparam);
        }
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        let vk = kb.vkCode as u16;
        if vk == VK_T.0 {
            // Keep repeats and release paired with the original accepted keydown even
            // if the user releases Win first or changes the taskbar mode while holding T.
            if (is_up && WIN_T_DOWN.swap(false, Ordering::Relaxed))
                || (is_down && WIN_T_DOWN.load(Ordering::Relaxed))
            {
                return LRESULT(1);
            }
        }

        let flags = HOOK_FLAGS.load(Ordering::Relaxed);
        let qs_hotkey = unpack_hotkey_binding(QS_HOTKEY_PACKED.load(Ordering::Relaxed));
        let launcher_hotkey = unpack_hotkey_binding(LAUNCHER_HOTKEY_PACKED.load(Ordering::Relaxed));
        let custom_qs_vk = qs_hotkey.map_or(0, |b| b.vk);
        let custom_launcher_vk = launcher_hotkey.map_or(0, |b| b.vk);

        let mut win_tracked =
            WIN_L_DOWN.load(Ordering::Relaxed) || WIN_R_DOWN.load(Ordering::Relaxed);
        if win_tracked && vk != VK_LWIN.0 && vk != VK_RWIN.0 {
            if WIN_L_DOWN.load(Ordering::Relaxed) && !is_vk_down(VK_LWIN) {
                WIN_L_DOWN.store(false, Ordering::Relaxed);
                WIN_L_CLEAN.store(false, Ordering::Relaxed);
            }
            if WIN_R_DOWN.load(Ordering::Relaxed) && !is_vk_down(VK_RWIN) {
                WIN_R_DOWN.store(false, Ordering::Relaxed);
                WIN_R_CLEAN.store(false, Ordering::Relaxed);
            }
            win_tracked =
                WIN_L_DOWN.load(Ordering::Relaxed) || WIN_R_DOWN.load(Ordering::Relaxed);
        }
        let in_win_space = WIN_SPACE_SESSION.load(Ordering::Acquire);

        if vk == VK_SHIFT.0 || vk == VK_LSHIFT.0 || vk == VK_RSHIFT.0 {
            if is_down {
                if !SHIFT_DOWN_TRACKED.swap(true, Ordering::Relaxed) {
                    SHIFT_CLEAN_TAP.store(true, Ordering::Relaxed);
                    if CTRL_DOWN_TRACKED.load(Ordering::Relaxed) {
                        if is_vk_down(VK_CONTROL) {
                            CTRL_SHIFT_SWITCH.store(true, Ordering::Relaxed);
                        } else {
                            CTRL_DOWN_TRACKED.store(false, Ordering::Relaxed);
                        }
                    }
                    if ALT_DOWN_TRACKED.load(Ordering::Relaxed) {
                        if is_vk_down(VK_MENU) {
                            ALT_SHIFT_SWITCH.store(true, Ordering::Relaxed);
                        } else {
                            ALT_DOWN_TRACKED.store(false, Ordering::Relaxed);
                        }
                    }
                }
                WIN_L_CLEAN.store(false, Ordering::Relaxed);
                WIN_R_CLEAN.store(false, Ordering::Relaxed);
            } else if is_up {
                SHIFT_DOWN_TRACKED.store(false, Ordering::Relaxed);
                let clean = SHIFT_CLEAN_TAP.swap(false, Ordering::Relaxed);
                let mut ctrl_held = CTRL_DOWN_TRACKED.load(Ordering::Relaxed);
                if ctrl_held && !is_vk_down(VK_CONTROL) {
                    CTRL_DOWN_TRACKED.store(false, Ordering::Relaxed);
                    CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    ctrl_held = false;
                }
                let mut alt_held = ALT_DOWN_TRACKED.load(Ordering::Relaxed);
                if alt_held && !is_vk_down(VK_MENU) {
                    ALT_DOWN_TRACKED.store(false, Ordering::Relaxed);
                    ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    alt_held = false;
                }
                if clean || ctrl_held || alt_held {
                    crate::taskbar::ime::notify_ime_switch_key();
                }
            }
            return CallNextHookEx(None, code, wparam, lparam);
        }

        if vk == VK_CONTROL.0 || vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0 {
            if is_down {
                CTRL_DOWN_TRACKED.store(true, Ordering::Relaxed);
                SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                WIN_L_CLEAN.store(false, Ordering::Relaxed);
                WIN_R_CLEAN.store(false, Ordering::Relaxed);
            } else if is_up {
                CTRL_DOWN_TRACKED.store(false, Ordering::Relaxed);
                if CTRL_SHIFT_SWITCH.swap(false, Ordering::Relaxed) {
                    crate::taskbar::ime::notify_ime_switch_key();
                }
            }
            return CallNextHookEx(None, code, wparam, lparam);
        }

        if vk == VK_MENU.0 || vk == VK_LMENU.0 || vk == VK_RMENU.0 {
            if is_down {
                ALT_DOWN_TRACKED.store(true, Ordering::Relaxed);
                SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                WIN_L_CLEAN.store(false, Ordering::Relaxed);
                WIN_R_CLEAN.store(false, Ordering::Relaxed);
            } else if is_up {
                ALT_DOWN_TRACKED.store(false, Ordering::Relaxed);
                if ALT_SHIFT_SWITCH.swap(false, Ordering::Relaxed) {
                    crate::taskbar::ime::notify_ime_switch_key();
                }
            }
            return CallNextHookEx(None, code, wparam, lparam);
        }

        if vk == VK_CAPITAL.0 || vk == VK_KANA.0 || vk == VK_KANJI.0 {
            if is_down {
                SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                WIN_L_CLEAN.store(false, Ordering::Relaxed);
                WIN_R_CLEAN.store(false, Ordering::Relaxed);
                crate::taskbar::ime::notify_ime_switch_key();
            }
            return CallNextHookEx(None, code, wparam, lparam);
        }

        // Zero-syscall fast path for all ordinary typing keys when Win / Win+Space / custom hotkey are not involved.
        if !win_tracked && !in_win_space {
            if is_ordinary_typing_vk(vk, custom_qs_vk, custom_launcher_vk) {
                if is_down {
                    SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                    CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    WIN_L_CLEAN.store(false, Ordering::Relaxed);
                    WIN_R_CLEAN.store(false, Ordering::Relaxed);
                }
                return CallNextHookEx(None, code, wparam, lparam);
            }
            if vk == VK_SPACE.0 && vk != custom_qs_vk && vk != custom_launcher_vk {
                if is_down {
                    SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                    CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    WIN_L_CLEAN.store(false, Ordering::Relaxed);
                    WIN_R_CLEAN.store(false, Ordering::Relaxed);
                    if CTRL_DOWN_TRACKED.load(Ordering::Relaxed) {
                        if is_vk_down(VK_CONTROL) {
                            crate::taskbar::ime::notify_ime_switch_key();
                        } else {
                            CTRL_DOWN_TRACKED.store(false, Ordering::Relaxed);
                            CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                        }
                    }
                }
                return CallNextHookEx(None, code, wparam, lparam);
            }
            if (vk == 0x41 || vk == 0x4E || vk == 0x53 || vk == VK_TAB.0)
                && vk != custom_qs_vk
                && vk != custom_launcher_vk
            {
                if is_up {
                    match vk {
                        0x41 => WIN_A_DOWN.store(false, Ordering::Relaxed),
                        0x4E => WIN_N_DOWN.store(false, Ordering::Relaxed),
                        0x53 => WIN_S_DOWN.store(false, Ordering::Relaxed),
                        _ => WIN_TAB_DOWN.store(false, Ordering::Relaxed),
                    }
                } else if is_down {
                    SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                    CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    WIN_L_CLEAN.store(false, Ordering::Relaxed);
                    WIN_R_CLEAN.store(false, Ordering::Relaxed);
                }
                return CallNextHookEx(None, code, wparam, lparam);
            }
            if vk == 0x52
                && !CTRL_DOWN_TRACKED.load(Ordering::Relaxed)
                && vk != custom_qs_vk
                && vk != custom_launcher_vk
            {
                if is_down {
                    SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
                    CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
                    WIN_L_CLEAN.store(false, Ordering::Relaxed);
                    WIN_R_CLEAN.store(false, Ordering::Relaxed);
                }
                return CallNextHookEx(None, code, wparam, lparam);
            }
        }

        if is_down {
            SHIFT_CLEAN_TAP.store(false, Ordering::Relaxed);
            CTRL_SHIFT_SWITCH.store(false, Ordering::Relaxed);
            ALT_SHIFT_SWITCH.store(false, Ordering::Relaxed);
        }

        let ctrl_down = CTRL_DOWN_TRACKED.load(Ordering::Relaxed) || is_vk_down(VK_CONTROL);
        let alt_down = is_vk_down(VK_MENU);
        let shift_down = SHIFT_DOWN_TRACKED.load(Ordering::Relaxed) || is_vk_down(VK_SHIFT);
        let win_down = win_tracked || is_vk_down(VK_LWIN) || is_vk_down(VK_RWIN);
        let target = HWND(MAIN_HWND_RAW.load(Ordering::Relaxed) as *mut _);

        let intercept_win_a = (flags & HOOK_FLAG_WIN_A) != 0;
        let intercept_win_n = (flags & HOOK_FLAG_WIN_N) != 0;
        let intercept_win_space = (flags & HOOK_FLAG_WIN_SPACE) != 0;
        let intercept_win_key = (flags & HOOK_FLAG_WIN_KEY) != 0;
        let intercept_win_s = (flags & HOOK_FLAG_WIN_S) != 0;
        let intercept_win_tab = (flags & HOOK_FLAG_WIN_TAB) != 0;
        let emergency_restore_hotkey = (flags & HOOK_FLAG_EMERGENCY) != 0;
        let wake_on_win = WIN_WAKE_ON_KEY.load(Ordering::Relaxed);

        if vk == VK_LWIN.0 || vk == VK_RWIN.0 {
            let is_left = vk == VK_LWIN.0;
            let (this_down, this_clean, other_down, other_clean) = if is_left {
                (&WIN_L_DOWN, &WIN_L_CLEAN, &WIN_R_DOWN, &WIN_R_CLEAN)
            } else {
                (&WIN_R_DOWN, &WIN_R_CLEAN, &WIN_L_DOWN, &WIN_L_CLEAN)
            };
            if is_down {
                let was_down = this_down.swap(true, Ordering::Relaxed);
                if other_down.load(Ordering::Relaxed) {
                    other_clean.store(false, Ordering::Relaxed);
                    this_clean.store(false, Ordering::Relaxed);
                } else if !was_down {
                    let clean = !ctrl_down && !alt_down && !shift_down;
                    this_clean.store(clean, Ordering::Relaxed);
                }
            } else if is_up {
                this_down.store(false, Ordering::Relaxed);
                let any_win_still_down =
                    WIN_L_DOWN.load(Ordering::Relaxed) || WIN_R_DOWN.load(Ordering::Relaxed);
                if !any_win_still_down && WIN_SPACE_SESSION.swap(false, Ordering::SeqCst) {
                    this_clean.store(false, Ordering::Relaxed);
                    other_clean.store(false, Ordering::Relaxed);
                    if !target.0.is_null() {
                        let _ = PostMessageW(target, WM_APP_IME_SWITCH_COMMIT, WPARAM(0), LPARAM(0));
                    }
                    return CallNextHookEx(None, code, wparam, lparam);
                }
                let clean = this_clean.swap(false, Ordering::Relaxed) && !other_down.load(Ordering::Relaxed);
                if clean && !target.0.is_null() {
                    if intercept_win_key {
                        send_dummy_mask_key();
                        if wake_on_win {
                            let _ = PostMessageW(target, WM_APP_WIN_KEY_WAKE, WPARAM(0), LPARAM(0));
                        }
                        let _ = PostMessageW(target, WM_APP_TOGGLE_START, WPARAM(0), LPARAM(0));
                    } else if wake_on_win {
                        let _ = PostMessageW(target, WM_APP_WIN_KEY_WAKE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            return CallNextHookEx(None, code, wparam, lparam);
        }

        if is_down && vk != DUMMY_MASK_VK {
            WIN_L_CLEAN.store(false, Ordering::Relaxed);
            WIN_R_CLEAN.store(false, Ordering::Relaxed);
        }

        if emergency_restore_hotkey && is_down && vk == VK_R.0 && ctrl_down && alt_down && shift_down {
            if win_down {
                send_dummy_mask_key();
            }
            if !target.0.is_null() && PostMessageW(target, WM_APP_EMERGENCY_RESTORE, WPARAM(0), LPARAM(0)).is_ok() {
                return LRESULT(1);
            }
        }

        if vk == 0x41 && is_up {
            WIN_A_DOWN.store(false, Ordering::Relaxed);
        }
        if vk == 0x4E && is_up {
            WIN_N_DOWN.store(false, Ordering::Relaxed);
        }
        if vk == 0x53 && is_up {
            WIN_S_DOWN.store(false, Ordering::Relaxed);
        }
        if vk == VK_TAB.0 && is_up {
            WIN_TAB_DOWN.store(false, Ordering::Relaxed);
        }

        if intercept_win_space && vk == VK_SPACE.0 && win_down && !ctrl_down && !alt_down {
            if is_down {
                WIN_L_CLEAN.store(false, Ordering::Relaxed);
                WIN_R_CLEAN.store(false, Ordering::Relaxed);
                if !WIN_SPACE_SESSION.swap(true, Ordering::SeqCst) {
                    send_dummy_mask_key();
                }
                if !target.0.is_null() {
                    let backward = usize::from(shift_down);
                    let _ = PostMessageW(target, WM_APP_IME_SWITCH_STEP, WPARAM(backward), LPARAM(0));
                }
                return LRESULT(1);
            } else if is_up && WIN_SPACE_SESSION.load(Ordering::Acquire) {
                return LRESULT(1);
            }
        }

        if WIN_SPACE_SESSION.load(Ordering::Acquire) && is_down {
            if vk == VK_ESCAPE.0 {
                WIN_SPACE_SESSION.store(false, Ordering::SeqCst);
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_IME_SWITCH_CANCEL, WPARAM(0), LPARAM(0));
                }
                return LRESULT(1);
            }
            if vk == VK_RETURN.0 {
                WIN_SPACE_SESSION.store(false, Ordering::SeqCst);
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_IME_SWITCH_COMMIT, WPARAM(0), LPARAM(0));
                }
                return LRESULT(1);
            }
            if vk == VK_UP.0 || vk == VK_LEFT.0 {
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_IME_SWITCH_STEP, WPARAM(1), LPARAM(0));
                }
                return LRESULT(1);
            }
            if vk == VK_DOWN.0 || vk == VK_RIGHT.0 {
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_IME_SWITCH_STEP, WPARAM(0), LPARAM(0));
                }
                return LRESULT(1);
            }
        }

        if vk == VK_T.0 && is_down {
            let chord = HotkeyBinding {
                vk, win: win_down, ctrl: ctrl_down, alt: alt_down, shift: shift_down,
            };
            if route_taskbar_shortcut(
                chord,
                NATIVE_HIDDEN.load(Ordering::Acquire),
                [qs_hotkey, launcher_hotkey],
                |backward| {
                    !target.0.is_null()
                        && PostMessageW(target, WM_APP_FOCUS_TASKBAR, WPARAM(usize::from(backward)), LPARAM(0)).is_ok()
                },
            ) {
                WIN_T_DOWN.store(true, Ordering::Relaxed);
                send_dummy_mask_key();
                return LRESULT(1);
            }
        }

        if intercept_win_a && is_down && vk == 0x41 && win_down && !ctrl_down && !alt_down && !shift_down {
            WIN_L_CLEAN.store(false, Ordering::Relaxed);
            WIN_R_CLEAN.store(false, Ordering::Relaxed);
            if !WIN_A_DOWN.swap(true, Ordering::Relaxed) {
                send_dummy_mask_key();
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_TOGGLE_QS, WPARAM(0), LPARAM(0));
                }
            }
            return LRESULT(1);
        }

        if intercept_win_n && is_down && vk == 0x4E && win_down && !ctrl_down && !alt_down && !shift_down {
            WIN_L_CLEAN.store(false, Ordering::Relaxed);
            WIN_R_CLEAN.store(false, Ordering::Relaxed);
            if !WIN_N_DOWN.swap(true, Ordering::Relaxed) {
                send_dummy_mask_key();
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_TOGGLE_NOTIFICATIONS, WPARAM(0), LPARAM(0));
                }
            }
            return LRESULT(1);
        }

        if intercept_win_s && is_down && vk == 0x53 && win_down && !ctrl_down && !alt_down && !shift_down {
            WIN_L_CLEAN.store(false, Ordering::Relaxed);
            WIN_R_CLEAN.store(false, Ordering::Relaxed);
            if !WIN_S_DOWN.swap(true, Ordering::Relaxed) {
                send_dummy_mask_key();
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_TOGGLE_SEARCH, WPARAM(0), LPARAM(0));
                }
            }
            return LRESULT(1);
        }

        if intercept_win_tab && is_down && vk == VK_TAB.0 && win_down && !ctrl_down && !alt_down && !shift_down {
            WIN_L_CLEAN.store(false, Ordering::Relaxed);
            WIN_R_CLEAN.store(false, Ordering::Relaxed);
            if !WIN_TAB_DOWN.swap(true, Ordering::Relaxed) {
                send_dummy_mask_key();
                if !target.0.is_null() {
                    let _ = PostMessageW(target, WM_APP_TOGGLE_TASK_VIEW, WPARAM(0), LPARAM(0));
                }
            }
            return LRESULT(1);
        }

        if let Some(b) = qs_hotkey {
            if is_down && matches_binding(b, vk, ctrl_down, alt_down, shift_down, win_down) {
                if win_down {
                    send_dummy_mask_key();
                }
                if !target.0.is_null() && PostMessageW(target, WM_APP_TOGGLE_QS, WPARAM(0), LPARAM(0)).is_ok() {
                    return LRESULT(1);
                }
            }
        }

        if let Some(b) = launcher_hotkey {
            if is_down && matches_binding(b, vk, ctrl_down, alt_down, shift_down, win_down) {
                if win_down {
                    send_dummy_mask_key();
                }
                if !target.0.is_null() && PostMessageW(target, WM_APP_TOGGLE_LAUNCHER, WPARAM(0), LPARAM(0)).is_ok() {
                    return LRESULT(1);
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

#[inline]
pub fn encode_tray_tip_128(tip: &str, out: &mut [u16; 128]) {
    out.fill(0);
    for (dst, unit) in out[..127].iter_mut().zip(tip.encode_utf16()) {
        *dst = unit;
    }
}

struct SelfTrayState {
    notify_hwnd: HWND,
    taskbar_created_msg: u32,
    nid: NOTIFYICONDATAW,
    registered: bool,
    version_4: bool,
    destroyed: bool,
    last_right_button_up: Option<Instant>,
}

impl SelfTrayState {
    unsafe fn register_or_update(state: &RefCell<SelfTrayState>) -> bool {
        let (mut nid, mut version_4) = {
            let st = state.borrow();
            if st.destroyed || st.nid.hWnd.0.is_null() {
                return false;
            }
            (st.nid, st.version_4)
        };
        let mut registered = Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool();
        if !registered {
            {
                let mut st = state.borrow_mut();
                if st.destroyed {
                    return false;
                }
                st.version_4 = false;
            }
            version_4 = false;
            registered = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        }
        if registered && !version_4 {
            if state.borrow().destroyed {
                return false;
            }
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            version_4 = Shell_NotifyIconW(NIM_SETVERSION, &nid).as_bool();
        }
        let mut st = state.borrow_mut();
        if st.destroyed {
            return false;
        }
        st.registered = registered;
        st.version_4 = version_4;
        st.nid.Anonymous.uVersion = nid.Anonymous.uVersion;
        registered
    }

    unsafe fn register_force_add(state: &RefCell<SelfTrayState>) -> bool {
        let mut nid = {
            let mut st = state.borrow_mut();
            if st.destroyed || st.nid.hWnd.0.is_null() {
                return false;
            }
            st.version_4 = false;
            st.nid
        };
        let mut registered = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        if !registered {
            if state.borrow().destroyed {
                return false;
            }
            registered = Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool();
        }
        let mut version_4 = false;
        if registered {
            if state.borrow().destroyed {
                return false;
            }
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            version_4 = Shell_NotifyIconW(NIM_SETVERSION, &nid).as_bool();
        }
        let mut st = state.borrow_mut();
        if st.destroyed {
            return false;
        }
        st.registered = registered;
        st.version_4 = version_4;
        st.nid.Anonymous.uVersion = nid.Anonymous.uVersion;
        registered
    }
}

fn self_tray_action(event: u32, now: Instant, last_right_button_up: &mut Option<Instant>) -> Option<u32> {
    const NIN_KEYSELECT: u32 = WM_USER + 1;
    match event {
        WM_LBUTTONUP | WM_LBUTTONDBLCLK | NIN_KEYSELECT => Some(WM_APP_OPEN_SETTINGS),
        WM_RBUTTONUP => {
            *last_right_button_up = Some(now);
            Some(WM_APP_SELF_TRAY_MENU)
        }
        WM_CONTEXTMENU => {
            let follows_right_click = last_right_button_up.take()
                .is_some_and(|at| now.saturating_duration_since(at) <= Duration::from_millis(100));
            (!follows_right_click).then_some(WM_APP_SELF_TRAY_MENU)
        }
        _ => None,
    }
}

fn self_tray_menu_point_from_wparam(wparam: WPARAM) -> POINT {
    POINT {
        x: wparam.0 as i16 as i32,
        y: (wparam.0 >> 16) as i16 as i32,
    }
}

unsafe extern "system" fn self_tray_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::Foundation::{GetLastError, SetLastError, WIN32_ERROR};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        let ptr = cs.lpCreateParams as *const RefCell<SelfTrayState>;
        if !ptr.is_null() {
            // The window's reference belongs to GWLP_USERDATA until WM_NCDESTROY.
            Rc::increment_strong_count(ptr);
            SetLastError(WIN32_ERROR(0));
            if SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize) == 0 && GetLastError().0 != 0 {
                drop(Rc::from_raw(ptr));
                return LRESULT(0);
            }
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SelfTrayState>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let state = Rc::from_raw(ptr);
        if let Ok(mut st) = state.try_borrow_mut() {
            st.destroyed = true;
            st.registered = false;
        }
        drop(state);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    // A nested WM_NCDESTROY may release the window's reference during a Win32 call.
    Rc::increment_strong_count(ptr);
    let state = Rc::from_raw(ptr);
    let (taskbar_created_msg, notify_hwnd, version_4) = {
        let st = state.borrow();
        (st.taskbar_created_msg, st.notify_hwnd, st.version_4)
    };
    if msg == taskbar_created_msg && taskbar_created_msg != 0 {
        SelfTrayState::register_or_update(&state);
        return LRESULT(0);
    }
    if msg == WM_APP_SELF_TRAY_CB {
        let ev = (lparam.0 & 0xFFFF) as u32;
        let action = {
            let mut st = state.borrow_mut();
            self_tray_action(ev, Instant::now(), &mut st.last_right_button_up)
        };
        if let Some(action) = action.filter(|_| !notify_hwnd.0.is_null()) {
            let mut point = POINT::default();
            if action == WM_APP_SELF_TRAY_MENU {
                if ev == WM_CONTEXTMENU && version_4 {
                    point = self_tray_menu_point_from_wparam(wparam);
                } else {
                    let _ = GetCursorPos(&mut point);
                }
            }
            let _ = PostMessageW(
                notify_hwnd,
                action,
                WPARAM(point.x as isize as usize),
                LPARAM(point.y as isize),
            );
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Hosts Batten's own Windows notification area icon so Settings and takeover controls remain
/// reachable even when Batten is in standby mode (`hide_native_taskbar = false`).
pub struct AppTrayIcon {
    hwnd: HWND,
    hicon: HICON,
    state: Rc<RefCell<SelfTrayState>>,
}

impl AppTrayIcon {
    pub fn new(notify_hwnd: HWND, tooltip: &str) -> Option<Self> {
        unsafe {
            let cls = to_wide("BattenSelfTrayHost");
            let hinst = windows::Win32::System::LibraryLoader::GetModuleHandleW(PCWSTR::null())
                .unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(self_tray_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hicon = crate::render::create_batten_app_hicon(32);
            let tc_name = to_wide("TaskbarCreated");
            let tc_msg = RegisterWindowMessageW(PCWSTR(tc_name.as_ptr()));
            let mut tip = [0; 128];
            encode_tray_tip_128(tooltip, &mut tip);
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: HWND::default(),
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
                uCallbackMessage: WM_APP_SELF_TRAY_CB,
                hIcon: hicon,
                szTip: tip,
                ..Default::default()
            };
            let state = Rc::new(RefCell::new(SelfTrayState {
                notify_hwnd,
                taskbar_created_msg: tc_msg,
                nid,
                registered: false,
                version_4: false,
                destroyed: false,
                last_right_button_up: None,
            }));

            let Ok(hwnd) = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                hinst,
                Some(Rc::as_ptr(&state).cast()),
            ) else {
                if !hicon.0.is_null() {
                    let _ = DestroyIcon(hicon);
                }
                return None;
            };

            state.borrow_mut().nid.hWnd = hwnd;
            if tc_msg != 0 {
                let _ = ChangeWindowMessageFilterEx(hwnd, tc_msg, MSGFLT_ALLOW, None);
            }
            let mut inst = Self { hwnd, hicon, state };
            let _ = inst.sync(tooltip);
            Some(inst)
        }
    }

    fn has_live_window(&self) -> bool {
        let destroyed = self.state.borrow().destroyed;
        !destroyed && !self.hwnd.0.is_null() && unsafe { IsWindow(self.hwnd).as_bool() }
    }

    pub fn sync(&mut self, tooltip: &str) -> bool {
        if !self.has_live_window() {
            return false;
        }
        let mut tip = [0; 128];
        encode_tray_tip_128(tooltip, &mut tip);
        self.state.borrow_mut().nid.szTip = tip;
        unsafe { SelfTrayState::register_or_update(&self.state) }
    }

    pub fn re_register(&mut self, tooltip: &str) -> bool {
        if !self.has_live_window() {
            return false;
        }
        let mut tip = [0; 128];
        encode_tray_tip_128(tooltip, &mut tip);
        self.state.borrow_mut().nid.szTip = tip;
        unsafe { SelfTrayState::register_force_add(&self.state) }
    }

    pub fn ensure_registered_if_needed(&mut self, tooltip: &str) {
        let needs_registration = {
            let st = self.state.borrow();
            !st.destroyed && !st.registered
        };
        if needs_registration {
            let _ = self.sync(tooltip);
        }
    }

    pub fn ensure_present(&mut self, tooltip: &str) {
        let _ = self.sync(tooltip);
    }

    pub fn remove(&mut self) {
        if !self.has_live_window() {
            return;
        }
        let nid = {
            let mut st = self.state.borrow_mut();
            if st.destroyed || !st.registered {
                return;
            }
            st.registered = false;
            st.version_4 = false;
            st.nid
        };
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
    }
}

impl Drop for AppTrayIcon {
    fn drop(&mut self) {
        self.remove();
        if self.has_live_window() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        self.hwnd = HWND::default();
        if !self.hicon.0.is_null() {
            unsafe {
                let _ = DestroyIcon(self.hicon);
            }
            self.hicon = HICON::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalidating_appbar_clears_explorer_and_position_tracking() {
        APPBAR_HWND.store(123, Ordering::SeqCst);
        APPBAR_EXPLORER_PID.store(456, Ordering::SeqCst);
        *APPBAR_LAST_SPEC.lock().unwrap() = Some((123, BarEdge::Bottom, RECT::default()));

        invalidate_appbar_registration();

        assert_eq!(APPBAR_HWND.load(Ordering::SeqCst), 0);
        assert_eq!(APPBAR_EXPLORER_PID.load(Ordering::SeqCst), 0);
        assert!(APPBAR_LAST_SPEC.lock().unwrap().is_none());
    }

    #[test]
    fn bounded_appbar_work_completes_or_times_out() {
        assert_eq!(run_bounded_appbar_op("batten-appbar-test", 500, || 42), Some(42));

        let (release, blocked) = std::sync::mpsc::channel();
        let result = run_bounded_appbar_op("batten-appbar-timeout-test", 25, move || {
            let _ = blocked.recv();
            42
        });
        assert_eq!(result, None);
        let _ = release.send(());
    }

    #[test]
    fn tray_callback_reentry_can_borrow_and_release_window_state() {
        let owner = Rc::new(RefCell::new(SelfTrayState {
            notify_hwnd: HWND::default(),
            taskbar_created_msg: 0,
            nid: NOTIFYICONDATAW::default(),
            registered: true,
            version_4: false,
            destroyed: false,
            last_right_button_up: None,
        }));
        let ptr = Rc::into_raw(Rc::clone(&owner));
        unsafe { Rc::increment_strong_count(ptr) };
        let callback = unsafe { Rc::from_raw(ptr) };
        drop(owner);

        let nid = { callback.borrow().nid };
        // Simulate WM_NCDESTROY releasing the window's Rc during the shell call.
        let window_state = unsafe { Rc::from_raw(ptr) };
        {
            let mut nested = window_state.try_borrow_mut().unwrap();
            nested.destroyed = true;
            nested.registered = false;
        }
        drop(window_state);

        assert!(callback.borrow().destroyed);
        assert!(!callback.borrow().registered);
        assert_eq!(Rc::strong_count(&callback), 1);
        let icon_id = nid.uID;
        assert_eq!(icon_id, 0);
    }

    #[test]
    fn self_tray_menu_point_sign_extends_each_coordinate() {
        for (x, y) in [(-1920, 144), (256, -1080), (-1920, -1080)] {
            let packed = WPARAM(x as u16 as usize | ((y as u16 as usize) << 16));
            let point = self_tray_menu_point_from_wparam(packed);

            assert_eq!((point.x, point.y), (x, y));
        }
    }

    #[test]
    fn self_tray_menu_opens_once_for_one_forwarded_right_click() {
        let now = Instant::now();
        for version in [0, 3, 4] {
            let mut last_right_button_up = None;
            let actions: Vec<_> = crate::taskbar::tray::tray_click_messages(WM_RBUTTONUP, version)
                .into_iter()
                .filter_map(|event| self_tray_action(event, now, &mut last_right_button_up))
                .collect();
            assert_eq!(actions, [WM_APP_SELF_TRAY_MENU]);
        }
        assert_eq!(self_tray_action(WM_LBUTTONUP, now, &mut None), Some(WM_APP_OPEN_SETTINGS));
    }

    #[test]
    fn self_tray_context_menu_opens_for_keyboard_callback() {
        let now = Instant::now();
        assert_eq!(self_tray_action(WM_CONTEXTMENU, now, &mut None), Some(WM_APP_SELF_TRAY_MENU));
        let mut last_right_button_up = Some(now);
        assert_eq!(
            self_tray_action(WM_CONTEXTMENU, now + Duration::from_millis(101), &mut last_right_button_up),
            Some(WM_APP_SELF_TRAY_MENU),
        );
    }

    const WIN_T: HotkeyBinding = HotkeyBinding {
        vk: VK_T.0, win: true, ctrl: false, alt: false, shift: false,
    };

    #[test]
    fn taskbar_shortcut_only_posts_win_t_during_takeover_and_preserves_direction() {
        let mut directions = Vec::new();
        for shift in [false, true] {
            let chord = HotkeyBinding { shift, ..WIN_T };
            assert!(route_taskbar_shortcut(chord, true, [None; 2], |backward| {
                directions.push(backward);
                true
            }));
            assert!(!route_taskbar_shortcut(chord, false, [None; 2], |_| panic!("preview intercepted Win+T")));
        }
        assert_eq!(directions, [false, true]);
        assert!(is_ordinary_typing_vk(VK_T.0, 0, 0));
        for chord in [
            HotkeyBinding { win: false, ..WIN_T },
            HotkeyBinding { ctrl: true, ..WIN_T },
            HotkeyBinding { alt: true, ..WIN_T },
            HotkeyBinding { ctrl: true, alt: true, ..WIN_T },
            HotkeyBinding { vk: VK_R.0, ..WIN_T },
        ] {
            assert!(!route_taskbar_shortcut(chord, true, [None; 2], |_| panic!("unrelated shortcut intercepted")));
        }
    }

    #[test]
    fn taskbar_shortcut_defers_to_exact_custom_bindings_in_either_slot() {
        for shift in [false, true] {
            let chord = HotkeyBinding { shift, ..WIN_T };
            for bindings in [[Some(chord), None], [None, Some(chord)]] {
                assert!(!route_taskbar_shortcut(chord, true, bindings, |_| panic!("custom action shadowed")));
                let other_direction = HotkeyBinding { shift: !shift, ..chord };
                assert!(route_taskbar_shortcut(other_direction, true, bindings, |back| back == !shift));
            }
        }
    }

    #[test]
    fn taskbar_shortcut_passes_to_windows_when_controller_message_fails() {
        let mut attempts = 0;
        let handled = route_taskbar_shortcut(WIN_T, true, [None; 2], |_| {
            attempts += 1;
            false
        });
        assert_eq!(attempts, 1);
        assert!(!handled);
    }

    #[test]
    fn preview_leaves_room_for_visible_and_auto_hidden_native_taskbars() {
        let bounds = RECT { left: -3840, top: 0, right: 0, bottom: 2160 };
        let work = RECT { bottom: 2064, ..bounds };
        let visible = RECT { top: 2064, ..bounds };
        assert_eq!(reserve_native_taskbar_space(bounds, work, visible), work);

        let auto_hidden = RECT { top: 2158, bottom: 2254, ..bounds };
        assert_eq!(reserve_native_taskbar_space(bounds, bounds, auto_hidden), work);

        let right_edge = RECT { left: -2, right: 94, ..bounds };
        assert_eq!(
            reserve_native_taskbar_space(bounds, bounds, right_edge),
            RECT { right: -96, ..bounds },
        );
    }

    #[test]
    fn encode_tray_tip_128_nul_terminates_long_and_unicode_tips() {
        let mut buf = [0xFFFFu16; 128];
        let long_cn = "Batten — 待机中（点击打开设置）".repeat(12);
        encode_tray_tip_128(&long_cn, &mut buf);
        assert_eq!(buf[127], 0);
        assert!(buf[..127].iter().any(|&c| c != 0));
    }

    #[test]
    fn excluded_fullscreen_windows_skip_screenshot_overlays() {
        assert!(is_excluded_fullscreen_window(Some("pixpin.exe"), "Qt672QWindowToolSaveBits", 0));
        assert!(is_excluded_fullscreen_window(Some("screenclippinghost.exe"), "ScreenClippingWindow", 0));
        assert!(is_excluded_fullscreen_window(None, "CustomOverlayWnd", WS_EX_TOOLWINDOW.0));
        assert!(is_excluded_fullscreen_window(Some("batten.exe"), "BattenOverlay", 0));
        assert!(!is_excluded_fullscreen_window(Some("batten.exe"), "FluentBarSettingsV3", 0));
        assert!(!is_excluded_fullscreen_window(Some("chrome.exe"), "Chrome_WidgetWin_1", 0));
        assert!(!is_excluded_fullscreen_window(None, "UnrealWindow", WS_EX_APPWINDOW.0));
    }

    #[test]
    fn shell_taskbar_summon_foreground_excludes_desktop_toolwindows_and_switchers() {
        assert!(!is_shell_taskbar_summon_foreground(Some("explorer.exe"), "Progman", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("explorer.exe"), "WorkerW", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("explorer.exe"), "Xaml_WindowedPopupClass", 0));
        assert!(!is_shell_taskbar_summon_foreground(None, "#32768", WS_EX_TOOLWINDOW.0));
        assert!(!is_shell_taskbar_summon_foreground(Some("pixpin.exe"), "Qt672QWindowToolSaveBits", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("screenclippinghost.exe"), "ScreenClippingWindow", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("textinputhost.exe"), "Windows.UI.Core.CoreWindow", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("explorer.exe"), "XamlExplorerHostIslandWindow", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("explorer.exe"), "MultitaskingViewFrame", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("explorer.exe"), "TaskSwitcherWnd", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("batten.exe"), "FluentBarSettingsV3", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("chrome.exe"), "Chrome_WidgetWin_1", 0));
        assert!(!is_shell_taskbar_summon_foreground(Some("code.exe"), "Chrome_WidgetWin_1", 0));

        assert!(is_shell_taskbar_summon_foreground(Some("explorer.exe"), "Shell_TrayWnd", 0));
        assert!(is_shell_taskbar_summon_foreground(Some("explorer.exe"), "Shell_SecondaryTrayWnd", 0));
        assert!(is_shell_taskbar_summon_foreground(Some("startmenuexperiencehost.exe"), "Windows.UI.Core.CoreWindow", 0));
        assert!(is_shell_taskbar_summon_foreground(Some("searchhost.exe"), "Windows.UI.Core.CoreWindow", 0));
        assert!(is_shell_taskbar_summon_foreground(Some("searchapp.exe"), "Windows.UI.Core.CoreWindow", 0));
        assert!(is_shell_taskbar_summon_foreground(Some("shellexperiencehost.exe"), "Windows.UI.Core.CoreWindow", 0));
    }

    #[test]
    fn fullscreen_avoidance_exempts_maximized_windows_with_a_resize_frame() {
        assert!(is_maximized_framed_window(true, WS_CAPTION.0));
        assert!(is_maximized_framed_window(true, WS_THICKFRAME.0));
        assert!(!is_maximized_framed_window(true, WS_POPUP.0));
        assert!(!is_maximized_framed_window(
            true,
            WS_POPUP.0
                | windows::Win32::UI::WindowsAndMessaging::WS_BORDER.0
                | windows::Win32::UI::WindowsAndMessaging::WS_MAXIMIZEBOX.0
        ));
        assert!(!is_maximized_framed_window(false, WS_THICKFRAME.0));
    }

    #[test]
    fn maximized_framed_fullscreen_covering_reserved_work_area_is_detected() {
        let mon = RECT { left: 0, top: 0, right: 3840, bottom: 2160 };
        let reserved_work = RECT { left: 0, top: 0, right: 3840, bottom: 2064 };
        let unreserved_work = mon;

        assert!(monitor_has_reserved_work_area(mon, reserved_work));
        assert!(!monitor_has_reserved_work_area(mon, unreserved_work));

        assert!(is_maximized_non_fullscreen_window(
            true,
            WS_CAPTION.0 | WS_THICKFRAME.0,
            reserved_work,
            mon,
            reserved_work,
        ));
        assert!(!is_maximized_non_fullscreen_window(
            true,
            WS_CAPTION.0 | WS_THICKFRAME.0,
            mon,
            mon,
            reserved_work,
        ));
        assert!(is_maximized_non_fullscreen_window(
            true,
            WS_CAPTION.0 | WS_THICKFRAME.0,
            mon,
            mon,
            unreserved_work,
        ));
        assert!(!is_maximized_non_fullscreen_window(
            true,
            WS_POPUP.0,
            mon,
            mon,
            unreserved_work,
        ));
        assert!(!is_maximized_non_fullscreen_window(
            false,
            WS_CAPTION.0 | WS_THICKFRAME.0,
            mon,
            mon,
            unreserved_work,
        ));
    }

    #[test]
    fn rect_covers_monitor_bounds_detects_borderless_fullscreen_and_excludes_small_popups() {
        let mon = RECT { left: 0, top: 0, right: 3840, bottom: 2160 };
        let mon2 = RECT { left: -2160, top: -1676, right: 0, bottom: 2164 };
        assert!(rect_covers_monitor_bounds(mon, mon));
        assert!(rect_covers_monitor_bounds(
            RECT { left: 1, top: 1, right: 3838, bottom: 2158 },
            mon
        ));
        assert!(!rect_covers_monitor_bounds(
            RECT { left: 100, top: 100, right: 1200, bottom: 800 },
            mon
        ));
        assert!(!rect_covers_monitor_bounds(
            RECT { left: 3200, top: 1800, right: 3840, bottom: 2160 },
            mon
        ));
        // Multi-monitor spanning RDP fullscreen window covers both primary and portrait secondary
        let spanning_rdp = RECT { left: -2160, top: -1676, right: 3840, bottom: 2164 };
        assert!(rect_covers_monitor_bounds(spanning_rdp, mon));
        assert!(rect_covers_monitor_bounds(spanning_rdp, mon2));
        // 8px adjacent-monitor maximized border leak does not meaningfully intersect mon2
        let primary_max_leak = RECT { left: -8, top: -8, right: 3848, bottom: 2072 };
        assert!(!rect_intersects_monitor_meaningfully(primary_max_leak, mon2));
        assert!(rect_intersects_monitor_meaningfully(
            RECT { left: -1800, top: -800, right: -200, bottom: 1000 },
            mon2
        ));
    }

    #[test]
    fn appbar32_abi_and_screenshot_tool_match_work() {
        assert_eq!(std::mem::size_of::<AppBarData32>(), 40);
        assert_eq!(std::mem::size_of::<AppBarMessage32>(), 64);
        assert!(is_screenshot_tool_window(Some("pixpin.exe"), "Qt672QWindow"));
        assert!(is_screenshot_tool_window(None, "PixPinCaptureOverlay"));
        assert!(!is_screenshot_tool_window(Some("chrome.exe"), "Chrome_WidgetWin_1"));
    }

    #[test]
    fn fullscreen_z_scan_skips_floating_topmost_and_blocks_normal_windows() {
        // Normal or topmost fullscreen window triggers fullscreen avoidance
        assert_eq!(
            classify_fullscreen_z_scan_window(true, false, false, false),
            FullscreenZScanStep::FullscreenMatch
        );
        assert_eq!(
            classify_fullscreen_z_scan_window(true, false, true, false),
            FullscreenZScanStep::FullscreenMatch
        );
        // Unfocused floating topmost overlay (e.g. PiP / OSD) does not unmask fullscreen video behind it
        assert_eq!(
            classify_fullscreen_z_scan_window(false, false, true, false),
            FullscreenZScanStep::SkipFloatingTopmost
        );
        // Active topmost non-fullscreen popup or any normal window on the monitor blocks Z-scan
        assert_eq!(
            classify_fullscreen_z_scan_window(false, false, true, true),
            FullscreenZScanStep::BlockedByNonFullscreen
        );
        assert_eq!(
            classify_fullscreen_z_scan_window(false, false, false, false),
            FullscreenZScanStep::BlockedByNonFullscreen
        );
        assert_eq!(
            classify_fullscreen_z_scan_window(true, true, false, false),
            FullscreenZScanStep::BlockedByNonFullscreen
        );
    }

    #[test]
    fn takeover_error_and_reshow_guard_reset_work() {
        set_last_takeover_error(Some("sample_err".to_string()));
        assert_eq!(last_takeover_error().as_deref(), Some("sample_err"));
        set_last_takeover_error(None);
        assert_eq!(last_takeover_error(), None);

        {
            let mut g = RESHOW_GUARD.lock().unwrap();
            g.backoff_until = Some(Instant::now() + Duration::from_secs(10));
            g.stamps.push_back(Instant::now());
        }
        assert!(!reshow_guard_allow_hide());
        reset_reshow_guard();
        assert!(reshow_guard_allow_hide());
    }

    #[test]
    fn taskbar_guard_disarm_prevents_drop_restore() {
        let mut g = NativeTaskbarGuard::new();
        assert!(g.armed);
        g.disarm();
        assert!(!g.armed);
    }

    #[test]
    fn native_workarea_matches_bar_matrix() {
        assert!(native_workarea_matches_bar(
            Some((BarEdge::Bottom, 48)),
            BarStyle::Windows11,
            false,
            BarEdge::Bottom,
            48
        ));
        assert!(native_workarea_matches_bar(
            Some((BarEdge::Bottom, 48)),
            BarStyle::Windows11,
            false,
            BarEdge::Bottom,
            49
        ));
        assert!(!native_workarea_matches_bar(
            Some((BarEdge::Bottom, 48)),
            BarStyle::Windows11,
            false,
            BarEdge::Top,
            48
        ));
        assert!(!native_workarea_matches_bar(
            Some((BarEdge::Bottom, 48)),
            BarStyle::Windows11,
            false,
            BarEdge::Bottom,
            56
        ));
        assert!(!native_workarea_matches_bar(
            Some((BarEdge::Bottom, 48)),
            BarStyle::FloatingDock,
            false,
            BarEdge::Bottom,
            48
        ));
        assert!(!native_workarea_matches_bar(
            Some((BarEdge::Bottom, 48)),
            BarStyle::Windows11,
            true,
            BarEdge::Bottom,
            48
        ));
        assert!(!native_workarea_matches_bar(
            None,
            BarStyle::Windows11,
            false,
            BarEdge::Bottom,
            48
        ));
    }

    #[test]
    fn parse_registry_command_line_and_expand_folder_args_handle_arke_and_generic_managers() {
        assert_eq!(
            parse_registry_command_line(r#""C:\Program Files\Arke\arke.exe" --home"#),
            Some((r"C:\Program Files\Arke\arke.exe".into(), Some("--home".into())))
        );
        assert_eq!(
            parse_registry_command_line(r#""C:\Program Files\Arke\arke.exe" "%1""#),
            Some((r"C:\Program Files\Arke\arke.exe".into(), Some("\"%1\"".into())))
        );
        assert_eq!(
            parse_registry_command_line(r"C:\Tools\MyManager.exe /open %V"),
            Some((r"C:\Tools\MyManager.exe".into(), Some("/open %V".into())))
        );
        assert_eq!(
            expand_folder_command_args(Some("\"%1\""), r"D:\Work\Docs"),
            "\"D:\\Work\\Docs\""
        );
        assert_eq!(
            expand_folder_command_args(Some("--open %V"), r"D:\Work\Docs"),
            "--open \"D:\\Work\\Docs\""
        );
        assert_eq!(
            expand_folder_command_args(Some("--tab %L"), r"D:\Work\Docs"),
            "--tab \"D:\\Work\\Docs\""
        );
        assert_eq!(
            expand_folder_command_args(None, r"D:\Work\Docs"),
            "\"D:\\Work\\Docs\""
        );
        assert!(is_file_explorer_shortcut_path(
            r"C:\Users\u\AppData\Roaming\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\File Explorer.lnk"
        ));
        assert!(is_file_explorer_shortcut_path("Microsoft.Windows.Explorer"));
        assert!(!is_file_explorer_shortcut_path(r"C:\Tools\Everything.lnk"));
    }

    #[test]
    fn explorer_shell_dispatch_acquires_when_explorer_running() {
        if explorer_shell_pid() != 0 {
            unsafe {
                let com_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let _com_guard = ComStaGuard(com_hr.is_ok());
                assert!(
                    acquire_explorer_shell_dispatch_in_com().is_some(),
                    "IShellDispatch2 via Explorer desktop view should succeed when Explorer is running"
                );
            }
        }
    }

    #[test]
    fn hotkey_packing_and_ordinary_typing_vk_fast_path_work() {
        assert!(unpack_hotkey_binding(0).is_none());
        let b = HotkeyBinding {
            ctrl: true,
            alt: false,
            shift: true,
            win: false,
            vk: 0x4B,
        };
        assert_eq!(unpack_hotkey_binding(pack_hotkey_binding(Some(b))), Some(b));

        assert!(is_ordinary_typing_vk(0x42, 0x4B, 0)); // 'B' -> fast path
        assert!(is_ordinary_typing_vk(0x08, 0x4B, 0)); // Backspace -> fast path
        assert!(!is_ordinary_typing_vk(0x4B, 0x4B, 0)); // custom QS vk -> slow path
        assert!(!is_ordinary_typing_vk(VK_SHIFT.0, 0, 0));
        assert!(!is_ordinary_typing_vk(VK_LSHIFT.0, 0, 0));
        assert!(!is_ordinary_typing_vk(VK_CONTROL.0, 0, 0));
        assert!(!is_ordinary_typing_vk(VK_LWIN.0, 0, 0));
        assert!(!is_ordinary_typing_vk(VK_CAPITAL.0, 0, 0));
        assert!(!is_ordinary_typing_vk(VK_SPACE.0, 0, 0));
    }

    #[test]
    fn protected_topmost_style_excludes_maximized_and_unfocused_framed_popup_apps() {
        const WS_EX_WINDOWEDGE_U32: u32 = 0x0000_0100;
        const WS_EX_NOACTIVATE_U32: u32 = 0x0800_0000;
        let ayu_max_style = 0x97CF_0000u32;
        let ayu_restored_style = 0x96CF_0000u32;
        let topmost_app_ex = WS_EX_TOPMOST.0 | WS_EX_WINDOWEDGE_U32;

        // Maximized framed Qt/AyuGram window is never protected, even if foreground/owned.
        assert!(!is_protected_topmost_window_style(
            ayu_max_style,
            topmost_app_ex,
            true,
            true,
        ));
        assert!(!is_protected_topmost_window_style(
            ayu_max_style,
            topmost_app_ex,
            true,
            false,
        ));

        // Unfocused non-maximized framed WS_POPUP app without WS_EX_APPWINDOW is not treated as a tray popup.
        assert!(!is_protected_topmost_window_style(
            ayu_restored_style,
            topmost_app_ex,
            false,
            false,
        ));

        // Focused non-maximized always-on-top app stays protected.
        assert!(is_protected_topmost_window_style(
            ayu_restored_style,
            topmost_app_ex,
            false,
            true,
        ));

        // Unframed floating WS_POPUP / toolwindow / noactivate popups remain protected.
        assert!(is_protected_topmost_window_style(
            WS_POPUP.0,
            WS_EX_TOPMOST.0,
            false,
            false,
        ));
        assert!(is_protected_topmost_window_style(
            WS_POPUP.0,
            WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0,
            false,
            false,
        ));
        assert!(is_protected_topmost_window_style(
            WS_POPUP.0,
            WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE_U32,
            false,
            false,
        ));

        // Maximized standard overlapped window is never protected.
        let overlapped_max = WS_CAPTION.0 | WS_SYSMENU.0 | WS_THICKFRAME.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0 | WS_MAXIMIZE.0;
        assert!(!is_protected_topmost_window_style(
            overlapped_max,
            WS_EX_TOPMOST.0 | WS_EX_APPWINDOW.0,
            true,
            true,
        ));
    }

    #[test]
    fn should_attach_thread_input_skips_hung_or_same_or_zero_thread() {
        assert!(!should_attach_thread_input(100, 0, false));
        assert!(!should_attach_thread_input(100, 100, false));
        assert!(!should_attach_thread_input(100, 200, true));
        assert!(should_attach_thread_input(100, 200, false));
    }

    #[test]
    fn occupancy_classifier_and_remote_exe_detection() {
        let mon = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let bar = RECT { left: 460, top: 1020, right: 1460, bottom: 1068 };

        let small_far = RECT { left: 100, top: 100, right: 800, bottom: 700 };
        assert_eq!(classify_window_occupancy(small_far, bar, mon, work, false), (false, false));

        let overlapping = RECT { left: 400, top: 200, right: 1200, bottom: 1040 };
        assert_eq!(classify_window_occupancy(overlapping, bar, mon, work, false), (false, true));

        let max_win = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert_eq!(classify_window_occupancy(max_win, bar, mon, work, true), (true, true));
        assert_eq!(classify_window_occupancy(max_win, bar, mon, work, false), (true, true));

        assert!(is_remote_control_exe("rustdesk.exe"));
        assert!(is_remote_control_exe("uuremote.exe"));
        assert!(is_remote_control_exe("todesk.exe"));
        assert!(!is_remote_control_exe("notepad.exe"));
    }
}
