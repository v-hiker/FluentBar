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
mod autostart;
mod hotkeys;
mod self_tray;
mod shell_exec;
mod takeover;
mod virtual_desktop;
mod window_ops;
#[cfg(test)]
mod tests;

pub use autostart::*;
pub use hotkeys::*;
pub use self_tray::*;
pub use shell_exec::*;
pub use takeover::*;
pub use virtual_desktop::*;
pub use window_ops::*;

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
    CloseHandle, BOOL, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, FILETIME, HANDLE, HWND, LPARAM,
    LRESULT, POINT, RECT, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM,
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
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::{
    AttachThreadInput, CreateEventW, GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId,
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, SetEvent, SetThreadPriority,
    TerminateProcess, WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, THREAD_PRIORITY_HIGHEST,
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
    IShellDispatch, IShellDispatch2, IShellDispatch4, IShellFolderViewDual, IShellWindows,
    SHAppBarMessage, ShellExecuteW, ShellWindows, Shell_NotifyIconW, ABE_BOTTOM, ABE_LEFT,
    ABE_RIGHT, ABE_TOP, ABM_GETSTATE,
    ABM_NEW, ABM_QUERYPOS,
    ABM_REMOVE, ABM_SETSTATE, ABM_SETPOS, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA, NIF_ICON,
    NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NOTIFYICONDATAW, NOTIFYICON_VERSION_4, SID_STopLevelBrowser,
    SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, CallNextHookEx, ChangeWindowMessageFilterEx,
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, EnumChildWindows, EnumWindows,
    FindWindowExW,
    FindWindowW, GetAncestor, GetClassNameW, GetDesktopWindow, GetForegroundWindow,
    GetLastActivePopup, GetMessageW, GetParent, GetPropW, GetShellWindow, GetTopWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsChild, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible,
    IsZoomed, MsgWaitForMultipleObjectsEx, PeekMessageW,
    PostMessageW, PostThreadMessageW, RegisterClassW, RegisterWindowMessageW, SendMessageTimeoutW,
    SendNotifyMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW,
    ShowWindow, ShowWindowAsync, SwitchToThisWindow, UnhookWindowsHookEx, ASFW_ANY, CREATESTRUCTW,
    EVENT_OBJECT_SHOW, GA_ROOT, GA_ROOTOWNER, GWLP_USERDATA, GWL_EXSTYLE, GWL_STYLE, GW_HWNDNEXT,
    GW_OWNER, HICON, HWND_BOTTOM, HWND_BROADCAST, HWND_TOP, HWND_TOPMOST, KBDLLHOOKSTRUCT, MSG,
    MSGFLT_ALLOW, MWMO_INPUTAVAILABLE, OBJID_WINDOW, PM_NOREMOVE, QS_SENDMESSAGE, SC_MINIMIZE,
    SMTO_ABORTIFHUNG, SWP_ASYNCWINDOWPOS,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_FORCEMINIMIZE, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNA,
    SW_SHOWNORMAL,
    WH_KEYBOARD_LL, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_COMMAND,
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

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn init_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}
