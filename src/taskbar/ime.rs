mod input_switch;
mod profiles;
mod restart;
mod tsf_menu;
mod types;
mod watcher;
#[cfg(test)]
mod tests;

pub use input_switch::*;
pub use profiles::*;
pub use restart::*;
pub use tsf_menu::*;
pub use types::*;
pub use watcher::*;

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT, PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    BOOL, CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, E_NOINTERFACE,
    E_POINTER, FreeLibrary, HANDLE, HWND, LPARAM, POINT, RECT, S_OK, WAIT_EVENT, WAIT_OBJECT_0,
    WPARAM,
};
use windows::Win32::Globalization::LocaleNameToLCID;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, ID2D1DeviceContext};
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE,
    REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ, REG_SZ,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, GetCurrentThreadId, OpenProcess,
    QueryFullProcessImageNameW, ResetEvent, SetEvent, TerminateProcess, WaitForSingleObject,
    INFINITE, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE,
};
use windows::Win32::UI::Input::Ime::{ImmGetDefaultIMEWnd, ImmIsIME};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, GetKeyboardLayoutList, LoadKeyboardLayoutW, MapVirtualKeyW, SendInput,
    UnloadKeyboardLayout, ACTIVATE_KEYBOARD_LAYOUT_FLAGS, HKL, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VK_LSHIFT, VK_LWIN,
    VK_SPACE,
};
use windows::Win32::UI::Shell::{ExtractIconExW, SHLoadIndirectString};
use windows::Win32::UI::TextServices::{
    CLSID_TF_InputProcessorProfiles, CLSID_TF_LangBarMgr, CLSID_TF_ThreadMgr,
    GUID_LBI_INPUTMODE,
    GUID_TFCAT_TIP_KEYBOARD, ITfInputProcessorProfileMgr, ITfInputProcessorProfiles,
    ITfLangBarItem, ITfLangBarItemBitmapButton, ITfLangBarItemButton, ITfLangBarItemMgr,
    ITfLangBarMgr, ITfMenu, ITfMenu_Vtbl, ITfThreadMgr, TF_INPUTPROCESSORPROFILE,
    TF_LANGBARITEMINFO, TF_LBI_CLK_LEFT, TF_LBI_CLK_RIGHT, TF_LBI_STATUS_DISABLED,
    TF_LBI_STATUS_HIDDEN, TF_LBI_STYLE_BTN_BUTTON, TF_LBI_STYLE_BTN_MENU,
    TF_LBI_STYLE_TEXTCOLORICON, TF_LBMENUF_CHECKED, TF_LBMENUF_GRAYED,
    TF_LBMENUF_RADIOCHECKED, TF_LBMENUF_SEPARATOR, TF_LBMENUF_SUBMENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu,
    DispatchMessageW, GetClassNameW, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo,
    GetTopWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId,
    IsHungAppWindow, IsWindow, IsWindowVisible, MsgWaitForMultipleObjectsEx, PeekMessageW,
    PostMessageW, SendMessageTimeoutW, SetForegroundWindow, SetMenuItemBitmaps, TrackPopupMenu,
    TranslateMessage, ASFW_ANY, GUITHREADINFO, GWL_EXSTYLE, GW_HWNDNEXT, HICON, HMENU,
    HWND_BROADCAST, MF_BYCOMMAND, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG,
    MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, SMTO_ABORTIFHUNG, SMTO_BLOCK, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN, TPM_VERTICAL,
    WM_INPUTLANGCHANGEREQUEST, WM_NULL, WM_SETTINGCHANGE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW,
};

use crate::native::to_wide;
use crate::render::{
    bgra_to_d2d_bitmap, extract_hicon_premul_bgra, hicon_to_d2d_bitmap,
};
use crate::taskbar::extract_d2d_icon;

