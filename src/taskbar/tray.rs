mod overflow;
mod popup_layers;
mod proxy;
mod registry;
mod tooltip;
mod types;
#[cfg(test)]
mod tests;

pub use overflow::*;
pub use popup_layers::*;
pub use proxy::*;
pub use registry::*;
pub use tooltip::*;
pub use types::*;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, BOOL, COLORREF, ERROR_SUCCESS, ERROR_TIMEOUT, HANDLE, HWND, LPARAM,
    LRESULT, POINT, RECT, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_EXCLUDED_FROM_PEEK};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CombineRgn, CreateRectRgn, DeleteObject, EndPaint, FillRect, GetMonitorInfoW,
    GetStockObject, MonitorFromRect, PtInRect, SetWindowRgn, ValidateRect, BLACK_BRUSH, HBRUSH,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, RGN_OR,
};
use windows::Win32::System::Com::{CLSIDFromString, CoTaskMemFree};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegNotifyChangeKeyValue, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, KEY_READ, KEY_WRITE, REG_BINARY, REG_DWORD, REG_SZ,
    REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
};
use windows::Win32::System::Threading::{
    CreateEventW, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, GetDoubleClickTime, GetKeyState, ReleaseCapture, SetCapture,
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_LBUTTON, VK_LWIN, VK_MBUTTON,
    VK_MENU, VK_RBUTTON, VK_RWIN, VK_TAB,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Shell::{
    SHGetKnownFolderPath, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, KF_FLAG_DEFAULT, QUNS_BUSY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyWindow, EnumWindows, FindWindowW, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetGUIThreadInfo, GetPropW, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, KillTimer, LoadCursorW,
    PostMessageW, RegisterClassW, RegisterWindowMessageW, RemovePropW, SendMessageTimeoutW,
    SendNotifyMessageW, SetForegroundWindow, SetLayeredWindowAttributes, SetPropW, SetTimer,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WindowFromPoint, ASFW_ANY, CREATESTRUCTW,
    CS_DBLCLKS, GUITHREADINFO, GUI_INMENUMODE, GUI_POPUPMENUMODE, GWLP_USERDATA, GWL_EXSTYLE,
    GWL_STYLE, GW_HWNDPREV, GW_OWNER, HICON, HTTRANSPARENT, HWND_BOTTOM, HWND_NOTOPMOST,
    HWND_TOPMOST, IDC_ARROW, LWA_ALPHA, MSGFLT_ALLOW, SET_WINDOW_POS_FLAGS, SMTO_ABORTIFHUNG,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WA_INACTIVE, WM_ACTIVATE, WM_CANCELMODE,
    WM_CAPTURECHANGED, WM_CONTEXTMENU, WM_COPYDATA, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_TIMER, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_MAXIMIZE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    WS_THICKFRAME, WS_VISIBLE,
};

use crate::config::{BackdropMaterial, BarEdge, Config, TrayNotificationEffect, TrayOverflowLayout};
use super::attention::{AttentionFrame, AttentionPulses};
use crate::i18n::{strings, Lang};
use crate::native::{
    enter_wndproc_lock, find_lowest_protected_topmost_above,
    find_lowest_protected_topmost_above_except, monitor_bounds_for_rect, os_capabilities, to_wide,
    try_enter_wndproc_lock, MonitorDesc, WM_APP_TRAY_UPDATED,
};
use crate::render::motion::Spring;
use crate::render::{
    bgra_to_d2d_bitmap, draw_bitmap_alpha, draw_flyout_surface_ex, draw_soft_shadow, draw_text,
    draw_text_layout, extract_hicon_premul_bgra, fill_round_rect,
    fill_vertical_gradient_round_rect, stroke_linear_gradient_round_rect, stroke_round_rect,
    DCompSurface, HitRect, PopupBackdrop, RenderEngine, Rgba, ThemePalette,
};
use crate::taskbar::extract_d2d_icon_adapted;
use crate::taskbar::plugins::attached_drawings;

