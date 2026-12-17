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
    GetKeyboardLayout, GetKeyboardLayoutList, LoadKeyboardLayoutW, SendInput, UnloadKeyboardLayout,
    ACTIVATE_KEYBOARD_LAYOUT_FLAGS, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_LWIN, VK_SHIFT, VK_SPACE,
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
    DispatchMessageW, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetTopWindow,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsHungAppWindow,
    IsWindow, IsWindowVisible, MsgWaitForMultipleObjectsEx, PeekMessageW, PostMessageW,
    SendMessageTimeoutW, SetForegroundWindow, SetMenuItemBitmaps, TrackPopupMenu, TranslateMessage,
    ASFW_ANY, GUITHREADINFO, GWL_EXSTYLE, GW_HWNDNEXT, HICON, HMENU, HWND_BROADCAST, MF_BYCOMMAND,
    MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE,
    QS_ALLINPUT, SMTO_ABORTIFHUNG, SMTO_BLOCK, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN, TPM_VERTICAL, WM_INPUTLANGCHANGEREQUEST,
    WM_NULL, WM_SETTINGCHANGE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use crate::native::to_wide;
use crate::render::{
    bgra_to_d2d_bitmap, extract_hicon_premul_bgra, hicon_to_d2d_bitmap,
};
use crate::taskbar::extract_d2d_icon;

const WM_IME_CONTROL: u32 = 0x0283;
const IMC_GETCONVERSIONMODE: usize = 0x0001;
const IMC_SETCONVERSIONMODE: usize = 0x0002;
const IMC_GETOPENSTATUS: usize = 0x0005;
const IMC_SETOPENSTATUS: usize = 0x0006;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImeModeIcon {
    pub w: u32,
    pub h: u32,
    pub hash: u64,
    pub text_color_icon: bool,
    pub bgra: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImeStatus {
    pub has_mode_button: bool,
    pub is_chinese_mode: bool,
    pub mode_text: String,
    pub mode_tooltip: String,
    pub mode_icon: Option<ImeModeIcon>,
    pub profile_name: String,
    pub icon_file: String,
    pub icon_index: i32,
    pub lang_short: String,
}

impl Default for ImeStatus {
    fn default() -> Self {
        Self {
            has_mode_button: false,
            is_chinese_mode: false,
            mode_text: String::new(),
            mode_tooltip: String::new(),
            mode_icon: None,
            profile_name: "ENG".to_string(),
            icon_file: String::new(),
            icon_index: 0,
            lang_short: "EN".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImeProfileInfo {
    pub description: String,
    pub icon_file: String,
    pub icon_index: i32,
    pub dw_profile_type: u32,
    pub lang_id: u16,
    pub clsid: GUID,
    pub guid_profile: GUID,
    pub hkl: isize,
    pub is_active: bool,
    pub enabled: bool,
    pub is_default: bool,
}

fn guid_to_braced_str(g: &GUID) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7]
    )
}

fn parse_braced_guid(s: &str) -> Option<GUID> {
    let hex: String = s
        .trim()
        .trim_matches(|c| c == '{' || c == '}')
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();
    if hex.len() != 32 {
        return None;
    }
    let data1 = u32::from_str_radix(&hex[0..8], 16).ok()?;
    let data2 = u16::from_str_radix(&hex[8..12], 16).ok()?;
    let data3 = u16::from_str_radix(&hex[12..16], 16).ok()?;
    let mut data4 = [0u8; 8];
    for (i, slot) in data4.iter_mut().enumerate() {
        let start = 16 + i * 2;
        *slot = u8::from_str_radix(&hex[start..start + 2], 16).ok()?;
    }
    Some(GUID {
        data1,
        data2,
        data3,
        data4,
    })
}

fn resolve_indirect_string(raw: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.starts_with('@') {
        return trimmed.to_string();
    }
    unsafe {
        let src_w = to_wide(trimmed);
        let mut out_buf = [0u16; 260];
        if SHLoadIndirectString(PCWSTR(src_w.as_ptr()), &mut out_buf, None).is_ok() {
            let len = out_buf.iter().position(|&c| c == 0).unwrap_or(out_buf.len());
            let s = String::from_utf16_lossy(&out_buf[..len]);
            if !s.is_empty() && !s.starts_with('@') {
                return s;
            }
        }
        trimmed.to_string()
    }
}

fn call_install_layout_or_tip(tip_str: &str, flags: u32) -> bool {
    type InstallLayoutOrTipFn = unsafe extern "system" fn(PCWSTR, u32) -> BOOL;
    unsafe {
        let lib_w = to_wide("input.dll");
        let Ok(hmod) = LoadLibraryW(PCWSTR(lib_w.as_ptr())) else {
            return false;
        };
        let mut ok = false;
        if let Some(proc) = GetProcAddress(hmod, PCSTR(b"InstallLayoutOrTip\0".as_ptr())) {
            let func: InstallLayoutOrTipFn = std::mem::transmute(proc);
            let tip_w = to_wide(tip_str);
            ok = func(PCWSTR(tip_w.as_ptr()), flags).as_bool();
        }
        let _ = FreeLibrary(hmod);
        ok
    }
}

fn lookup_klid_for_substituted_device_id(device_id: u16) -> Option<String> {
    let target = format!("{:04X}", device_id & 0x0FFF);
    let val_name = to_wide("Layout Id");
    for sub in enum_reg_subkeys(
        HKEY_LOCAL_MACHINE,
        "SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts",
    ) {
        if sub.len() != 8 {
            continue;
        }
        let path = format!("SYSTEM\\CurrentControlSet\\Control\\Keyboard Layouts\\{sub}");
        let path_w = to_wide(&path);
        unsafe {
            let mut hkey = Default::default();
            if RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(path_w.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_err()
            {
                continue;
            }
            let mut buf = [0u16; 32];
            let mut sz = (buf.len() * 2) as u32;
            let mut ty = REG_SZ;
            let ok = RegQueryValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                Some(&mut ty),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut sz),
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            if ok {
                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                let val = String::from_utf16_lossy(&buf[..len]);
                if val.trim().eq_ignore_ascii_case(&target) {
                    return Some(sub.to_ascii_uppercase());
                }
            }
        }
    }
    None
}

/// Extracts the 8-hex-digit KLID expected by `InstallLayoutOrTip` / `LoadKeyboardLayoutW` from an `HKL`.
pub fn hkl_to_klid(hkl: isize, lang_id: u16) -> String {
    let raw = ((hkl as usize) & 0xFFFF_FFFF) as u32;
    if raw == 0 {
        return format!("{:08X}", lang_id as u32);
    }
    let hi = ((raw >> 16) & 0xFFFF) as u16;
    let lo = (raw & 0xFFFF) as u16;
    if (hi & 0xF000) == 0xF000 {
        return lookup_klid_for_substituted_device_id(hi)
            .unwrap_or_else(|| format!("{:08X}", if lo != 0 { lo } else { lang_id } as u32));
    }
    if hi != 0 {
        format!("{:08X}", hi as u32)
    } else {
        format!("{:08X}", if lo != 0 { lo } else { lang_id } as u32)
    }
}

pub fn format_tip_profile_string(prof: &ImeProfileInfo) -> Option<String> {
    if prof.lang_id == 0 {
        return None;
    }
    if prof.dw_profile_type == TF_PROFILETYPE_INPUTPROCESSOR && prof.clsid != GUID::zeroed() {
        Some(format!(
            "{:04X}:{}{}",
            prof.lang_id,
            guid_to_braced_str(&prof.clsid),
            guid_to_braced_str(&prof.guid_profile)
        ))
    } else if prof.dw_profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT {
        let klid = hkl_to_klid(prof.hkl, prof.lang_id);
        Some(format!("{:04X}:{klid}", prof.lang_id))
    } else {
        None
    }
}

pub fn normalize_tip_profile_string(raw: &str) -> Option<String> {
    let (lang_s, rest_s) = raw.trim().split_once(':')?;
    let lang_hex = lang_s
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    let lid = u16::from_str_radix(lang_hex, 16).ok()?;
    if lid == 0 {
        return None;
    }
    let rest_t = rest_s.trim();
    if rest_t.starts_with('{') && rest_t.len() >= 76 {
        Some(format!("{lid:04X}:{}", rest_t.to_ascii_uppercase()))
    } else {
        let klid_hex = rest_t
            .trim_start_matches("0x")
            .trim_start_matches("0X");
        let klid = u32::from_str_radix(klid_hex, 16).ok()?;
        Some(format!("{lid:04X}:{klid:08X}"))
    }
}

pub fn tip_profile_matches_override(prof: &ImeProfileInfo, override_tip: &str) -> bool {
    let Some(norm_ov) = normalize_tip_profile_string(override_tip) else {
        return false;
    };
    let Some(prof_tip) = format_tip_profile_string(prof).and_then(|s| normalize_tip_profile_string(&s)) else {
        return false;
    };
    prof_tip == norm_ov
}

pub fn get_default_ime_override() -> Option<String> {
    let sub_w = to_wide("Control Panel\\International\\User Profile");
    let val_w = to_wide("InputMethodOverride");
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut buf = [0u16; 256];
        let mut sz = (buf.len() * 2) as u32;
        let mut ty = REG_SZ;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && ty == REG_SZ && sz >= 2 {
            let len = buf.iter().position(|&c| c == 0).unwrap_or((sz as usize / 2).min(buf.len()));
            let raw = String::from_utf16_lossy(&buf[..len]);
            normalize_tip_profile_string(&raw)
        } else {
            None
        }
    }
}

fn call_set_default_layout_or_tip(tip_str: &str, flags: u32) -> bool {
    type SetDefaultLayoutOrTipFn = unsafe extern "system" fn(PCWSTR, u32) -> BOOL;
    unsafe {
        let lib_w = to_wide("input.dll");
        let Ok(hmod) = LoadLibraryW(PCWSTR(lib_w.as_ptr())) else {
            return false;
        };
        let mut ok = false;
        if let Some(proc) = GetProcAddress(hmod, PCSTR(b"SetDefaultLayoutOrTip\0".as_ptr())) {
            let func: SetDefaultLayoutOrTipFn = std::mem::transmute(proc);
            let tip_w = to_wide(tip_str);
            ok = func(PCWSTR(tip_w.as_ptr()), flags).as_bool();
        }
        let _ = FreeLibrary(hmod);
        ok
    }
}

fn write_user_profile_default_override(tip_str: Option<&str>) -> bool {
    let sub_w = to_wide("Control Panel\\International\\User Profile");
    let val_w = to_wide("InputMethodOverride");
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), 0, KEY_SET_VALUE, &mut hkey)
            .is_err()
        {
            return false;
        }
        let ok = match tip_str {
            Some(s) => {
                let w = to_wide(s);
                let bytes = std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2);
                RegSetValueExW(hkey, PCWSTR(val_w.as_ptr()), 0, REG_SZ, Some(bytes)).is_ok()
            }
            None => {
                let r = RegDeleteValueW(hkey, PCWSTR(val_w.as_ptr()));
                r == ERROR_SUCCESS || r == ERROR_FILE_NOT_FOUND
            }
        };
        let _ = RegCloseKey(hkey);
        ok
    }
}

fn broadcast_international_setting_change() {
    let param = to_wide("International");
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(param.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            150,
            None,
        );
    }
}

pub fn set_default_ime_profile(prof: &ImeProfileInfo) -> bool {
    let Some(tip_str) = format_tip_profile_string(prof) else {
        return false;
    };
    if !prof.enabled && !set_ime_profile_enabled(prof, true) {
        return false;
    }
    let sdlot_ok = call_set_default_layout_or_tip(&tip_str, 0);
    if prof.dw_profile_type == TF_PROFILETYPE_INPUTPROCESSOR && prof.clsid != GUID::zeroed() {
        unsafe {
            if let Ok(mgr) = CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
                &CLSID_TF_InputProcessorProfiles,
                None,
                CLSCTX_INPROC_SERVER,
            ) {
                if let Ok(profiles) = mgr.cast::<ITfInputProcessorProfiles>() {
                    let _ = profiles.SetDefaultLanguageProfile(
                        prof.lang_id,
                        &prof.clsid,
                        &prof.guid_profile,
                    );
                }
            }
        }
    }
    let reg_ok = write_user_profile_default_override(Some(&tip_str));
    if sdlot_ok || reg_ok {
        broadcast_international_setting_change();
    }
    reg_ok || sdlot_ok
}

pub fn clear_default_ime_override() -> bool {
    let ok = write_user_profile_default_override(None);
    if ok {
        broadcast_international_setting_change();
    }
    ok
}

pub fn ime_lang_label(lang_id: u16, zh_ui: bool) -> String {
    match lang_id {
        0x0804 => {
            if zh_ui { "简体中文" } else { "Chinese (Simplified)" }.to_string()
        }
        0x0404 | 0x0C04 | 0x1404 => {
            if zh_ui { "繁体中文" } else { "Chinese (Traditional)" }.to_string()
        }
        0x0409 => {
            if zh_ui { "英语 (美国)" } else { "English (US)" }.to_string()
        }
        0x0809 => {
            if zh_ui { "英语 (英国)" } else { "English (UK)" }.to_string()
        }
        0x0411 => {
            if zh_ui { "日本语" } else { "Japanese" }.to_string()
        }
        0x0412 => {
            if zh_ui { "韩语" } else { "Korean" }.to_string()
        }
        _ => match lang_id & 0x03FF {
            0x04 => if zh_ui { "中文" } else { "Chinese" }.to_string(),
            0x09 => if zh_ui { "英语" } else { "English" }.to_string(),
            _ => format!("0x{lang_id:04X}"),
        },
    }
}

pub fn ime_lang_badge(lang_id: u16) -> &'static str {
    match lang_id {
        0x0404 | 0x0C04 | 0x1404 => "繁",
        _ => match lang_id & 0x03FF {
            0x04 => "中",
            0x09 => "EN",
            0x11 => "あ",
            0x12 => "한",
            _ => "KB",
        },
    }
}

fn read_tip_registry_info(lang_id: u16, clsid: &GUID, profile: &GUID) -> Option<(String, String, i32)> {
    static TIP_REG_CACHE: OnceLock<Mutex<HashMap<(u16, u128, u128), Option<(String, String, i32)>>>> =
        OnceLock::new();
    let key = (lang_id, clsid.to_u128(), profile.to_u128());
    let cache = TIP_REG_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&key) {
            return hit.clone();
        }
    }
    let val = read_tip_registry_info_uncached(lang_id, clsid, profile);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, val.clone());
    }
    val
}

fn read_tip_registry_info_from_root(
    root: windows::Win32::System::Registry::HKEY,
    sub: &str,
) -> Option<(String, String, i32)> {
    let sub_w = to_wide(sub);
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let read_sz = |name: &str| -> String {
            let k = to_wide(name);
            let mut buf = [0u16; 260];
            let mut sz = (buf.len() * 2) as u32;
            let mut ty = REG_SZ;
            if RegQueryValueExW(
                hkey,
                PCWSTR(k.as_ptr()),
                None,
                Some(&mut ty),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut sz),
            )
            .is_ok()
            {
                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                String::from_utf16_lossy(&buf[..len])
            } else {
                String::new()
            }
        };
        let display_desc = resolve_indirect_string(&read_sz("Display Description"));
        let desc = if !display_desc.is_empty() {
            display_desc
        } else {
            resolve_indirect_string(&read_sz("Description"))
        };
        let icon_file = read_sz("IconFile");
        let k_idx = to_wide("IconIndex");
        let mut icon_idx: u32 = 0;
        let mut isz = std::mem::size_of::<u32>() as u32;
        let mut ity = REG_DWORD;
        let has_idx = RegQueryValueExW(
            hkey,
            PCWSTR(k_idx.as_ptr()),
            None,
            Some(&mut ity),
            Some(&mut icon_idx as *mut u32 as *mut u8),
            Some(&mut isz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if desc.is_empty() && icon_file.is_empty() && !has_idx {
            None
        } else {
            Some((desc, icon_file, icon_idx as i32))
        }
    }
}

fn read_tip_registry_info_uncached(lang_id: u16, clsid: &GUID, profile: &GUID) -> Option<(String, String, i32)> {
    let clsid_s = guid_to_braced_str(clsid);
    let prof_s = guid_to_braced_str(profile);
    let sub_hklm = format!(
        "SOFTWARE\\Microsoft\\CTF\\TIP\\{clsid_s}\\LanguageProfile\\0x{lang_id:08X}\\{prof_s}"
    );
    let sub_hkcu = format!(
        "Software\\Microsoft\\CTF\\TIP\\{clsid_s}\\LanguageProfile\\0x{lang_id:08X}\\{prof_s}"
    );
    let hkcu = read_tip_registry_info_from_root(HKEY_CURRENT_USER, &sub_hkcu);
    let hklm = read_tip_registry_info_from_root(HKEY_LOCAL_MACHINE, &sub_hklm);
    match (hkcu, hklm) {
        (Some((d1, f1, i1)), Some((d2, f2, i2))) => {
            let desc = if !d1.is_empty() { d1 } else { d2 };
            let (icon_file, icon_index) = if !f1.is_empty() { (f1, i1) } else { (f2, i2) };
            if desc.is_empty() && icon_file.is_empty() {
                None
            } else {
                Some((desc, icon_file, icon_index))
            }
        }
        (Some((d, f, i)), None) | (None, Some((d, f, i))) => {
            if d.is_empty() && f.is_empty() {
                None
            } else {
                Some((d, f, i))
            }
        }
        (None, None) => None,
    }
}

const CLSID_INPUT_SWITCH_CONTROL: GUID =
    GUID::from_u128(0xB9BC2A50_43C3_41AA_A086_5DB14E184BAE);
const IID_IINPUT_SWITCH_CONTROL: GUID =
    GUID::from_u128(0xB9BC2A50_43C3_41AA_A082_5DB14E184BAE);
const IID_IINPUT_SWITCH_CALLBACK: GUID =
    GUID::from_u128(0xB9BC2A50_43C3_41AA_A083_5DB14E184BAE);

const ISCT_IDL_DESKTOP: i32 = 0;
const ISCT_IDL_DESKTOP_XAML: i32 = 7;

pub(crate) const fn input_switch_uses_sv2_abi(major: u32, build: u32) -> bool {
    major > 10 || (major == 10 && build >= 22621)
}

#[repr(C)]
struct IInputSwitchControlVtblLegacy {
    base: IUnknown_Vtbl,
    init: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    set_callback: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    show_input_switch: unsafe extern "system" fn(*mut c_void, *const RECT) -> HRESULT,
    get_profile_count: unsafe extern "system" fn(*mut c_void, *mut u32, *mut BOOL) -> HRESULT,
    get_current_profile: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    register_hotkeys: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    click_ime_mode_item: unsafe extern "system" fn(*mut c_void, i32, POINT, *const RECT) -> HRESULT,
    force_hide: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    show_touch_keyboard_input_switch:
        unsafe extern "system" fn(*mut c_void, *const RECT, i32, i32, u32, i32) -> HRESULT,
    get_context_flags: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    set_context_override_mode: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    get_current_ime_mode_item: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    activate_input_profile: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    set_user_sid: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
}

#[repr(C)]
struct IInputSwitchControlVtblSv2 {
    base: IUnknown_Vtbl,
    init: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    set_callback: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    show_input_switch: unsafe extern "system" fn(*mut c_void, *const RECT) -> HRESULT,
    get_profile_count: unsafe extern "system" fn(*mut c_void, *mut u32, *mut BOOL) -> HRESULT,
    get_current_profile: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    register_hotkeys: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    click_ime_mode_item: unsafe extern "system" fn(*mut c_void, i32, POINT, *const RECT) -> HRESULT,
    click_ime_mode_item_with_anchor:
        unsafe extern "system" fn(*mut c_void, i32, *mut c_void) -> HRESULT,
    force_hide: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    show_touch_keyboard_input_switch:
        unsafe extern "system" fn(*mut c_void, *const RECT, i32, i32, u32, i32) -> HRESULT,
    get_context_flags: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    set_context_override_mode: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    get_current_ime_mode_item: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    activate_input_profile: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    set_user_sid: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct InputSwitchProfileDataSv2 {
    hkl: u32,
    short_language_name: PWSTR,
    language_name: PWSTR,
    short_layout_name: PWSTR,
    layout_name: PWSTR,
    short_layout_is_diff: BOOL,
    is_ime: BOOL,
    desktop_incompat_ime: BOOL,
    immersive_incompat_ime: BOOL,
    _gap_ni: [u8; 8],
    bcp47: PWSTR,
    font_face_name: PWSTR,
    font_size_adjustment: i32,
    font_baseline_adjustment: i32,
    font_vertical: BOOL,
    ime_icon_file_name: PWSTR,
    ime_icon_index: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct InputSwitchProfileDataLegacy {
    hkl: u32,
    short_language_name: PWSTR,
    language_name: PWSTR,
    short_layout_name: PWSTR,
    layout_name: PWSTR,
    short_layout_is_diff: BOOL,
    is_ime: BOOL,
    desktop_incompat_ime: BOOL,
    immersive_incompat_ime: BOOL,
    bcp47: PWSTR,
    font_face_name: PWSTR,
    font_size_adjustment: i32,
    font_baseline_adjustment: i32,
    font_vertical: BOOL,
    ime_icon_file_name: PWSTR,
    ime_icon_index: i32,
}

#[repr(C)]
union InputSwitchProfileBuffer {
    sv2: InputSwitchProfileDataSv2,
    legacy: InputSwitchProfileDataLegacy,
    _guard: [u8; 256],
}

#[repr(C)]
#[derive(Copy, Clone)]
struct InputSwitchImeModeData {
    tooltip: PWSTR,
    hicon: HICON,
    disabled: BOOL,
    hidden: BOOL,
    icon_glyph: PWSTR,
    reserved: *mut c_void,
}

#[repr(C)]
union InputSwitchImeModeBuffer {
    data: InputSwitchImeModeData,
    _guard: [u8; 128],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InputSwitchSnapshot {
    pub hkl: u32,
    pub lang_id: u16,
    pub short_lang: String,
    pub layout_name: String,
    pub is_ime: bool,
    pub bcp47: String,
    pub icon_file: String,
    pub icon_index: i32,
}

impl InputSwitchSnapshot {
    pub(crate) fn is_meaningful(&self) -> bool {
        let has_identity = !self.layout_name.is_empty()
            || !self.bcp47.is_empty()
            || !self.icon_file.is_empty()
            || !self.short_lang.is_empty();
        if !has_identity {
            return false;
        }
        self.is_ime || self.hkl != 0 || self.lang_id != 0
    }
}

pub(crate) fn bcp47_to_lang_id(tag: &str) -> u16 {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        return 0;
    }
    let wide = to_wide(trimmed);
    let lcid = unsafe { LocaleNameToLCID(PCWSTR(wide.as_ptr()), 0) };
    if lcid != 0 && lcid != 0x1000 {
        return (lcid & 0xFFFF) as u16;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("zh-hans") || lower.starts_with("zh-cn") || lower.starts_with("zh-sg") {
        0x0804
    } else if lower.starts_with("zh-hant") || lower.starts_with("zh-tw") {
        0x0404
    } else if lower.starts_with("zh-hk") {
        0x0C04
    } else if lower.starts_with("zh-mo") {
        0x1404
    } else if lower.starts_with("zh") {
        0x0804
    } else if lower.starts_with("en-us") {
        0x0409
    } else if lower.starts_with("en-gb") {
        0x0809
    } else if lower.starts_with("en") {
        0x0409
    } else if lower.starts_with("ja") {
        0x0411
    } else if lower.starts_with("ko") {
        0x0412
    } else if lower.starts_with("de") {
        0x0407
    } else if lower.starts_with("fr") {
        0x040C
    } else if lower.starts_with("es") {
        0x040A
    } else if lower.starts_with("ru") {
        0x0419
    } else if lower.starts_with("it") {
        0x0410
    } else if lower.starts_with("pt") {
        0x0416
    } else {
        0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InputSwitchModeSnapshot {
    pub tooltip: String,
    pub disabled: bool,
    pub hidden: bool,
    pub glyph: String,
    pub has_icon: bool,
}

static IME_LAST_SWITCH_SNAPSHOT: Mutex<Option<InputSwitchSnapshot>> = Mutex::new(None);
static IME_INPUT_SWITCH_EVENT_SEQ: AtomicU64 = AtomicU64::new(0);

fn store_last_input_switch_snapshot(snap: Option<InputSwitchSnapshot>) {
    if let Ok(mut guard) = IME_LAST_SWITCH_SNAPSHOT.lock() {
        *guard = snap;
    }
}

fn load_last_input_switch_snapshot() -> Option<InputSwitchSnapshot> {
    IME_LAST_SWITCH_SNAPSHOT
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
}

unsafe fn take_co_task_pwstr(ptr: PWSTR) -> String {
    if ptr.0.is_null() {
        return String::new();
    }
    let slice = std::slice::from_raw_parts(ptr.0, 1024);
    let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let out = String::from_utf16_lossy(&slice[..len]).trim().to_string();
    CoTaskMemFree(Some(ptr.0 as *const c_void));
    out
}

#[repr(C)]
struct IInputSwitchCallbackVtbl {
    base: IUnknown_Vtbl,
    on_update_profile: unsafe extern "system" fn(*mut c_void, *const c_void) -> HRESULT,
    on_update_tsf_floating_flags: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    on_profile_count_change: unsafe extern "system" fn(*mut c_void, u32, BOOL) -> HRESULT,
    on_show_hide: unsafe extern "system" fn(*mut c_void, BOOL, BOOL, BOOL) -> HRESULT,
    on_ime_mode_item_update: unsafe extern "system" fn(*mut c_void, *const c_void) -> HRESULT,
    on_modality_selected: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    on_context_flags_change: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    on_touch_keyboard_manual_invoke: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    _extra: [unsafe extern "system" fn(*mut c_void, usize, usize, usize) -> HRESULT; 16],
}

#[repr(C)]
struct InputSwitchCallbackObj {
    vtbl: *const IInputSwitchCallbackVtbl,
    refs: AtomicU32,
}

static INPUT_SWITCH_CALLBACK_VTBL: IInputSwitchCallbackVtbl = IInputSwitchCallbackVtbl {
    base: IUnknown_Vtbl {
        QueryInterface: input_switch_cb_qi,
        AddRef: input_switch_cb_addref,
        Release: input_switch_cb_release,
    },
    on_update_profile: input_switch_cb_on_update_profile,
    on_update_tsf_floating_flags: input_switch_cb_on_u32_wake,
    on_profile_count_change: input_switch_cb_on_profile_count_change,
    on_show_hide: input_switch_cb_on_show_hide,
    on_ime_mode_item_update: input_switch_cb_on_ime_mode_item_update,
    on_modality_selected: input_switch_cb_on_i32,
    on_context_flags_change: input_switch_cb_on_u32_wake,
    on_touch_keyboard_manual_invoke: input_switch_cb_on_void,
    _extra: [input_switch_cb_on_extra; 16],
};

unsafe extern "system" fn input_switch_cb_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    *ppv = std::ptr::null_mut();
    if riid.is_null() {
        return E_NOINTERFACE;
    }
    let iid = *riid;
    if iid == IUnknown::IID || iid == IID_IINPUT_SWITCH_CALLBACK {
        *ppv = this;
        input_switch_cb_addref(this);
        S_OK
    } else {
        E_NOINTERFACE
    }
}

unsafe extern "system" fn input_switch_cb_addref(this: *mut c_void) -> u32 {
    let obj = &*(this as *const InputSwitchCallbackObj);
    obj.refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn input_switch_cb_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const InputSwitchCallbackObj);
    let prev = obj.refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut InputSwitchCallbackObj));
    }
    prev.saturating_sub(1)
}

unsafe extern "system" fn input_switch_cb_on_update_profile(
    _this: *mut c_void,
    _data: *const c_void,
) -> HRESULT {
    IME_INPUT_SWITCH_EVENT_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
    S_OK
}

unsafe extern "system" fn input_switch_cb_on_profile_count_change(
    _this: *mut c_void,
    _count: u32,
    _ime_visible: BOOL,
) -> HRESULT {
    IME_INPUT_SWITCH_EVENT_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
    S_OK
}

unsafe extern "system" fn input_switch_cb_on_ime_mode_item_update(
    _this: *mut c_void,
    _data: *const c_void,
) -> HRESULT {
    IME_INPUT_SWITCH_EVENT_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
    S_OK
}

unsafe extern "system" fn input_switch_cb_on_u32_wake(_this: *mut c_void, _: u32) -> HRESULT {
    IME_INPUT_SWITCH_EVENT_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
    S_OK
}

unsafe extern "system" fn input_switch_cb_on_extra(
    _this: *mut c_void,
    _: usize,
    _: usize,
    _: usize,
) -> HRESULT {
    IME_INPUT_SWITCH_EVENT_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
    S_OK
}

unsafe extern "system" fn input_switch_cb_on_show_hide(
    _this: *mut c_void,
    _: BOOL,
    _: BOOL,
    _: BOOL,
) -> HRESULT {
    S_OK
}

unsafe extern "system" fn input_switch_cb_on_i32(_this: *mut c_void, _: i32) -> HRESULT {
    S_OK
}

unsafe extern "system" fn input_switch_cb_on_void(_this: *mut c_void) -> HRESULT {
    S_OK
}

struct InputSwitchClient {
    raw: NonNull<c_void>,
    is_sv2: bool,
    callback: *mut InputSwitchCallbackObj,
}

impl InputSwitchClient {
    fn new(with_callback: bool) -> Option<Self> {
        let ver = crate::native::compat::os_capabilities().version;
        let is_sv2 = input_switch_uses_sv2_abi(ver.major, ver.build);
        unsafe {
            let unk = CoCreateInstance::<_, IUnknown>(
                &CLSID_INPUT_SWITCH_CONTROL,
                None,
                CLSCTX_INPROC_SERVER,
            )
            .ok()?;
            let mut iface_raw: *mut c_void = std::ptr::null_mut();
            let qi_hr = (Interface::vtable(&unk).QueryInterface)(
                Interface::as_raw(&unk),
                &IID_IINPUT_SWITCH_CONTROL,
                &mut iface_raw,
            );
            drop(unk);
            let raw = if qi_hr.is_ok() {
                NonNull::new(iface_raw)?
            } else {
                return None;
            };

            let init_fn = if is_sv2 {
                (*(raw.as_ptr() as *const *const IInputSwitchControlVtblSv2))
                    .as_ref()?
                    .init
            } else {
                (*(raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy))
                    .as_ref()?
                    .init
            };

            let init_hr = if is_sv2 {
                let hr = init_fn(raw.as_ptr(), ISCT_IDL_DESKTOP_XAML);
                if hr.is_ok() {
                    hr
                } else {
                    init_fn(raw.as_ptr(), ISCT_IDL_DESKTOP)
                }
            } else {
                init_fn(raw.as_ptr(), ISCT_IDL_DESKTOP)
            };
            if init_hr.is_err() {
                let release_fn = (*(raw.as_ptr() as *const *const IUnknown_Vtbl))
                    .as_ref()
                    .map(|v| v.Release);
                if let Some(rel) = release_fn {
                    rel(raw.as_ptr());
                }
                return None;
            }

            let mut callback = std::ptr::null_mut();
            if with_callback {
                let cb_ptr = Box::into_raw(Box::new(InputSwitchCallbackObj {
                    vtbl: &INPUT_SWITCH_CALLBACK_VTBL,
                    refs: AtomicU32::new(1),
                }));
                let set_cb_fn = if is_sv2 {
                    (*(raw.as_ptr() as *const *const IInputSwitchControlVtblSv2))
                        .as_ref()?
                        .set_callback
                } else {
                    (*(raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy))
                        .as_ref()?
                        .set_callback
                };
                if set_cb_fn(raw.as_ptr(), cb_ptr as *mut c_void).is_ok() {
                    callback = cb_ptr;
                } else {
                    input_switch_cb_release(cb_ptr as *mut c_void);
                }
            }

            Some(Self {
                raw,
                is_sv2,
                callback,
            })
        }
    }

    fn get_current_profile(&self) -> Option<InputSwitchSnapshot> {
        unsafe {
            let mut buf: InputSwitchProfileBuffer = std::mem::zeroed();
            let hr = if self.is_sv2 {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblSv2));
                (vtbl.get_current_profile)(self.raw.as_ptr(), &mut buf as *mut _ as *mut c_void)
            } else {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy));
                (vtbl.get_current_profile)(self.raw.as_ptr(), &mut buf as *mut _ as *mut c_void)
            };
            if hr.is_err() {
                return None;
            }
            if self.is_sv2 {
                let d = buf.sv2;
                let short_lang = take_co_task_pwstr(d.short_language_name);
                let _lang_name = take_co_task_pwstr(d.language_name);
                let _short_layout = take_co_task_pwstr(d.short_layout_name);
                let layout_name = take_co_task_pwstr(d.layout_name);
                let bcp47 = take_co_task_pwstr(d.bcp47);
                let _font_face = take_co_task_pwstr(d.font_face_name);
                let icon_file = take_co_task_pwstr(d.ime_icon_file_name);
                let icon_index = if icon_file.is_empty() { 0 } else { d.ime_icon_index };
                let raw_lang_id = (d.hkl & 0xFFFF) as u16;
                let lang_id = if raw_lang_id != 0 {
                    raw_lang_id
                } else {
                    bcp47_to_lang_id(&bcp47)
                };
                let is_ime = d.is_ime.as_bool()
                    || (d.hkl == 0 && (!layout_name.is_empty() || !icon_file.is_empty()));
                Some(InputSwitchSnapshot {
                    hkl: d.hkl,
                    lang_id,
                    short_lang,
                    layout_name,
                    is_ime,
                    bcp47,
                    icon_file,
                    icon_index,
                })
            } else {
                let d = buf.legacy;
                let short_lang = take_co_task_pwstr(d.short_language_name);
                let _lang_name = take_co_task_pwstr(d.language_name);
                let _short_layout = take_co_task_pwstr(d.short_layout_name);
                let layout_name = take_co_task_pwstr(d.layout_name);
                let bcp47 = take_co_task_pwstr(d.bcp47);
                let _font_face = take_co_task_pwstr(d.font_face_name);
                let icon_file = take_co_task_pwstr(d.ime_icon_file_name);
                let icon_index = if icon_file.is_empty() { 0 } else { d.ime_icon_index };
                let raw_lang_id = (d.hkl & 0xFFFF) as u16;
                let lang_id = if raw_lang_id != 0 {
                    raw_lang_id
                } else {
                    bcp47_to_lang_id(&bcp47)
                };
                let is_ime = d.is_ime.as_bool()
                    || (d.hkl == 0 && (!layout_name.is_empty() || !icon_file.is_empty()));
                Some(InputSwitchSnapshot {
                    hkl: d.hkl,
                    lang_id,
                    short_lang,
                    layout_name,
                    is_ime,
                    bcp47,
                    icon_file,
                    icon_index,
                })
            }
        }
    }

    fn get_current_ime_mode_item(&self) -> Option<InputSwitchModeSnapshot> {
        unsafe {
            let mut buf: InputSwitchImeModeBuffer = std::mem::zeroed();
            let hr = if self.is_sv2 {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblSv2));
                (vtbl.get_current_ime_mode_item)(
                    self.raw.as_ptr(),
                    &mut buf as *mut _ as *mut c_void,
                )
            } else {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy));
                (vtbl.get_current_ime_mode_item)(
                    self.raw.as_ptr(),
                    &mut buf as *mut _ as *mut c_void,
                )
            };
            if hr.is_err() {
                return None;
            }
            let d = buf.data;
            let tooltip = take_co_task_pwstr(d.tooltip);
            let glyph = take_co_task_pwstr(d.icon_glyph);
            let has_icon = !d.hicon.0.is_null();
            if has_icon {
                let _ = DestroyIcon(d.hicon);
            }
            Some(InputSwitchModeSnapshot {
                tooltip,
                disabled: d.disabled.as_bool(),
                hidden: d.hidden.as_bool(),
                glyph,
                has_icon,
            })
        }
    }

    fn activate_input_profile(&self, tip_str: &str) -> bool {
        let wide = to_wide(tip_str);
        unsafe {
            let hr = if self.is_sv2 {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblSv2));
                (vtbl.activate_input_profile)(self.raw.as_ptr(), PCWSTR(wide.as_ptr()))
            } else {
                let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy));
                (vtbl.activate_input_profile)(self.raw.as_ptr(), PCWSTR(wide.as_ptr()))
            };
            hr.is_ok()
        }
    }
}

impl Drop for InputSwitchClient {
    fn drop(&mut self) {
        unsafe {
            if !self.callback.is_null() {
                if self.is_sv2 {
                    let vtbl = &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblSv2));
                    let _ = (vtbl.set_callback)(self.raw.as_ptr(), std::ptr::null_mut());
                } else {
                    let vtbl =
                        &*(*(self.raw.as_ptr() as *const *const IInputSwitchControlVtblLegacy));
                    let _ = (vtbl.set_callback)(self.raw.as_ptr(), std::ptr::null_mut());
                }
                input_switch_cb_release(self.callback as *mut c_void);
                self.callback = std::ptr::null_mut();
            }
            let unk_vtbl = &*(*(self.raw.as_ptr() as *const *const IUnknown_Vtbl));
            (unk_vtbl.Release)(self.raw.as_ptr());
        }
    }
}

pub(crate) fn expand_env_vars_in_path(path: &str) -> String {
    let trimmed = path.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(trimmed.len());
    let mut rest = trimmed;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if !var_name.is_empty() {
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
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn normalize_ime_icon_path(path: &str) -> String {
    let expanded = expand_env_vars_in_path(path);
    if expanded.is_empty() {
        return String::new();
    }
    expanded.replace('/', "\\").to_ascii_lowercase()
}

fn lookup_tip_registry_by_snapshot(
    lang_id: u16,
    snap: &InputSwitchSnapshot,
) -> Option<(String, String, i32)> {
    if lang_id == 0 {
        return None;
    }
    let target_name = snap.layout_name.trim();
    let target_icon = normalize_ime_icon_path(&snap.icon_file);
    let mut seen: HashSet<(u128, u128)> = HashSet::new();
    let mut candidates: Vec<(String, String, i32)> = Vec::new();

    for (root, base) in [
        (HKEY_CURRENT_USER, "Software\\Microsoft\\CTF\\TIP"),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\CTF\\TIP"),
    ] {
        for clsid_str in enum_reg_subkeys(root, base) {
            let Some(svc) = parse_braced_guid(&clsid_str) else {
                continue;
            };
            let lp_path = format!("{base}\\{clsid_str}\\LanguageProfile\\0x{lang_id:08X}");
            for prof_str in enum_reg_subkeys(root, &lp_path) {
                let Some(gp) = parse_braced_guid(&prof_str) else {
                    continue;
                };
                if !seen.insert((svc.to_u128(), gp.to_u128())) {
                    continue;
                }
                if let Some(info) = read_tip_registry_info(lang_id, &svc, &gp) {
                    if !target_name.is_empty() && info.0.trim().eq_ignore_ascii_case(target_name) {
                        return Some(info);
                    }
                    candidates.push(info);
                }
            }
        }
    }

    if !target_icon.is_empty() {
        let path_matches: Vec<(String, String, i32)> = candidates
            .iter()
            .filter(|(_, ifile, _)| normalize_ime_icon_path(ifile) == target_icon)
            .cloned()
            .collect();
        if let Some(exact) = path_matches
            .iter()
            .find(|(_, _, iidx)| *iidx == snap.icon_index)
            .cloned()
        {
            return Some(exact);
        }
        if path_matches.len() == 1 {
            return path_matches.into_iter().next();
        }
    }

    if !target_name.is_empty() {
        let target_lower = target_name.to_ascii_lowercase();
        let fuzzy: Vec<(String, String, i32)> = candidates
            .into_iter()
            .filter(|(desc, _, _)| {
                let d = desc.trim().to_ascii_lowercase();
                !d.is_empty() && (d.contains(&target_lower) || target_lower.contains(&d))
            })
            .collect();
        if fuzzy.len() == 1 {
            return fuzzy.into_iter().next();
        }
    }

    None
}

pub(crate) fn match_input_switch_snapshot_to_profile(
    snap: &InputSwitchSnapshot,
    profiles: &[ImeProfileInfo],
) -> Option<usize> {
    if !snap.is_meaningful() {
        return None;
    }
    if snap.is_ime {
        let name_norm = snap.layout_name.trim();
        let icon_norm = normalize_ime_icon_path(&snap.icon_file);
        let tip_indices: Vec<usize> = profiles
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.dw_profile_type == TF_PROFILETYPE_INPUTPROCESSOR
                    && (snap.lang_id == 0 || p.lang_id == snap.lang_id)
            })
            .map(|(i, _)| i)
            .collect();

        if !icon_norm.is_empty() && !name_norm.is_empty() {
            if let Some(&idx) = tip_indices.iter().find(|&&i| {
                let p = &profiles[i];
                normalize_ime_icon_path(&p.icon_file) == icon_norm
                    && p.icon_index == snap.icon_index
                    && p.description.trim().eq_ignore_ascii_case(name_norm)
            }) {
                return Some(idx);
            }
        }
        if !name_norm.is_empty() {
            let exact_name: Vec<usize> = tip_indices
                .iter()
                .copied()
                .filter(|&i| profiles[i].description.trim().eq_ignore_ascii_case(name_norm))
                .collect();
            if let Some(&idx) = exact_name.iter().find(|&&i| profiles[i].enabled) {
                return Some(idx);
            }
            if let Some(&idx) = exact_name.first() {
                return Some(idx);
            }
        }
        if !icon_norm.is_empty() {
            let icon_matches: Vec<usize> = tip_indices
                .iter()
                .copied()
                .filter(|&i| {
                    normalize_ime_icon_path(&profiles[i].icon_file) == icon_norm
                        && profiles[i].icon_index == snap.icon_index
                })
                .collect();
            if icon_matches.len() == 1 {
                return Some(icon_matches[0]);
            }
            let enabled_icon: Vec<usize> = icon_matches
                .iter()
                .copied()
                .filter(|&i| profiles[i].enabled)
                .collect();
            if enabled_icon.len() == 1 {
                return Some(enabled_icon[0]);
            }
            if icon_matches.is_empty() {
                let path_only: Vec<usize> = tip_indices
                    .iter()
                    .copied()
                    .filter(|&i| normalize_ime_icon_path(&profiles[i].icon_file) == icon_norm)
                    .collect();
                if path_only.len() == 1 {
                    return Some(path_only[0]);
                }
                let enabled_path_only: Vec<usize> = path_only
                    .iter()
                    .copied()
                    .filter(|&i| profiles[i].enabled)
                    .collect();
                if enabled_path_only.len() == 1 {
                    return Some(enabled_path_only[0]);
                }
            }
        }
        if !name_norm.is_empty() {
            let name_lower = name_norm.to_ascii_lowercase();
            let fuzzy_enabled: Vec<usize> = tip_indices
                .iter()
                .copied()
                .filter(|&i| {
                    if !profiles[i].enabled {
                        return false;
                    }
                    let d = profiles[i].description.trim().to_ascii_lowercase();
                    !d.is_empty() && (d.contains(&name_lower) || name_lower.contains(&d))
                })
                .collect();
            if fuzzy_enabled.len() == 1 {
                return Some(fuzzy_enabled[0]);
            }
        }
        None
    } else {
        let kbd_indices: Vec<usize> = profiles
            .iter()
            .enumerate()
            .filter(|(_, p)| p.dw_profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT)
            .map(|(i, _)| i)
            .collect();
        if let Some(&idx) = kbd_indices
            .iter()
            .find(|&&i| ((profiles[i].hkl as usize) & 0xFFFF_FFFF) as u32 == snap.hkl)
        {
            return Some(idx);
        }
        let target_klid = hkl_to_klid(snap.hkl as isize, snap.lang_id);
        if let Some(&idx) = kbd_indices.iter().find(|&&i| {
            profiles[i].lang_id == snap.lang_id
                && hkl_to_klid(profiles[i].hkl, profiles[i].lang_id) == target_klid
        }) {
            return Some(idx);
        }
        let same_lang: Vec<usize> = kbd_indices
            .iter()
            .copied()
            .filter(|&i| profiles[i].lang_id == snap.lang_id)
            .collect();
        if same_lang.len() == 1 {
            return Some(same_lang[0]);
        }
        None
    }
}

pub(crate) fn apply_input_switch_active_profile(
    profiles: &mut [ImeProfileInfo],
    snap: &InputSwitchSnapshot,
) -> bool {
    let Some(idx) = match_input_switch_snapshot_to_profile(snap, profiles) else {
        return false;
    };
    for (i, p) in profiles.iter_mut().enumerate() {
        p.is_active = i == idx;
    }
    true
}

pub(crate) fn infer_native_mode_from_input_switch_mode(
    mode: &InputSwitchModeSnapshot,
) -> Option<bool> {
    if let Some(ch) = mode.glyph.chars().next() {
        match ch {
            '\u{E97E}' => return Some(false),
            '\u{E986}' | '\u{E987}' | '\u{E988}' | '\u{E989}' | '\u{E98A}' => return Some(true),
            _ => {}
        }
    }
    let tip = mode.tooltip.trim().to_ascii_lowercase();
    if tip.is_empty() {
        return None;
    }
    if tip.contains("中/英") || tip.contains("中英") || tip.contains("chinese/english") {
        return None;
    }
    let has_en = tip.contains("english")
        || tip.contains("英文")
        || tip.contains("alphanumeric")
        || tip.contains("半角英数");
    let has_native = tip.contains("中文")
        || tip.contains("chinese")
        || tip.contains("hiragana")
        || tip.contains("平仮名");
    match (has_native, has_en) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TsfModeProbe {
    Present,
    Absent,
    Unavailable,
}

pub fn is_cjk_lang_id(lang_id: u16) -> bool {
    matches!(lang_id & 0x03FF, 0x04 | 0x11 | 0x12)
}

pub fn ime_lang_short_code(lang_id: u16) -> String {
    match lang_id & 0x03FF {
        0x04 => "ZH".to_string(),
        0x09 => "EN".to_string(),
        0x11 => "JP".to_string(),
        0x12 => "KO".to_string(),
        0x07 => "DE".to_string(),
        0x0C => "FR".to_string(),
        0x0A => "ES".to_string(),
        0x19 => "RU".to_string(),
        0x10 => "IT".to_string(),
        0x16 => "PT".to_string(),
        _ => "KB".to_string(),
    }
}

pub fn fallback_mode_label(lang_id: u16, is_native_mode: bool) -> &'static str {
    match lang_id & 0x03FF {
        0x04 => {
            if is_native_mode {
                "中"
            } else {
                "英"
            }
        }
        0x11 => {
            if is_native_mode {
                "あ"
            } else {
                "A"
            }
        }
        0x12 => {
            if is_native_mode {
                "한"
            } else {
                "A"
            }
        }
        _ => {
            if is_native_mode {
                "IME"
            } else {
                "A"
            }
        }
    }
}

pub fn should_show_ime_mode_button(
    is_tip_profile: bool,
    hkl_is_imm_ime: bool,
    lang_id: u16,
    tsf_probe: TsfModeProbe,
) -> bool {
    if tsf_probe == TsfModeProbe::Present {
        return true;
    }
    if !is_tip_profile && !hkl_is_imm_ime {
        return false;
    }
    is_cjk_lang_id(lang_id)
}

fn hash_bytes_fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

unsafe fn find_tsf_input_mode_item(imgr: &ITfLangBarItemMgr) -> Option<ITfLangBarItem> {
    if let Ok(item) = imgr.GetItem(&GUID_LBI_INPUTMODE) {
        return Some(item);
    }
    let Ok(enumerator) = imgr.EnumItems() else {
        return None;
    };
    let mut buf: [Option<ITfLangBarItem>; 16] = Default::default();
    let mut fetched = 0u32;
    while enumerator.Next(&mut buf, &mut fetched).is_ok() && fetched > 0 {
        for item in buf.iter_mut().take(fetched as usize).filter_map(|x| x.take()) {
            let mut info = TF_LANGBARITEMINFO::default();
            if item.GetInfo(&mut info).is_ok() {
                if info.clsidService == GUID_MS_SYSTEM_LANGBAR
                    || info.clsidService == GUID_MS_LANGBAR_HELP
                {
                    continue;
                }
                if info.guidItem == GUID_LBI_INPUTMODE {
                    return Some(item);
                }
            }
        }
        fetched = 0;
    }
    None
}

#[allow(dead_code)]
unsafe fn probe_tsf_input_mode(
    target_hwnd: HWND,
    target_tid: u32,
    cached_lbm: Option<&ITfLangBarMgr>,
) -> (TsfModeProbe, Option<ImeModeIcon>, String, String, Option<GUID>) {
    if target_tid == 0 || (!target_hwnd.0.is_null() && IsHungAppWindow(target_hwnd).as_bool()) {
        return (
            TsfModeProbe::Unavailable,
            None,
            String::new(),
            String::new(),
            None,
        );
    }
    let owned_lbm;
    let lbm = if let Some(l) = cached_lbm {
        l
    } else {
        let Ok(created) =
            CoCreateInstance::<_, ITfLangBarMgr>(&CLSID_TF_LangBarMgr, None, CLSCTX_INPROC_SERVER)
        else {
            return (
                TsfModeProbe::Unavailable,
                None,
                String::new(),
                String::new(),
                None,
            );
        };
        owned_lbm = created;
        &owned_lbm
    };
    let mut imgr_opt: Option<ITfLangBarItemMgr> = None;
    let mut out_tid = 0u32;
    if lbm
        .GetThreadLangBarItemMgr(target_tid, &mut imgr_opt, &mut out_tid)
        .is_err()
    {
        return (
            TsfModeProbe::Unavailable,
            None,
            String::new(),
            String::new(),
            None,
        );
    }
    let Some(imgr) = imgr_opt else {
        return (
            TsfModeProbe::Unavailable,
            None,
            String::new(),
            String::new(),
            None,
        );
    };
    let Some(item) = find_tsf_input_mode_item(&imgr) else {
        return (
            TsfModeProbe::Absent,
            None,
            String::new(),
            String::new(),
            None,
        );
    };
    let status = item.GetStatus().unwrap_or(0);
    if (status & TF_LBI_STATUS_DISABLED) != 0 {
        return (
            TsfModeProbe::Absent,
            None,
            String::new(),
            String::new(),
            None,
        );
    }

    let mut info = TF_LANGBARITEMINFO::default();
    let got_info = item.GetInfo(&mut info).is_ok();
    let svc_clsid = if got_info && info.clsidService != GUID::zeroed() {
        Some(info.clsidService)
    } else {
        None
    };
    let text_color_icon = got_info && (info.dwStyle & TF_LBI_STYLE_TEXTCOLORICON) != 0;
    let tooltip = item
        .GetTooltipString()
        .ok()
        .map(|b| b.to_string().trim().to_string())
        .unwrap_or_default();

    let mut mode_text = String::new();
    let mut mode_icon: Option<ImeModeIcon> = None;

    if let Ok(btn) = item.cast::<ITfLangBarItemButton>() {
        if let Ok(txt) = btn.GetText() {
            let t = txt.to_string().trim().to_string();
            if !t.is_empty() && t.chars().count() <= 3 {
                mode_text = t;
            }
        }
        if let Ok(hicon) = btn.GetIcon() {
            if !hicon.0.is_null() {
                if let Some((w, h, bgra)) = extract_hicon_premul_bgra(hicon) {
                    let hash = hash_bytes_fnv1a(&bgra);
                    mode_icon = Some(ImeModeIcon {
                        w,
                        h,
                        hash,
                        text_color_icon,
                        bgra,
                    });
                }
                let _ = DestroyIcon(hicon);
            }
        }
    } else if let Ok(bmp_btn) = item.cast::<ITfLangBarItemBitmapButton>() {
        if let Ok(txt) = bmp_btn.GetText() {
            let t = txt.to_string().trim().to_string();
            if !t.is_empty() && t.chars().count() <= 3 {
                mode_text = t;
            }
        }
    }

    (TsfModeProbe::Present, mode_icon, mode_text, tooltip, svc_clsid)
}

fn foreground_is_chinese_mode(focus_hwnd: HWND, top_hwnd: HWND) -> Option<bool> {
    unsafe {
        let mut ime_wnd = if !focus_hwnd.0.is_null() {
            ImmGetDefaultIMEWnd(focus_hwnd)
        } else {
            HWND::default()
        };
        if ime_wnd.0.is_null() && !top_hwnd.0.is_null() && top_hwnd != focus_hwnd {
            ime_wnd = ImmGetDefaultIMEWnd(top_hwnd);
        }
        if !ime_wnd.0.is_null() && !IsHungAppWindow(ime_wnd).as_bool() {
            let mut open_val = 0usize;
            let got_open = SendMessageTimeoutW(
                ime_wnd,
                WM_IME_CONTROL,
                WPARAM(IMC_GETOPENSTATUS),
                LPARAM(0),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                25,
                Some(&mut open_val),
            )
            .0 != 0;
            if got_open {
                if open_val == 0 {
                    return Some(false);
                }
                let mut conv_val = 0usize;
                if SendMessageTimeoutW(
                    ime_wnd,
                    WM_IME_CONTROL,
                    WPARAM(IMC_GETCONVERSIONMODE),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG | SMTO_BLOCK,
                    25,
                    Some(&mut conv_val),
                )
                .0 != 0
                {
                    return Some((conv_val & 0x0001) != 0);
                }
                return Some(true);
            }
        }
        None
    }
}

unsafe fn is_usable_tsf_langbar_item(item: &ITfLangBarItem) -> Option<TF_LANGBARITEMINFO> {
    let status = item.GetStatus().unwrap_or(0);
    if (status & (TF_LBI_STATUS_HIDDEN | TF_LBI_STATUS_DISABLED)) != 0 {
        return None;
    }
    let mut info = TF_LANGBARITEMINFO::default();
    if item.GetInfo(&mut info).is_ok()
        && info.clsidService != GUID::zeroed()
        && info.clsidService != GUID_MS_SYSTEM_LANGBAR
        && info.clsidService != GUID_MS_LANGBAR_HELP
    {
        Some(info)
    } else {
        None
    }
}

unsafe fn probe_tsf_service_clsid(
    target_hwnd: HWND,
    target_tid: u32,
    cached_lbm: Option<&ITfLangBarMgr>,
) -> Option<GUID> {
    if target_tid == 0 || (!target_hwnd.0.is_null() && IsHungAppWindow(target_hwnd).as_bool()) {
        return None;
    }
    let owned_lbm;
    let lbm = if let Some(l) = cached_lbm {
        l
    } else {
        owned_lbm =
            CoCreateInstance::<_, ITfLangBarMgr>(&CLSID_TF_LangBarMgr, None, CLSCTX_INPROC_SERVER)
                .ok()?;
        &owned_lbm
    };
    let mut imgr_opt: Option<ITfLangBarItemMgr> = None;
    let mut out_tid = 0u32;
    lbm.GetThreadLangBarItemMgr(target_tid, &mut imgr_opt, &mut out_tid)
        .ok()?;
    let imgr = imgr_opt?;
    if let Ok(item) = imgr.GetItem(&GUID_LBI_INPUTMODE) {
        if let Some(info) = is_usable_tsf_langbar_item(&item) {
            return Some(info.clsidService);
        }
    }
    let enumerator = imgr.EnumItems().ok()?;
    let mut buf: [Option<ITfLangBarItem>; 16] = Default::default();
    let mut fetched = 0u32;
    let mut fallback_clsid: Option<GUID> = None;
    while enumerator.Next(&mut buf, &mut fetched).is_ok() && fetched > 0 {
        for item in buf.iter_mut().take(fetched as usize).filter_map(|x| x.take()) {
            if let Some(info) = is_usable_tsf_langbar_item(&item) {
                if info.guidItem == GUID_LBI_INPUTMODE {
                    return Some(info.clsidService);
                }
                if fallback_clsid.is_none() {
                    fallback_clsid = Some(info.clsidService);
                }
            }
        }
        fetched = 0;
    }
    fallback_clsid
}

pub fn query_ime_status_for(fallback_fg_hwnd: Option<HWND>) -> ImeStatus {
    query_ime_status_inner(fallback_fg_hwnd, None, None, None, false, None)
}

fn query_ime_status_inner(
    fallback_fg_hwnd: Option<HWND>,
    cached_prof_mgr: Option<&ITfInputProcessorProfileMgr>,
    cached_lbm: Option<&ITfLangBarMgr>,
    cached_input_switch: Option<&InputSwitchClient>,
    allow_update_cache: bool,
    prev_status: Option<&ImeStatus>,
) -> ImeStatus {
    unsafe {
        let self_pid = GetCurrentProcessId();
        let mut top_hwnd = GetForegroundWindow();
        let top_is_self = if !top_hwnd.0.is_null() {
            let mut p = 0u32;
            let _ = GetWindowThreadProcessId(top_hwnd, Some(&mut p));
            p == self_pid
        } else {
            true
        };
        if top_is_self {
            if let Some(fb) = fallback_fg_hwnd {
                if !fb.0.is_null() && IsWindow(fb).as_bool() {
                    let mut p = 0u32;
                    let _ = GetWindowThreadProcessId(fb, Some(&mut p));
                    if p != self_pid {
                        top_hwnd = fb;
                    }
                }
            }
        }

        let top_tid = if !top_hwnd.0.is_null() {
            GetWindowThreadProcessId(top_hwnd, None)
        } else {
            0
        };
        let mut focus_hwnd = top_hwnd;
        if top_tid != 0 {
            let mut gti = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if GetGUIThreadInfo(top_tid, &mut gti).is_ok() {
                if !gti.hwndFocus.0.is_null() {
                    focus_hwnd = gti.hwndFocus;
                } else if !gti.hwndActive.0.is_null() {
                    focus_hwnd = gti.hwndActive;
                }
            }
        }
        let focus_tid = if !focus_hwnd.0.is_null() {
            let t = GetWindowThreadProcessId(focus_hwnd, None);
            if t != 0 { t } else { top_tid }
        } else {
            top_tid
        };

        let hkl = GetKeyboardLayout(focus_tid);
        let hkl_lang_id = ((hkl.0 as usize) & 0xFFFF) as u16;
        let hkl_is_imm_ime = ImmIsIME(hkl).as_bool();

        let mut lang_id = hkl_lang_id;
        let mut is_tip_profile = false;
        let mut profile_name = String::new();
        let mut icon_file = String::new();
        let mut icon_index = 0i32;

        let switch_snap = if let Some(sw) = cached_input_switch {
            let s = sw
                .get_current_profile()
                .filter(InputSwitchSnapshot::is_meaningful);
            if let Some(ref snap) = s {
                if allow_update_cache {
                    store_last_input_switch_snapshot(Some(snap.clone()));
                }
            }
            s
        } else if IME_WATCHER_NOTIFY_HWND.load(Ordering::Acquire) == 0 {
            InputSwitchClient::new(false)
                .and_then(|sw| sw.get_current_profile())
                .filter(InputSwitchSnapshot::is_meaningful)
        } else {
            load_last_input_switch_snapshot().filter(InputSwitchSnapshot::is_meaningful)
        };

        let (mut tsf_probe, mut mode_icon, mut mode_text, mut mode_tooltip) =
            (TsfModeProbe::Unavailable, None::<ImeModeIcon>, String::new(), String::new());
        let mut mode_hint_is_native: Option<bool> = None;

        if let Some(ref snap) = switch_snap {
            if snap.lang_id != 0 {
                lang_id = snap.lang_id;
            }
            is_tip_profile = snap.is_ime;
            if snap.is_ime {
                let reg_match = lookup_tip_registry_by_snapshot(lang_id, snap);
                if let Some((reg_desc, reg_icon, reg_idx)) = reg_match {
                    let has_reg_icon = !reg_icon.is_empty();
                    profile_name = if !snap.layout_name.is_empty() {
                        snap.layout_name.clone()
                    } else {
                        reg_desc
                    };
                    icon_file = if has_reg_icon {
                        reg_icon
                    } else {
                        snap.icon_file.clone()
                    };
                    icon_index = if has_reg_icon {
                        reg_idx
                    } else if icon_file.is_empty() {
                        0
                    } else {
                        snap.icon_index
                    };
                } else {
                    profile_name = snap.layout_name.clone();
                    icon_file = snap.icon_file.clone();
                    icon_index = if icon_file.is_empty() {
                        0
                    } else {
                        snap.icon_index
                    };
                }
            } else {
                profile_name = if !snap.layout_name.is_empty() {
                    snap.layout_name.clone()
                } else {
                    fallback_ime_desc(lang_id, false)
                };
                icon_file.clear();
                icon_index = 0;
            }

            if let Some(ms) = cached_input_switch.and_then(|sw| sw.get_current_ime_mode_item()) {
                tsf_probe = if ms.hidden {
                    TsfModeProbe::Absent
                } else if !ms.disabled
                    && (ms.has_icon || !ms.glyph.is_empty() || !ms.tooltip.is_empty())
                {
                    TsfModeProbe::Present
                } else {
                    TsfModeProbe::Unavailable
                };
                if !ms.tooltip.is_empty() {
                    mode_tooltip = ms.tooltip.clone();
                }
                mode_hint_is_native = infer_native_mode_from_input_switch_mode(&ms);
            }
        } else {
            let tsf_clsid = probe_tsf_service_clsid(focus_hwnd, focus_tid, cached_lbm);
            if let Some(svc) = tsf_clsid {
                is_tip_profile = true;
                for prof_str in enum_reg_subkeys(
                    HKEY_LOCAL_MACHINE,
                    &format!(
                        "SOFTWARE\\Microsoft\\CTF\\TIP\\{}\\LanguageProfile\\0x{:08X}",
                        guid_to_braced_str(&svc),
                        lang_id
                    ),
                ) {
                    if let Some(gp) = parse_braced_guid(&prof_str) {
                        if let Some((desc, ifile, iidx)) = read_tip_registry_info(lang_id, &svc, &gp)
                        {
                            if !desc.is_empty() {
                                profile_name = desc;
                            }
                            if !ifile.is_empty() {
                                icon_file = ifile;
                                icon_index = iidx;
                            }
                            break;
                        }
                    }
                }
            }

            if profile_name.is_empty() {
                let owned_prof;
                let prof_mgr = if let Some(m) = cached_prof_mgr {
                    Some(m)
                } else if let Ok(created) = CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
                    &CLSID_TF_InputProcessorProfiles,
                    None,
                    CLSCTX_INPROC_SERVER,
                ) {
                    owned_prof = created;
                    Some(&owned_prof)
                } else {
                    None
                };
                if let Some(mgr) = prof_mgr {
                    let mut active = TF_INPUTPROCESSORPROFILE::default();
                    if mgr.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut active).is_ok()
                        && (hkl_lang_id == 0 || active.langid == hkl_lang_id)
                    {
                        if active.langid != 0 {
                            lang_id = active.langid;
                        }
                        if !is_tip_profile {
                            is_tip_profile = active.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR
                                && active.clsid != GUID::zeroed();
                        }
                        if is_tip_profile {
                            if let Some((desc, ifile, iidx)) =
                                read_tip_registry_info(lang_id, &active.clsid, &active.guidProfile)
                            {
                                if profile_name.is_empty() && !desc.is_empty() {
                                    profile_name = desc;
                                }
                                if icon_file.is_empty() && !ifile.is_empty() {
                                    icon_file = ifile;
                                    icon_index = iidx;
                                }
                            }
                        }
                    }
                }
            }
        }

        let has_mode_button =
            should_show_ime_mode_button(is_tip_profile, hkl_is_imm_ime, lang_id, tsf_probe);

        let lang_short = ime_lang_short_code(lang_id);
        let is_chinese_mode = if has_mode_button {
            foreground_is_chinese_mode(focus_hwnd, top_hwnd)
                .or(mode_hint_is_native)
                .unwrap_or_else(|| {
                    prev_status
                        .filter(|prev| prev.has_mode_button && prev.lang_short == lang_short)
                        .map(|prev| prev.is_chinese_mode)
                        .unwrap_or_else(|| is_cjk_lang_id(lang_id))
                })
        } else {
            false
        };

        if has_mode_button {
            if mode_text.is_empty() && mode_icon.is_none() {
                mode_text = fallback_mode_label(lang_id, is_chinese_mode).to_string();
            }
        } else {
            mode_icon = None;
            mode_text.clear();
            mode_tooltip.clear();
        }

        if profile_name.is_empty() {
            profile_name = fallback_ime_desc(lang_id, is_tip_profile);
        }

        ImeStatus {
            has_mode_button,
            is_chinese_mode,
            mode_text,
            mode_tooltip,
            mode_icon,
            profile_name,
            icon_file,
            icon_index,
            lang_short,
        }
    }
}

pub fn query_ime_status() -> ImeStatus {
    query_ime_status_for(None)
}

const TF_IPP_FLAG_ACTIVE: u32 = 0x0001;
const TF_IPP_FLAG_ENABLED: u32 = 0x0002;
const TF_IPP_FLAG_SUBSTITUTEDBYINPUTPROCESSOR: u32 = 0x0004;
const TF_PROFILETYPE_INPUTPROCESSOR: u32 = 0x0001;
const TF_PROFILETYPE_KEYBOARDLAYOUT: u32 = 0x0002;
const TF_IPPMF_ENABLEPROFILE: u32 = 0x0000_0001;
const TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE: u32 = 0x0000_0004;
const TF_IPPMF_FORSESSION: u32 = 0x2000_0000;
const ILOT_UNINSTALL: u32 = 0x0000_0001;

// Tablet PC Correction / System helper CLSID that should not clutter user IME lists
const GUID_CORRECTION_WIDGET_CLSID: GUID = GUID::from_u128(0x8613E14C_D0C0_4161_AC0F_1DD2563286BC);

#[derive(Hash, PartialEq, Eq)]
struct ImeIdentityKey {
    profile_type: u32,
    lang_id: u16,
    clsid: GUID,
    guid_profile: GUID,
    hkl: isize,
}

fn profile_identity_key(p: &ImeProfileInfo) -> ImeIdentityKey {
    if p.dw_profile_type == TF_PROFILETYPE_INPUTPROCESSOR {
        ImeIdentityKey {
            profile_type: p.dw_profile_type,
            lang_id: p.lang_id,
            clsid: p.clsid,
            guid_profile: p.guid_profile,
            hkl: 0,
        }
    } else {
        ImeIdentityKey {
            profile_type: p.dw_profile_type,
            lang_id: p.lang_id,
            clsid: GUID::zeroed(),
            guid_profile: GUID::zeroed(),
            hkl: p.hkl,
        }
    }
}

fn fallback_ime_desc(lang_id: u16, is_tip: bool) -> String {
    if !is_tip {
        match lang_id & 0x03FF {
            0x04 => "中文(美式键盘)".to_string(),
            0x09 => "English (US Keyboard)".to_string(),
            _ => format!("Keyboard (0x{lang_id:04X})"),
        }
    } else if (lang_id & 0x03FF) == 0x04 {
        "中文输入法".to_string()
    } else {
        format!("Input Method (0x{lang_id:04X})")
    }
}

fn read_hkcu_tip_enable_override(lang_id: u16, clsid: &GUID, profile: &GUID) -> Option<bool> {
    let clsid_s = guid_to_braced_str(clsid);
    let prof_s = guid_to_braced_str(profile);
    let sub = format!(
        "Software\\Microsoft\\CTF\\TIP\\{clsid_s}\\LanguageProfile\\0x{lang_id:08X}\\{prof_s}"
    );
    let sub_w = to_wide(&sub);
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let val_w = to_wide("Enable");
        let mut en: u32 = 0;
        let mut sz = std::mem::size_of::<u32>() as u32;
        let mut ty = REG_DWORD;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut ty),
            Some(&mut en as *mut u32 as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok.then_some(en != 0)
    }
}

pub fn ime_profile_order_key(prof: &ImeProfileInfo) -> String {
    if prof.dw_profile_type == TF_PROFILETYPE_INPUTPROCESSOR && prof.clsid != GUID::zeroed() {
        format!(
            "tip:{:04X}:{}{}",
            prof.lang_id,
            guid_to_braced_str(&prof.clsid),
            guid_to_braced_str(&prof.guid_profile)
        )
    } else {
        let klid = ((prof.hkl as usize) & 0xFFFF_FFFF) as u32;
        let klid = if klid != 0 { klid } else { prof.lang_id as u32 };
        format!("kbd:{:04X}:{:08X}", prof.lang_id, klid)
    }
}

fn read_user_profile_tip_ranks() -> (HashSet<u16>, HashMap<ImeIdentityKey, u32>) {
    let mut langs = HashSet::new();
    let mut ranks = HashMap::new();
    unsafe {
        let cnt = GetKeyboardLayoutList(None);
        if cnt > 0 {
            let mut hkls = vec![HKL::default(); cnt as usize];
            let got = GetKeyboardLayoutList(Some(&mut hkls));
            for hkl in hkls.into_iter().take(got.max(0) as usize) {
                let lid = (hkl.0 as usize & 0xFFFF) as u16;
                if lid != 0 {
                    langs.insert(lid);
                }
            }
        }
        let root_w = to_wide("Control Panel\\International\\User Profile");
        let mut hroot = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(root_w.as_ptr()), 0, KEY_READ, &mut hroot).is_ok() {
            let mut lang_order_map: HashMap<String, u32> = HashMap::new();
            let langs_val_w = to_wide("Languages");
            let mut multi_buf = [0u16; 1024];
            let mut multi_sz = (multi_buf.len() * 2) as u32;
            let mut multi_ty = REG_MULTI_SZ;
            if RegQueryValueExW(
                hroot,
                PCWSTR(langs_val_w.as_ptr()),
                None,
                Some(&mut multi_ty),
                Some(multi_buf.as_mut_ptr() as *mut u8),
                Some(&mut multi_sz),
            )
            .is_ok()
                && multi_ty == REG_MULTI_SZ
            {
                let wchar_len = ((multi_sz as usize) / 2).min(multi_buf.len());
                let mut lidx = 0u32;
                for tag_slice in multi_buf[..wchar_len].split(|&c| c == 0) {
                    if tag_slice.is_empty() {
                        continue;
                    }
                    let tag = String::from_utf16_lossy(tag_slice).trim().to_ascii_lowercase();
                    if !tag.is_empty() {
                        lang_order_map.entry(tag).or_insert_with(|| {
                            let cur = lidx;
                            lidx = lidx.saturating_add(1);
                            cur
                        });
                    }
                }
            }

            let mut idx = 0u32;
            loop {
                let mut name_buf = [0u16; 128];
                let mut name_len = name_buf.len() as u32;
                let r = RegEnumKeyExW(
                    hroot,
                    idx,
                    windows::core::PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    windows::core::PWSTR::null(),
                    None,
                    None,
                );
                if r != windows::Win32::Foundation::ERROR_SUCCESS {
                    break;
                }
                idx += 1;
                let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let lang_idx = lang_order_map
                    .get(&sub_name.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(0xFFFE);
                let sub_w = to_wide(&sub_name);
                let mut hsub = Default::default();
                if RegOpenKeyExW(hroot, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hsub).is_ok() {
                    let mut v_idx = 0u32;
                    loop {
                        let mut v_buf = [0u16; 256];
                        let mut v_len = v_buf.len() as u32;
                        let mut rank_dw: u32 = 0;
                        let mut rsz = std::mem::size_of::<u32>() as u32;
                        let mut rty = REG_DWORD;
                        let vr = RegEnumValueW(
                            hsub,
                            v_idx,
                            windows::core::PWSTR(v_buf.as_mut_ptr()),
                            &mut v_len,
                            None,
                            Some(&mut rty.0),
                            Some(&mut rank_dw as *mut u32 as *mut u8),
                            Some(&mut rsz),
                        );
                        if vr != windows::Win32::Foundation::ERROR_SUCCESS {
                            break;
                        }
                        v_idx += 1;
                        let combined_rank = ((lang_idx.min(0xFFFE)) << 16) | (rank_dw.min(0xFFFF));
                        let vname = String::from_utf16_lossy(&v_buf[..v_len as usize]);
                        if let Some((hex_id, rest)) = vname.split_once(':') {
                            if hex_id.len() == 4 {
                                if let Ok(lid) = u16::from_str_radix(hex_id, 16) {
                                    langs.insert(lid);
                                    if rest.len() >= 76 && rest.starts_with('{') {
                                        if let (Some(c), Some(p)) = (
                                            parse_braced_guid(&rest[..38]),
                                            parse_braced_guid(&rest[38..76]),
                                        ) {
                                            ranks.insert(
                                                ImeIdentityKey {
                                                    profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                                                    lang_id: lid,
                                                    clsid: c,
                                                    guid_profile: p,
                                                    hkl: 0,
                                                },
                                                combined_rank,
                                            );
                                        }
                                    } else if rest.len() == 8 {
                                        if let Ok(klid) = u32::from_str_radix(rest, 16) {
                                            ranks.insert(
                                                ImeIdentityKey {
                                                    profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
                                                    lang_id: lid,
                                                    clsid: GUID::zeroed(),
                                                    guid_profile: GUID::zeroed(),
                                                    hkl: (((klid & 0xFFFF) << 16) | (lid as u32))
                                                        as isize,
                                                },
                                                combined_rank,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let _ = RegCloseKey(hsub);
                }
            }
            let _ = RegCloseKey(hroot);
        }
    }
    (langs, ranks)
}

fn enum_reg_subkeys(root: windows::Win32::System::Registry::HKEY, sub: &str) -> Vec<String> {
    let mut out = Vec::new();
    let sub_w = to_wide(sub);
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return out;
        }
        let mut idx = 0u32;
        loop {
            let mut buf = [0u16; 128];
            let mut len = buf.len() as u32;
            let r = RegEnumKeyExW(
                hkey,
                idx,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if r != windows::Win32::Foundation::ERROR_SUCCESS {
                break;
            }
            idx += 1;
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        let _ = RegCloseKey(hkey);
    }
    out
}

pub fn sort_and_dedup_ime_profiles(
    items: Vec<(ImeProfileInfo, Option<u32>)>,
) -> Vec<ImeProfileInfo> {
    let mut best: HashMap<ImeIdentityKey, (ImeProfileInfo, Option<u32>)> = HashMap::new();
    for (p, rank) in items {
        let k = profile_identity_key(&p);
        match best.get_mut(&k) {
            Some((existing, ex_rank)) => {
                existing.is_active |= p.is_active;
                existing.enabled |= p.enabled;
                existing.is_default |= p.is_default;
                if existing.icon_file.is_empty() && !p.icon_file.is_empty() {
                    existing.icon_file = p.icon_file;
                    existing.icon_index = p.icon_index;
                }
                if existing.hkl == 0 && p.hkl != 0 {
                    existing.hkl = p.hkl;
                }
                if ex_rank.is_none() {
                    *ex_rank = rank;
                }
            }
            None => {
                best.insert(k, (p, rank));
            }
        }
    }
    let mut list: Vec<(ImeProfileInfo, Option<u32>)> = best.into_values().collect();
    list.sort_by(|(a, ra), (b, rb)| {
        b.enabled
            .cmp(&a.enabled)
            .then_with(|| ra.unwrap_or(u32::MAX).cmp(&rb.unwrap_or(u32::MAX)))
            .then_with(|| a.lang_id.cmp(&b.lang_id))
            .then_with(|| a.description.to_lowercase().cmp(&b.description.to_lowercase()))
            .then_with(|| ime_profile_order_key(a).cmp(&ime_profile_order_key(b)))
    });
    list.into_iter().map(|(p, _)| p).collect()
}

pub fn apply_custom_ime_order(profiles: &mut [ImeProfileInfo], custom_order: &[String]) {
    if custom_order.is_empty() || profiles.len() <= 1 {
        return;
    }
    let pos_map: HashMap<&str, usize> = custom_order
        .iter()
        .enumerate()
        .map(|(idx, key)| (key.as_str(), idx))
        .collect();
    profiles.sort_by(|a, b| {
        let ka = ime_profile_order_key(a);
        let kb = ime_profile_order_key(b);
        let pa = pos_map.get(ka.as_str()).copied().unwrap_or(usize::MAX);
        let pb = pos_map.get(kb.as_str()).copied().unwrap_or(usize::MAX);
        b.enabled.cmp(&a.enabled).then_with(|| pa.cmp(&pb))
    });
}

pub fn reorder_ime_profile_in_order(
    profiles: &[ImeProfileInfo],
    current_order: &[String],
    from_idx: usize,
    to_idx: usize,
) -> Option<Vec<String>> {
    let enabled_cnt = profiles.iter().filter(|p| p.enabled).count();
    if enabled_cnt < 2
        || from_idx >= enabled_cnt
        || to_idx >= enabled_cnt
        || from_idx == to_idx
        || !profiles.get(from_idx)?.enabled
    {
        return None;
    }
    let mut keys: Vec<String> = profiles[..enabled_cnt]
        .iter()
        .map(ime_profile_order_key)
        .collect();
    let moved = keys.remove(from_idx);
    keys.insert(to_idx, moved);
    for saved in current_order {
        if !keys.contains(saved) {
            keys.push(saved.clone());
        }
    }
    Some(keys)
}

pub fn move_ime_profile_in_order(
    profiles: &[ImeProfileInfo],
    current_order: &[String],
    target_idx: usize,
    delta: isize,
) -> Option<Vec<String>> {
    let enabled_cnt = profiles.iter().filter(|p| p.enabled).count();
    let next_idx = target_idx as isize + delta;
    if next_idx < 0 || next_idx >= enabled_cnt as isize {
        return None;
    }
    reorder_ime_profile_in_order(profiles, current_order, target_idx, next_idx as usize)
}

pub fn should_include_ime_profile(
    lang_id: u16,
    enabled: bool,
    allowed_langs: &HashSet<u16>,
) -> bool {
    if lang_id == 0 {
        return false;
    }
    if enabled {
        return true;
    }
    allowed_langs.contains(&lang_id)
}

pub fn enumerate_all_installed_ime_profiles() -> Vec<ImeProfileInfo> {
    let (user_langs, ranks) = read_user_profile_tip_ranks();
    let mut collected: Vec<(ImeProfileInfo, Option<u32>)> = Vec::new();

    unsafe {
        if let Ok(mgr) = CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
            &CLSID_TF_InputProcessorProfiles,
            None,
            CLSCTX_INPROC_SERVER,
        ) {
            let mut active = TF_INPUTPROCESSORPROFILE::default();
            let has_active = mgr.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut active).is_ok();
            let mut allowed_langs = user_langs.clone();
            if has_active && active.langid != 0 {
                allowed_langs.insert(active.langid);
            }
            if allowed_langs.is_empty() {
                allowed_langs.insert(0x0804);
                allowed_langs.insert(0x0409);
            }

            if let Ok(enumerator) = mgr.EnumProfiles(0) {
                let mut buf = [TF_INPUTPROCESSORPROFILE::default(); 32];
                let mut fetched = 0u32;
                while enumerator.Next(&mut buf, &mut fetched).is_ok() && fetched > 0 {
                    for prof in &buf[..fetched as usize] {
                        if prof.catid != GUID_TFCAT_TIP_KEYBOARD && prof.catid != GUID::zeroed() {
                            continue;
                        }
                        if prof.clsid == GUID_CORRECTION_WIDGET_CLSID {
                            continue;
                        }
                        let is_active = has_active
                            && prof.langid == active.langid
                            && prof.clsid == active.clsid
                            && prof.guidProfile == active.guidProfile;
                        let key = ImeIdentityKey {
                            profile_type: prof.dwProfileType,
                            lang_id: prof.langid,
                            clsid: if prof.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR {
                                prof.clsid
                            } else {
                                GUID::zeroed()
                            },
                            guid_profile: if prof.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR {
                                prof.guidProfile
                            } else {
                                GUID::zeroed()
                            },
                            hkl: if prof.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR {
                                0
                            } else {
                                prof.hkl.0 as isize
                            },
                        };
                        let rank = ranks.get(&key).copied();
                        let enabled = is_active
                            || rank.is_some()
                            || (prof.dwFlags & (TF_IPP_FLAG_ENABLED | TF_IPP_FLAG_ACTIVE)) != 0;
                        if !should_include_ime_profile(prof.langid, enabled, &allowed_langs) {
                            continue;
                        }
                        if !enabled
                            && (prof.dwFlags & TF_IPP_FLAG_SUBSTITUTEDBYINPUTPROCESSOR) != 0
                        {
                            continue;
                        }
                        let reg = if prof.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR {
                            read_tip_registry_info(prof.langid, &prof.clsid, &prof.guidProfile)
                        } else {
                            None
                        };
                        let desc = reg
                            .as_ref()
                            .map(|r| r.0.clone())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| {
                                fallback_ime_desc(
                                    prof.langid,
                                    prof.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR,
                                )
                            });
                        let (icon_file, icon_index) = reg
                            .map(|r| (r.1, r.2))
                            .unwrap_or_else(|| (String::new(), 0));
                        collected.push((
                            ImeProfileInfo {
                                description: desc,
                                icon_file,
                                icon_index,
                                dw_profile_type: prof.dwProfileType,
                                lang_id: prof.langid,
                                clsid: prof.clsid,
                                guid_profile: prof.guidProfile,
                                hkl: prof.hkl.0 as isize,
                                is_active,
                                enabled,
                                is_default: false,
                            },
                            rank,
                        ));
                    }
                    fetched = 0;
                }
            }

            // Also merge User Profile active TIP & keyboard layout entries & HKLM installed TIPs so 3rd-party IMEs
            // (e.g. Qingjian / Doubao / Metasequoia / MS Pinyin / Wubi) are never missed even if EnumProfiles omits them.
            for (k, &rank) in &ranks {
                if k.profile_type == TF_PROFILETYPE_INPUTPROCESSOR {
                    let is_active = has_active
                        && k.lang_id == active.langid
                        && k.clsid == active.clsid
                        && k.guid_profile == active.guidProfile;
                    let reg = read_tip_registry_info(k.lang_id, &k.clsid, &k.guid_profile);
                    let desc = reg
                        .as_ref()
                        .map(|r| r.0.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| fallback_ime_desc(k.lang_id, true));
                    let (icon_file, icon_index) = reg
                        .map(|r| (r.1, r.2))
                        .unwrap_or_else(|| (String::new(), 0));
                    collected.push((
                        ImeProfileInfo {
                            description: desc,
                            icon_file,
                            icon_index,
                            dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                            lang_id: k.lang_id,
                            clsid: k.clsid,
                            guid_profile: k.guid_profile,
                            hkl: 0,
                            is_active,
                            enabled: true,
                            is_default: false,
                        },
                        Some(rank),
                    ));
                } else if k.profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT && k.lang_id != 0 {
                    let is_active = has_active
                        && active.dwProfileType == TF_PROFILETYPE_KEYBOARDLAYOUT
                        && active.langid == k.lang_id
                        && (active.hkl.0 as isize) == k.hkl;
                    collected.push((
                        ImeProfileInfo {
                            description: fallback_ime_desc(k.lang_id, false),
                            icon_file: String::new(),
                            icon_index: 0,
                            dw_profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
                            lang_id: k.lang_id,
                            clsid: GUID::zeroed(),
                            guid_profile: GUID::zeroed(),
                            hkl: k.hkl,
                            is_active,
                            enabled: true,
                            is_default: false,
                        },
                        Some(rank),
                    ));
                }
            }

            let target_langs: Vec<u16> = allowed_langs.into_iter().filter(|&lid| lid != 0).collect();
            for clsid_str in enum_reg_subkeys(HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\CTF\\TIP") {
                let Some(clsid) = parse_braced_guid(&clsid_str) else {
                    continue;
                };
                if clsid == GUID_CORRECTION_WIDGET_CLSID {
                    continue;
                }
                for &lid in &target_langs {
                    let lp_path = format!(
                        "SOFTWARE\\Microsoft\\CTF\\TIP\\{clsid_str}\\LanguageProfile\\0x{lid:08X}"
                    );
                    for prof_str in enum_reg_subkeys(HKEY_LOCAL_MACHINE, &lp_path) {
                        let Some(guid_profile) = parse_braced_guid(&prof_str) else {
                            continue;
                        };
                        let Some((desc, icon_file, icon_index)) =
                            read_tip_registry_info(lid, &clsid, &guid_profile)
                        else {
                            continue;
                        };
                        if desc.trim().is_empty() {
                            continue;
                        }
                        let key = ImeIdentityKey {
                            profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                            lang_id: lid,
                            clsid,
                            guid_profile,
                            hkl: 0,
                        };
                        let rank = ranks.get(&key).copied();
                        let is_active = has_active
                            && lid == active.langid
                            && clsid == active.clsid
                            && guid_profile == active.guidProfile;
                        let cu_en = read_hkcu_tip_enable_override(lid, &clsid, &guid_profile);
                        let enabled = is_active || rank.is_some() || cu_en == Some(true);
                        collected.push((
                            ImeProfileInfo {
                                description: desc,
                                icon_file,
                                icon_index,
                                dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                                lang_id: lid,
                                clsid,
                                guid_profile,
                                hkl: 0,
                                is_active,
                                enabled,
                                is_default: false,
                            },
                            rank,
                        ));
                    }
                }
            }
        }
    }

    // Keep standard English (US Keyboard) visible as a disabled item after disabling so the user can
    // re-enable it from Settings without pulling unrelated 0x0409 layouts (Dvorak/Colemak) into the list.
    let has_en_us = collected.iter().any(|(p, _)| {
        p.dw_profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT
            && p.lang_id == 0x0409
            && ((p.hkl as usize) & 0xFFFF_FFFF) == 0x0409_0409
    });
    if !has_en_us {
        collected.push((
            ImeProfileInfo {
                description: fallback_ime_desc(0x0409, false),
                icon_file: String::new(),
                icon_index: 0,
                dw_profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
                lang_id: 0x0409,
                clsid: GUID::zeroed(),
                guid_profile: GUID::zeroed(),
                hkl: 0x0409_0409,
                is_active: false,
                enabled: false,
                is_default: false,
            },
            None,
        ));
    }

    let mut sorted = sort_and_dedup_ime_profiles(collected);
    let snap_opt = load_last_input_switch_snapshot()
        .filter(InputSwitchSnapshot::is_meaningful)
        .or_else(|| {
            if IME_WATCHER_NOTIFY_HWND.load(Ordering::Acquire) == 0 {
                InputSwitchClient::new(false)
                    .and_then(|sw| sw.get_current_profile())
                    .filter(InputSwitchSnapshot::is_meaningful)
            } else {
                None
            }
        });
    if let Some(snap) = snap_opt {
        apply_input_switch_active_profile(&mut sorted, &snap);
    }
    if let Some(default_tip) = get_default_ime_override() {
        for p in &mut sorted {
            p.is_default = tip_profile_matches_override(p, &default_tip);
        }
    }
    sorted
}

pub fn enumerate_all_installed_ime_profiles_ordered(custom_order: &[String]) -> Vec<ImeProfileInfo> {
    let mut list = enumerate_all_installed_ime_profiles();
    apply_custom_ime_order(&mut list, custom_order);
    list
}

pub fn enumerate_enabled_ime_profiles_ordered(custom_order: &[String]) -> Vec<ImeProfileInfo> {
    enumerate_all_installed_ime_profiles_ordered(custom_order)
        .into_iter()
        .filter(|p| p.enabled)
        .collect()
}

pub fn is_ime_hidden_in_win_space(prof: &ImeProfileInfo, hidden_keys: &[String]) -> bool {
    if hidden_keys.is_empty() {
        return false;
    }
    let key = ime_profile_order_key(prof);
    hidden_keys.iter().any(|k| k.trim().eq_ignore_ascii_case(&key))
}

pub fn set_ime_hidden_in_win_space(
    hidden_keys: &mut Vec<String>,
    prof: &ImeProfileInfo,
    hidden: bool,
) -> bool {
    let key = ime_profile_order_key(prof);
    let had = hidden_keys.iter().any(|k| k.trim().eq_ignore_ascii_case(&key));
    if hidden {
        if had {
            return false;
        }
        hidden_keys.push(key);
        true
    } else if had {
        hidden_keys.retain(|k| !k.trim().eq_ignore_ascii_case(&key));
        true
    } else {
        false
    }
}

pub fn filter_win_space_ime_profiles(
    enabled_profiles: Vec<ImeProfileInfo>,
    hidden_keys: &[String],
) -> Vec<ImeProfileInfo> {
    if hidden_keys.is_empty() || enabled_profiles.len() <= 1 {
        return enabled_profiles;
    }
    let filtered: Vec<ImeProfileInfo> = enabled_profiles
        .iter()
        .filter(|p| !is_ime_hidden_in_win_space(p, hidden_keys))
        .cloned()
        .collect();
    if filtered.is_empty() {
        enabled_profiles
    } else {
        filtered
    }
}

pub fn enumerate_win_space_ime_profiles_ordered(
    custom_order: &[String],
    hidden_keys: &[String],
) -> Vec<ImeProfileInfo> {
    filter_win_space_ime_profiles(enumerate_enabled_ime_profiles_ordered(custom_order), hidden_keys)
}

pub fn enumerate_enabled_ime_profiles() -> Vec<ImeProfileInfo> {
    enumerate_all_installed_ime_profiles()
        .into_iter()
        .filter(|p| p.enabled)
        .collect()
}

pub fn enumerate_ime_profiles() -> Vec<ImeProfileInfo> {
    enumerate_enabled_ime_profiles()
}

pub fn enumerate_ime_profiles_filtered(include_disabled: bool) -> Vec<ImeProfileInfo> {
    if include_disabled {
        enumerate_all_installed_ime_profiles()
    } else {
        enumerate_enabled_ime_profiles()
    }
}

pub fn enumerate_ime_profiles_filtered_ordered(
    include_disabled: bool,
    custom_order: &[String],
) -> Vec<ImeProfileInfo> {
    if include_disabled {
        enumerate_all_installed_ime_profiles_ordered(custom_order)
    } else {
        enumerate_enabled_ime_profiles_ordered(custom_order)
    }
}

pub fn set_ime_profile_enabled(prof: &ImeProfileInfo, enable: bool) -> bool {
    if prof.lang_id == 0 {
        return false;
    }
    let mut remaining: Vec<ImeProfileInfo> = Vec::new();
    if !enable {
        let cur_enabled = enumerate_enabled_ime_profiles();
        let target_k = profile_identity_key(prof);
        remaining = cur_enabled
            .iter()
            .filter(|p| profile_identity_key(p) != target_k)
            .cloned()
            .collect();
        if remaining.is_empty() {
            return false;
        }
        let target_active = prof.is_active
            || cur_enabled
                .iter()
                .any(|p| p.is_active && profile_identity_key(p) == target_k);
        if target_active {
            let _ = activate_ime_profile(&remaining[0]);
        }
    }

    let ilot_ok = format_tip_profile_string(prof)
        .map(|s| call_install_layout_or_tip(&s, if enable { 0 } else { ILOT_UNINSTALL }))
        .unwrap_or(false);

    let mut com_ok = false;
    if prof.dw_profile_type == TF_PROFILETYPE_INPUTPROCESSOR && prof.clsid != GUID::zeroed() {
        unsafe {
            if let Ok(mgr) = CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
                &CLSID_TF_InputProcessorProfiles,
                None,
                CLSCTX_INPROC_SERVER,
            ) {
                if let Ok(profiles) = mgr.cast::<ITfInputProcessorProfiles>() {
                    com_ok = profiles
                        .EnableLanguageProfile(
                            &prof.clsid,
                            prof.lang_id,
                            &prof.guid_profile,
                            BOOL::from(enable),
                        )
                        .is_ok();
                }
            }
        }
    }

    let mut kbd_ok = false;
    if prof.dw_profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT {
        if enable {
            if !ilot_ok {
                let klid_w = to_wide(&hkl_to_klid(prof.hkl, prof.lang_id));
                unsafe {
                    kbd_ok = LoadKeyboardLayoutW(
                        PCWSTR(klid_w.as_ptr()),
                        ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0),
                    )
                    .is_ok();
                }
            }
        } else {
            let other_uses_same_lang = remaining.iter().any(|p| p.lang_id == prof.lang_id);
            if !other_uses_same_lang && prof.hkl != 0 {
                unsafe {
                    let target_hkl = HKL(prof.hkl as *mut _);
                    let loaded_cnt = GetKeyboardLayoutList(None);
                    let mut still_loaded = !ilot_ok;
                    if !still_loaded && loaded_cnt > 0 {
                        let mut hkls = vec![HKL::default(); loaded_cnt as usize];
                        let n = GetKeyboardLayoutList(Some(&mut hkls)) as usize;
                        still_loaded = hkls[..n].iter().any(|h| h.0 == target_hkl.0);
                    }
                    if still_loaded {
                        let unloaded = UnloadKeyboardLayout(target_hkl).is_ok();
                        if !ilot_ok {
                            kbd_ok = unloaded;
                        }
                    }
                }
            }
        }
    }

    let ok = ilot_ok || com_ok || kbd_ok;
    if ok && !enable {
        if let Some(ov) = get_default_ime_override() {
            if tip_profile_matches_override(prof, &ov) {
                let _ = clear_default_ime_override();
            }
        }
    }
    ok
}

pub fn restore_external_foreground_for_ime_switch(target_fg: Option<HWND>) -> bool {
    let Some(target) = target_fg else {
        return false;
    };
    if target.0.is_null() {
        return false;
    }
    unsafe {
        if !IsWindow(target).as_bool() || !IsWindowVisible(target).as_bool() {
            return false;
        }
        let self_pid = GetCurrentProcessId();
        let mut target_pid = 0u32;
        let _ = GetWindowThreadProcessId(target, Some(&mut target_pid));
        if target_pid == self_pid {
            return false;
        }
        let cur = GetForegroundWindow();
        let allow_restore = if cur.0.is_null() {
            true
        } else {
            let mut cur_pid = 0u32;
            let _ = GetWindowThreadProcessId(cur, Some(&mut cur_pid));
            if cur_pid != self_pid {
                false
            } else {
                let mut cls = [0u16; 96];
                let clen = GetClassNameW(cur, &mut cls).max(0) as usize;
                let cname = String::from_utf16_lossy(&cls[..clen]);
                !matches!(
                    cname.as_str(),
                    "BattenSearchEditHost"
                        | "BattenStartMenu"
                        | "BattenLauncher"
                        | "FluentBarSettingsV3"
                )
            }
        };
        if !allow_restore {
            return false;
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = SetForegroundWindow(target);
        true
    }
}

fn drain_sta_messages(is_stopped: &impl Fn() -> bool) {
    unsafe {
        let mut msg = MSG::default();
        while !is_stopped()
            && PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool()
        {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn pump_sta_messages_for(duration: Duration, is_stopped: impl Fn() -> bool) {
    let deadline = Instant::now() + duration;
    unsafe {
        loop {
            drain_sta_messages(&is_stopped);
            if is_stopped() {
                break;
            }
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let wait_ms = deadline
                .saturating_duration_since(now)
                .as_millis()
                .min(20) as u32;
            let _ = MsgWaitForMultipleObjectsEx(
                None,
                wait_ms.max(1),
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
    }
}

fn activate_ime_profile_via_tsf(
    cached_prof_mgr: Option<&ITfInputProcessorProfileMgr>,
    prof: &ImeProfileInfo,
) -> bool {
    unsafe {
        let owned_prof;
        let mgr = if let Some(m) = cached_prof_mgr {
            Some(m)
        } else if let Ok(created) = CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
            &CLSID_TF_InputProcessorProfiles,
            None,
            CLSCTX_INPROC_SERVER,
        ) {
            owned_prof = created;
            Some(&owned_prof)
        } else {
            None
        };
        if let Some(mgr) = mgr {
            if prof.lang_id != 0 {
                if let Ok(profiles) = mgr.cast::<ITfInputProcessorProfiles>() {
                    if profiles.GetCurrentLanguage().ok() != Some(prof.lang_id) {
                        let _ = profiles.ChangeCurrentLanguage(prof.lang_id);
                    }
                }
            }
            let base_flags = TF_IPPMF_FORSESSION
                | if !prof.enabled {
                    TF_IPPMF_ENABLEPROFILE
                } else {
                    0
                };
            let ok = mgr
                .ActivateProfile(
                    prof.dw_profile_type,
                    prof.lang_id,
                    &prof.clsid,
                    &prof.guid_profile,
                    HKL(prof.hkl as *mut _),
                    base_flags,
                )
                .is_ok()
                || mgr
                    .ActivateProfile(
                        prof.dw_profile_type,
                        prof.lang_id,
                        &prof.clsid,
                        &prof.guid_profile,
                        HKL(prof.hkl as *mut _),
                        base_flags | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE,
                    )
                    .is_ok();
            if ok {
                if prof.dw_profile_type == TF_PROFILETYPE_KEYBOARDLAYOUT && prof.hkl != 0 {
                    let fg = GetForegroundWindow();
                    if !fg.0.is_null() {
                        let _ = PostMessageW(
                            fg,
                            WM_INPUTLANGCHANGEREQUEST,
                            WPARAM(0),
                            LPARAM(prof.hkl),
                        );
                    }
                }
                return true;
            }
        }
    }
    false
}

fn activate_ime_profile_with_client(
    input_switch: Option<&InputSwitchClient>,
    prof_mgr: Option<&ITfInputProcessorProfileMgr>,
    prof: &ImeProfileInfo,
) -> bool {
    if let (Some(sw), Some(tip)) = (input_switch, format_tip_profile_string(prof)) {
        if sw.activate_input_profile(&tip) {
            return true;
        }
    }
    activate_ime_profile_via_tsf(prof_mgr, prof)
}

pub fn request_ime_activate_async(prof: ImeProfileInfo, restore_fg: Option<HWND>) {
    if IME_WATCHER_NOTIFY_HWND.load(Ordering::Acquire) == 0 {
        let _ = activate_ime_profile_by_ref(&prof);
        return;
    }
    if let Ok(mut guard) = IME_PENDING_ACTIVATE.lock() {
        if let Some(prev) = guard.take() {
            if let Some(done) = prev.done {
                let (mtx, cv) = &*done;
                if let Ok(mut res) = mtx.lock() {
                    *res = Some(false);
                    cv.notify_all();
                }
            }
        }
        *guard = Some(PendingImeActivate {
            prof,
            restore_fg: restore_fg.map(|h| h.0 as isize).unwrap_or(0),
            done: None,
        });
    }
    signal_ime_wake_event();
}

pub fn activate_ime_profile(prof: &ImeProfileInfo) -> bool {
    let watcher_active = IME_WATCHER_NOTIFY_HWND.load(Ordering::Acquire) != 0;
    let on_watcher = unsafe { GetCurrentThreadId() } == IME_WATCHER_TID.load(Ordering::Acquire);
    if watcher_active && !on_watcher {
        let pair = Arc::new((Mutex::new(None::<bool>), Condvar::new()));
        if let Ok(mut guard) = IME_PENDING_ACTIVATE.lock() {
            if let Some(prev) = guard.take() {
                if let Some(done) = prev.done {
                    let (mtx, cv) = &*done;
                    if let Ok(mut res) = mtx.lock() {
                        *res = Some(false);
                        cv.notify_all();
                    }
                }
            }
            *guard = Some(PendingImeActivate {
                prof: prof.clone(),
                restore_fg: 0,
                done: Some(Arc::clone(&pair)),
            });
        }
        signal_ime_wake_event();
        let (mtx, cv) = &*pair;
        if let Ok(guard) = mtx.lock() {
            if let Ok((res, _)) =
                cv.wait_timeout_while(guard, Duration::from_millis(400), |r| r.is_none())
            {
                if let Some(ok) = *res {
                    if !ok {
                        cycle_input_method_win_space();
                    }
                    return ok;
                }
            }
        }
        return false;
    }

    let sw = InputSwitchClient::new(false);
    let ok = activate_ime_profile_with_client(sw.as_ref(), None, prof);
    if sw.is_some() {
        pump_sta_messages_for(Duration::from_millis(20), || false);
        if let Some(snap) = sw
            .as_ref()
            .and_then(|c| c.get_current_profile())
            .filter(InputSwitchSnapshot::is_meaningful)
        {
            store_last_input_switch_snapshot(Some(snap));
        }
    }
    if !ok {
        cycle_input_method_win_space();
    }
    ok
}

#[allow(dead_code)]
pub fn toggle_chinese_english_mode() {
    toggle_chinese_english_mode_for(None);
}

pub(crate) fn compute_toggled_ime_conversion_mode(open: bool, conv: usize) -> (bool, usize) {
    let currently_zh = open && (conv & 0x0001) != 0;
    let want_zh = !currently_zh;
    let need_open = want_zh && !open;
    let next_conv = if want_zh { conv | 0x0001 } else { conv & !0x0001 };
    (need_open, next_conv)
}

unsafe fn send_shift_tap_fallback() {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_SHIFT,
                    wScan: 0,
                    dwFlags: KEYBD_EVENT_FLAGS(0),
                    time: 0,
                    dwExtraInfo: crate::native::BATTEN_INJECT_EXTRA_INFO,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_SHIFT,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: crate::native::BATTEN_INJECT_EXTRA_INFO,
                },
            },
        },
    ];
    SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
}

fn try_toggle_ime_via_imm_control(
    fallback_fg_hwnd: Option<HWND>, is_stopped: impl Fn() -> bool,
) -> bool {
    unsafe {
        let self_pid = GetCurrentProcessId();
        let mut top_hwnd = GetForegroundWindow();
        let top_is_self = if !top_hwnd.0.is_null() {
            let mut p = 0u32;
            let _ = GetWindowThreadProcessId(top_hwnd, Some(&mut p));
            p == self_pid
        } else {
            true
        };
        if top_is_self {
            if let Some(fb) = fallback_fg_hwnd {
                if !fb.0.is_null() && IsWindow(fb).as_bool() {
                    let mut p = 0u32;
                    let _ = GetWindowThreadProcessId(fb, Some(&mut p));
                    if p != self_pid {
                        top_hwnd = fb;
                        if IsWindowVisible(top_hwnd).as_bool() {
                            let _ = SetForegroundWindow(top_hwnd);
                        }
                    }
                }
            }
        }

        let top_tid = if !top_hwnd.0.is_null() {
            GetWindowThreadProcessId(top_hwnd, None)
        } else {
            0
        };
        let mut focus_hwnd = top_hwnd;
        if top_tid != 0 {
            let mut gti = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if GetGUIThreadInfo(top_tid, &mut gti).is_ok() {
                if !gti.hwndFocus.0.is_null() {
                    focus_hwnd = gti.hwndFocus;
                } else if !gti.hwndActive.0.is_null() {
                    focus_hwnd = gti.hwndActive;
                }
            }
        }

        let mut ime_wnd = if !focus_hwnd.0.is_null() {
            ImmGetDefaultIMEWnd(focus_hwnd)
        } else {
            HWND::default()
        };
        if ime_wnd.0.is_null() && !top_hwnd.0.is_null() && top_hwnd != focus_hwnd {
            ime_wnd = ImmGetDefaultIMEWnd(top_hwnd);
        }
        if ime_wnd.0.is_null() || IsHungAppWindow(ime_wnd).as_bool() {
            return false;
        }

        let mut open_val = 0usize;
        let got_open = SendMessageTimeoutW(
            ime_wnd,
            WM_IME_CONTROL,
            WPARAM(IMC_GETOPENSTATUS),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            35,
            Some(&mut open_val),
        )
        .0 != 0;
        if !got_open {
            return false;
        }
        let mut conv_val = 0usize;
        let _ = SendMessageTimeoutW(
            ime_wnd,
            WM_IME_CONTROL,
            WPARAM(IMC_GETCONVERSIONMODE),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            35,
            Some(&mut conv_val),
        );
        let currently_zh = open_val != 0 && (conv_val & 0x0001) != 0;
        let (need_open, next_conv) = compute_toggled_ime_conversion_mode(open_val != 0, conv_val);
        let mut ignored = 0usize;
        let mut ok_open = true;
        if is_stopped() {
            return false;
        }
        if need_open {
            ok_open = SendMessageTimeoutW(
                ime_wnd,
                WM_IME_CONTROL,
                WPARAM(IMC_SETOPENSTATUS),
                LPARAM(1),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                50,
                Some(&mut ignored),
            )
            .0 != 0;
        }
        if is_stopped() {
            return false;
        }
        let ok_conv = SendMessageTimeoutW(
            ime_wnd,
            WM_IME_CONTROL,
            WPARAM(IMC_SETCONVERSIONMODE),
            LPARAM(next_conv as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            50,
            Some(&mut ignored),
        )
        .0 != 0;
        if is_stopped() || (!ok_open && !ok_conv) {
            return false;
        }

        let mut open_after = 0usize;
        let mut conv_after = 0usize;
        let got_after_open = SendMessageTimeoutW(
            ime_wnd,
            WM_IME_CONTROL,
            WPARAM(IMC_GETOPENSTATUS),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            25,
            Some(&mut open_after),
        )
        .0 != 0;
        let got_after_conv = SendMessageTimeoutW(
            ime_wnd,
            WM_IME_CONTROL,
            WPARAM(IMC_GETCONVERSIONMODE),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            25,
            Some(&mut conv_after),
        )
        .0 != 0;
        if got_after_open && got_after_conv {
            let after_zh = open_after != 0 && (conv_after & 0x0001) != 0;
            return after_zh != currently_zh;
        }
        false
    }
}

pub fn toggle_chinese_english_mode_for(fallback_fg_hwnd: Option<HWND>) {
    if try_toggle_ime_via_imm_control(fallback_fg_hwnd, || false) {
        return;
    }
    // Fallback tap Shift (most Chinese TSF IMEs toggle Zh/En on Shift tap)
    unsafe {
        send_shift_tap_fallback();
    }
}

pub fn cycle_input_method_win_space() {
    unsafe {
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_LWIN,
                        wScan: 0,
                        dwFlags: KEYBD_EVENT_FLAGS(0),
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_SPACE,
                        wScan: 0,
                        dwFlags: KEYBD_EVENT_FLAGS(0),
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_SPACE,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_LWIN,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub struct ImeIconCache {
    map: HashMap<(String, i32), Option<ID2D1Bitmap>>,
    mode_bmp: Option<(u64, bool, Option<ID2D1Bitmap>)>,
}

impl ImeIconCache {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
            mode_bmp: None,
        }
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.mode_bmp = None;
    }

    pub fn get(&mut self, dc: &ID2D1DeviceContext, file: &str, index: i32) -> Option<ID2D1Bitmap> {
        if file.is_empty() {
            return None;
        }
        let key = (file.to_string(), index);
        if let Some(hit) = self.map.get(&key) {
            return hit.clone();
        }
        let bmp = load_ime_icon_bitmap(dc, file, index);
        self.map.insert(key, bmp.clone());
        bmp
    }

    pub fn get_mode_icon(
        &mut self,
        dc: &ID2D1DeviceContext,
        icon: &ImeModeIcon,
        dark_mode: bool,
    ) -> Option<ID2D1Bitmap> {
        if let Some((cached_hash, cached_dark, cached_bmp)) = &self.mode_bmp {
            if *cached_hash == icon.hash && *cached_dark == dark_mode {
                return cached_bmp.clone();
            }
        }
        let bmp = if icon.text_color_icon {
            let mut tinted = icon.bgra.clone();
            let (tr, tg, tb) = if dark_mode { (242u8, 242u8, 242u8) } else { (28u8, 28u8, 28u8) };
            for px in tinted.chunks_exact_mut(4) {
                let a = px[3];
                if a == 0 {
                    continue;
                }
                let af = a as f32 / 255.0;
                px[0] = ((tb as f32) * af).round().clamp(0.0, a as f32) as u8;
                px[1] = ((tg as f32) * af).round().clamp(0.0, a as f32) as u8;
                px[2] = ((tr as f32) * af).round().clamp(0.0, a as f32) as u8;
            }
            bgra_to_d2d_bitmap(dc, icon.w, icon.h, &tinted, None)
        } else {
            bgra_to_d2d_bitmap(dc, icon.w, icon.h, &icon.bgra, Some(dark_mode))
        };
        self.mode_bmp = Some((icon.hash, dark_mode, bmp.clone()));
        bmp
    }
}

pub fn load_ime_icon_bitmap(dc: &ID2D1DeviceContext, icon_file: &str, icon_index: i32) -> Option<ID2D1Bitmap> {
    if icon_file.is_empty() {
        return None;
    }
    let expanded = expand_env_vars_in_path(icon_file);
    if expanded.is_empty() {
        return None;
    }
    let wide = to_wide(&expanded);
    unsafe {
        let mut h_large = HICON::default();
        let mut h_small = HICON::default();
        let count = ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            icon_index,
            Some(&mut h_large),
            Some(&mut h_small),
            1,
        );
        if count > 0 {
            let chosen = if !h_large.0.is_null() { h_large } else { h_small };
            let res = hicon_to_d2d_bitmap(dc, chosen, false);
            if !h_large.0.is_null() {
                let _ = DestroyIcon(h_large);
            }
            if !h_small.0.is_null() {
                let _ = DestroyIcon(h_small);
            }
            if res.is_some() {
                return res;
            }
        }
    }
    extract_d2d_icon(dc, &expanded, 0)
}

#[derive(Debug, Clone)]
pub struct TsfMenuItem {
    pub uid: u32,
    pub label: String,
    pub checked: bool,
    pub grayed: bool,
    pub separator: bool,
}

#[derive(Clone)]
pub enum TsfLangBarButton {
    Button(ITfLangBarItemButton),
    BitmapButton(ITfLangBarItemBitmapButton),
}

impl std::fmt::Debug for TsfLangBarButton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Button(_) => write!(f, "TsfLangBarButton::Button"),
            Self::BitmapButton(_) => write!(f, "TsfLangBarButton::BitmapButton"),
        }
    }
}

impl TsfLangBarButton {
    pub fn on_menu_select(&self, uid: u32) -> bool {
        unsafe {
            match self {
                Self::Button(b) => b.OnMenuSelect(uid).is_ok(),
                Self::BitmapButton(b) => b.OnMenuSelect(uid).is_ok(),
            }
        }
    }

    pub fn on_click_hr(&self, right: bool, pt: POINT, rc: &RECT) -> HRESULT {
        let flag = if right { TF_LBI_CLK_RIGHT } else { TF_LBI_CLK_LEFT };
        unsafe {
            match self {
                Self::Button(b) => (Interface::vtable(b).OnClick)(Interface::as_raw(b), flag, pt, rc),
                Self::BitmapButton(b) => {
                    (Interface::vtable(b).OnClick)(Interface::as_raw(b), flag, pt, rc)
                }
            }
        }
    }

    pub fn on_click(&self, right: bool, pt: POINT, rc: &RECT) -> bool {
        self.on_click_hr(right, pt, rc) == S_OK
    }

    fn init_menu(&self, menu: &ITfMenu) -> bool {
        unsafe {
            match self {
                Self::Button(b) => b.InitMenu(menu).is_ok(),
                Self::BitmapButton(b) => b.InitMenu(menu).is_ok(),
            }
        }
    }
}

pub enum TsfRightClickOutcome {
    ModernMenu {
        items: Vec<TsfMenuItem>,
        button: TsfLangBarButton,
    },
    HandledNative,
    NotHandled,
}

/// Parameters captured in `overlay_wndproc` for dispatch outside `OVERLAY_REENTRANT`.
#[derive(Debug, Clone, Copy)]
pub struct TsfRightClickRequest {
    pub hwnd: HWND,
    pub icon_rect: RECT,
    pub click_pt: POINT,
    /// Anchor for the caller's modern menu.
    #[allow(dead_code)] // Consumed by the Wave 2 caller.
    pub anchor_pt: POINT,
    pub is_top: bool,
    pub is_brand: bool,
    pub last_external_fg_tid: u32,
    pub restore_fg_hwnd: Option<HWND>,
}

pub enum TsfPreparedRightClick {
    ModernMenu {
        items: Vec<TsfMenuItem>,
        button: TsfLangBarButton,
    },
    NativePopup(PendingNativeTsfPopup),
    HandledNative,
    NotHandled,
}

pub struct PendingNativeTsfPopup {
    hmenu: HMENU,
    itf_menu: Option<ITfMenu>,
    raw: *mut ManualTfMenu,
    button: TsfLangBarButton,
    owner_pid: u32,
    hwnd: HWND,
    icon_rect: RECT,
    click_pt: POINT,
    is_top: bool,
    restore_fg_hwnd: Option<HWND>,
    cleaned_up: bool,
}

impl PendingNativeTsfPopup {
    /// Displays the prepared menu on its owning thread and returns whether a command was selected.
    pub fn show_modal(mut self) -> bool {
        let cmd = unsafe {
            let _ = SetForegroundWindow(self.hwnd);
            let align = if self.is_top { TPM_TOPALIGN } else { TPM_BOTTOMALIGN };
            let y = if self.is_top {
                self.icon_rect.bottom + 4
            } else {
                self.icon_rect.top - 4
            };
            let cmd = TrackPopupMenu(
                self.hmenu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_LEFTALIGN | align
                    | TPM_RIGHTBUTTON | TPM_VERTICAL,
                self.click_pt.x,
                y,
                0,
                self.hwnd,
                None,
            )
            .0 as u32;
            let _ = PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            cmd
        };
        self.cleanup();
        if cmd != 0 {
            restore_tsf_external_focus(self.owner_pid, self.restore_fg_hwnd);
            let _ = self.button.on_menu_select(cmd);
        }
        cmd != 0
    }

    fn cleanup(&mut self) {
        if !self.cleaned_up {
            self.cleaned_up = true;
            unsafe {
                let _ = DestroyMenu(self.hmenu);
                drop(self.itf_menu.take());
                tf_menu_release(self.raw.cast());
            }
        }
    }
}

impl Drop for PendingNativeTsfPopup {
    fn drop(&mut self) {
        self.cleanup();
    }
}

#[repr(C)]
struct ManualTfMenu {
    vtable: *const ITfMenu_Vtbl,
    ref_count: AtomicU32,
    hmenu: HMENU,
    item_count: usize,
    items: Vec<TsfMenuItem>,
    has_submenu: bool,
    has_bitmap: bool,
}

static TF_MENU_VTBL: ITfMenu_Vtbl = ITfMenu_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: tf_menu_qi,
        AddRef: tf_menu_addref,
        Release: tf_menu_release,
    },
    AddMenuItem: tf_menu_add_item,
};

impl ManualTfMenu {
    fn alloc(hmenu: HMENU) -> *mut Self {
        Box::into_raw(Box::new(Self {
            vtable: &TF_MENU_VTBL,
            ref_count: AtomicU32::new(1),
            hmenu,
            item_count: 0,
            items: Vec::new(),
            has_submenu: false,
            has_bitmap: false,
        }))
    }
}

unsafe extern "system" fn tf_menu_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return E_POINTER;
    }
    let id = &*riid;
    if *id == IUnknown::IID || *id == ITfMenu::IID {
        *ppv = this;
        tf_menu_addref(this);
        return S_OK;
    }
    *ppv = std::ptr::null_mut();
    E_NOINTERFACE
}

unsafe extern "system" fn tf_menu_addref(this: *mut c_void) -> u32 {
    let me = &*(this as *const ManualTfMenu);
    me.ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn tf_menu_release(this: *mut c_void) -> u32 {
    let me = &*(this as *const ManualTfMenu);
    let prev = me.ref_count.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut ManualTfMenu));
        0
    } else {
        prev - 1
    }
}

unsafe extern "system" fn tf_menu_add_item(
    this: *mut c_void,
    uid: u32,
    dwflags: u32,
    hbmp: HBITMAP,
    _hbmpmask: HBITMAP,
    pch: PCWSTR,
    cch: u32,
    ppmenu: *mut *mut c_void,
) -> HRESULT {
    let me = &mut *(this as *mut ManualTfMenu);
    if !ppmenu.is_null() {
        *ppmenu = std::ptr::null_mut();
    }
    if (dwflags & TF_LBMENUF_SEPARATOR) != 0 {
        if !me.hmenu.0.is_null() {
            let _ = AppendMenuW(me.hmenu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        me.items.push(TsfMenuItem {
            uid: 0,
            label: String::new(),
            checked: false,
            grayed: false,
            separator: true,
        });
        me.item_count += 1;
        return S_OK;
    }

    let label_slice = if !pch.0.is_null() && cch > 0 {
        std::slice::from_raw_parts(pch.0, cch as usize)
    } else {
        &[]
    };
    let label = String::from_utf16_lossy(label_slice).trim_end_matches('\0').to_string();
    let mut label_w = label_slice.to_vec();
    label_w.push(0);

    let checked = (dwflags & (TF_LBMENUF_CHECKED | TF_LBMENUF_RADIOCHECKED)) != 0;
    let grayed = (dwflags & TF_LBMENUF_GRAYED) != 0;
    let mut flags = MF_STRING;
    if checked {
        flags |= MF_CHECKED;
    }
    if grayed {
        flags |= MF_GRAYED;
    }

    if (dwflags & TF_LBMENUF_SUBMENU) != 0 && !ppmenu.is_null() {
        me.has_submenu = true;
        if !me.hmenu.0.is_null() {
            if let Ok(sub_hmenu) = CreatePopupMenu() {
                if AppendMenuW(
                    me.hmenu,
                    flags | MF_POPUP,
                    sub_hmenu.0 as usize,
                    PCWSTR(label_w.as_ptr()),
                ).is_ok() {
                    *ppmenu = ManualTfMenu::alloc(sub_hmenu).cast();
                    me.item_count += 1;
                    return S_OK;
                }
                let _ = DestroyMenu(sub_hmenu);
            }
        }
    }

    if !me.hmenu.0.is_null() {
        let _ = AppendMenuW(me.hmenu, flags, uid as usize, PCWSTR(label_w.as_ptr()));
        if !hbmp.0.is_null() {
            me.has_bitmap = true;
            let _ = SetMenuItemBitmaps(me.hmenu, uid, MF_BYCOMMAND, hbmp, hbmp);
        }
    } else if !hbmp.0.is_null() {
        me.has_bitmap = true;
    }
    me.items.push(TsfMenuItem {
        uid,
        label,
        checked,
        grayed,
        separator: false,
    });
    me.item_count += 1;
    S_OK
}

// Built-in Windows Language/Correction/Keyboard & Help LangBar CLSIDs (we want the active TIP items first)
const GUID_MS_SYSTEM_LANGBAR: GUID = GUID::from_u128(0xBEBACC94_5CD3_4662_A1E0_F33199493669);
const GUID_MS_LANGBAR_HELP: GUID = GUID::from_u128(0x5D997390_8320_400A_88E5_35B0C120F90B);

unsafe fn collect_target_tsf_tids(extra_tid: u32) -> Vec<(u32, u32)> {
    let mut tids: Vec<(u32, u32)> = Vec::new();
    let self_pid = GetCurrentProcessId();
    fn push_tid_pid(tids: &mut Vec<(u32, u32)>, tid: u32, pid: u32) {
        if tid != 0 && !tids.iter().any(|&(t, _)| t == tid) {
            tids.push((tid, pid));
        }
    }
    unsafe fn push_hwnd(tids: &mut Vec<(u32, u32)>, self_pid: u32, hwnd: HWND) {
        if !hwnd.0.is_null() && !IsHungAppWindow(hwnd).as_bool() {
            let mut pid = 0u32;
            let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != self_pid {
                push_tid_pid(tids, tid, pid);
            }
        }
    }

    let mut gti = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if GetGUIThreadInfo(0, &mut gti).is_ok() {
        push_hwnd(&mut tids, self_pid, gti.hwndFocus);
        push_hwnd(&mut tids, self_pid, gti.hwndActive);
    }
    if extra_tid != 0 {
        let mut gti_ext = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(extra_tid, &mut gti_ext).is_ok() {
            push_hwnd(&mut tids, self_pid, gti_ext.hwndFocus);
            push_hwnd(&mut tids, self_pid, gti_ext.hwndActive);
        }
    }
    push_hwnd(&mut tids, self_pid, GetForegroundWindow());
    push_tid_pid(&mut tids, extra_tid, 0);
    tids
}

unsafe fn collect_candidate_langbar_tids(extra_tid: u32) -> Vec<(u32, u32)> {
    let mut tids = collect_target_tsf_tids(extra_tid);
    let self_pid = GetCurrentProcessId();

    // Fallback: scan up to 16 visible non-shell desktop top-level windows in Z-order
    // so right-clicking the taskbar after clicking the desktop still finds the active IME thread.
    let mut cur = GetTopWindow(None).unwrap_or_default();
    let mut inspected = 0usize;
    while !cur.0.is_null() && tids.len() < 16 && inspected < 48 {
        inspected += 1;
        if IsWindowVisible(cur).as_bool() {
            let mut pid = 0u32;
            let tid = GetWindowThreadProcessId(cur, Some(&mut pid));
            if pid != self_pid && tid != 0 {
                let mut cls = [0u16; 64];
                let clen = GetClassNameW(cur, &mut cls) as usize;
                let cname = String::from_utf16_lossy(&cls[..clen]);
                if !matches!(
                    cname.as_str(),
                    "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW"
                ) {
                    if !tids.iter().any(|&(t, _)| t == tid) {
                        tids.push((tid, pid));
                    }
                }
            }
        }
        cur = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
    }
    tids
}

unsafe fn collect_candidate_langbar_buttons(
    extra_tid: u32,
) -> Vec<(TF_LANGBARITEMINFO, TsfLangBarButton, u32, u32)> {
    let active_clsid = load_last_input_switch_snapshot()
        .filter(InputSwitchSnapshot::is_meaningful)
        .and_then(|snap| {
            let profiles = enumerate_enabled_ime_profiles();
            match_input_switch_snapshot_to_profile(&snap, &profiles)
                .map(|idx| profiles[idx].clsid)
                .filter(|c| *c != GUID::zeroed())
        })
        .or_else(|| {
            CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
                &CLSID_TF_InputProcessorProfiles,
                None,
                CLSCTX_INPROC_SERVER,
            )
            .ok()
            .and_then(|m| {
                let mut active = TF_INPUTPROCESSORPROFILE::default();
                m.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut active)
                    .ok()
                    .map(|_| active.clsid)
            })
        });

    let Ok(lbm) =
        CoCreateInstance::<_, ITfLangBarMgr>(&CLSID_TF_LangBarMgr, None, CLSCTX_INPROC_SERVER)
    else {
        return Vec::new();
    };

    let mut items: Vec<(TF_LANGBARITEMINFO, TsfLangBarButton, u32, u32)> = Vec::new();
    let mut seen_keys: HashSet<(u32, [u8; 16], [u8; 16])> = HashSet::new();

    fn guid_key(g: &GUID) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[0..4].copy_from_slice(&g.data1.to_le_bytes());
        b[4..6].copy_from_slice(&g.data2.to_le_bytes());
        b[6..8].copy_from_slice(&g.data3.to_le_bytes());
        b[8..16].copy_from_slice(&g.data4);
        b
    }

    unsafe fn push_item(
        item: ITfLangBarItem,
        owner_pid: u32,
        tid_rank: u32,
        seen_keys: &mut HashSet<(u32, [u8; 16], [u8; 16])>,
        items: &mut Vec<(TF_LANGBARITEMINFO, TsfLangBarButton, u32, u32)>,
    ) {
        let mut info = TF_LANGBARITEMINFO::default();
        if item.GetInfo(&mut info).is_ok() {
            if info.clsidService == GUID_MS_SYSTEM_LANGBAR
                || info.clsidService == GUID_MS_LANGBAR_HELP
            {
                return;
            }
            let status = item.GetStatus().unwrap_or(0);
            if (status & TF_LBI_STATUS_DISABLED) != 0
                || ((status & TF_LBI_STATUS_HIDDEN) != 0 && info.guidItem != GUID_LBI_INPUTMODE)
            {
                return;
            }
            let key = (
                owner_pid,
                guid_key(&info.clsidService),
                guid_key(&info.guidItem),
            );
            if !seen_keys.insert(key) {
                return;
            }
            let btn_opt = item
                .cast::<ITfLangBarItemButton>()
                .map(TsfLangBarButton::Button)
                .or_else(|_| {
                    item.cast::<ITfLangBarItemBitmapButton>()
                        .map(TsfLangBarButton::BitmapButton)
                });
            if let Ok(btn) = btn_opt {
                items.push((info, btn, owner_pid, tid_rank));
            }
        }
    }

    unsafe fn scan_mgr(
        mgr: &ITfLangBarItemMgr,
        owner_pid: u32,
        tid_rank: u32,
        seen_keys: &mut HashSet<(u32, [u8; 16], [u8; 16])>,
        items: &mut Vec<(TF_LANGBARITEMINFO, TsfLangBarButton, u32, u32)>,
    ) {
        // Query GUID_LBI_INPUTMODE directly first: several modern Chinese TIPs register it
        // in TSF without exposing it through EnumItems().
        if let Ok(input_mode) = mgr.GetItem(&GUID_LBI_INPUTMODE) {
            push_item(input_mode, owner_pid, tid_rank, seen_keys, items);
        }
        let Ok(enumerator) = mgr.EnumItems() else {
            return;
        };
        let mut buf: [Option<ITfLangBarItem>; 16] = Default::default();
        let mut fetched = 0u32;
        while enumerator.Next(&mut buf, &mut fetched).is_ok() && fetched > 0 {
            for item in buf.iter_mut().take(fetched as usize).filter_map(|x| x.take()) {
                push_item(item, owner_pid, tid_rank, seen_keys, items);
            }
            fetched = 0;
        }
    }

    let mut tids_with_items = 0usize;
    for (tid_rank, (tid, owner_pid)) in collect_candidate_langbar_tids(extra_tid)
        .into_iter()
        .enumerate()
    {
        let mut imgr: Option<ITfLangBarItemMgr> = None;
        let mut out_tid = 0u32;
        if lbm
            .GetThreadLangBarItemMgr(tid, &mut imgr, &mut out_tid)
            .is_ok()
        {
            if let Some(mgr) = imgr {
                let before = items.len();
                scan_mgr(&mgr, owner_pid, tid_rank as u32, &mut seen_keys, &mut items);
                if items.len() > before {
                    tids_with_items += 1;
                    let found_exact = items[before..].iter().any(|(info, _, _, _)| {
                        info.guidItem == GUID_LBI_INPUTMODE
                            && active_clsid
                                .is_some_and(|c| c != GUID::zeroed() && info.clsidService == c)
                    });
                    if found_exact || tids_with_items >= 4 {
                        break;
                    }
                }
            }
        }
    }

    if items.is_empty() {
        let self_pid = GetCurrentProcessId();
        let self_tid = GetCurrentThreadId();
        let mut imgr: Option<ITfLangBarItemMgr> = None;
        let mut out_tid = 0u32;
        if lbm
            .GetThreadLangBarItemMgr(self_tid, &mut imgr, &mut out_tid)
            .is_ok()
        {
            if let Some(mgr) = imgr {
                scan_mgr(&mgr, self_pid, 100, &mut seen_keys, &mut items);
            }
        }
        if items.is_empty() {
            if let Ok(tm) = CoCreateInstance::<_, ITfThreadMgr>(
                &CLSID_TF_ThreadMgr,
                None,
                CLSCTX_INPROC_SERVER,
            ) {
                if let Ok(mgr) = tm.cast::<ITfLangBarItemMgr>() {
                    scan_mgr(&mgr, self_pid, 101, &mut seen_keys, &mut items);
                }
            }
        }
    }

    items.sort_by_key(|(info, _, _, tid_rank)| {
        let matches_active = active_clsid
            .is_some_and(|c| c != GUID::zeroed() && info.clsidService == c);
        let is_input_mode = info.guidItem == GUID_LBI_INPUTMODE;
        let prio_exact = if matches_active && is_input_mode {
            0
        } else if matches_active {
            1
        } else if is_input_mode {
            2
        } else {
            3
        };
        let prio_style = if (info.dwStyle & TF_LBI_STYLE_BTN_MENU) != 0 {
            0
        } else {
            1
        };
        (prio_exact, *tid_rank, prio_style)
    });
    items
}

pub fn should_try_tsf_right_onclick_first(dw_style: u32, _is_input_mode: bool) -> bool {
    (dw_style & TF_LBI_STYLE_BTN_BUTTON) != 0 || (dw_style & TF_LBI_STYLE_BTN_MENU) == 0
}

#[allow(dead_code)]
pub fn try_native_tsf_left_click(
    icon_rect: RECT,
    anchor_pt: POINT,
    last_external_fg_tid: u32,
) -> bool {
    try_native_tsf_left_click_with_com(icon_rect, anchor_pt, last_external_fg_tid, None, || false)
}

fn try_native_tsf_left_click_with_com(
    icon_rect: RECT,
    anchor_pt: POINT,
    last_external_fg_tid: u32,
    cached_lbm: Option<&ITfLangBarMgr>,
    is_stopped: impl Fn() -> bool,
) -> bool {
    unsafe fn try_tid(
        lbm: &ITfLangBarMgr,
        icon_rect: RECT,
        anchor_pt: POINT,
        tid: u32,
        owner_pid: u32,
        is_stopped: &impl Fn() -> bool,
    ) -> bool {
        let mut imgr: Option<ITfLangBarItemMgr> = None;
        let mut out_tid = 0u32;
        if lbm.GetThreadLangBarItemMgr(tid, &mut imgr, &mut out_tid).is_err() || is_stopped() {
            return false;
        }
        let Some(mgr) = imgr else {
            return false;
        };
        let Some(item) = find_tsf_input_mode_item(&mgr) else {
            return false;
        };
        if is_stopped() {
            return false;
        }
        let status = item.GetStatus().unwrap_or(0);
        if (status & TF_LBI_STATUS_DISABLED) != 0 || is_stopped() {
            return false;
        }
        let btn_opt = item
            .cast::<ITfLangBarItemButton>()
            .map(TsfLangBarButton::Button)
            .or_else(|_| {
                item.cast::<ITfLangBarItemBitmapButton>()
                    .map(TsfLangBarButton::BitmapButton)
            });
        if let Ok(btn) = btn_opt {
            if is_stopped() {
                return false;
            }
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            if owner_pid != 0 {
                let _ = AllowSetForegroundWindow(owner_pid);
            }
            if btn.on_click_hr(false, anchor_pt, &icon_rect) == S_OK {
                return true;
            }
        }
        false
    }

    unsafe {
        let owned_lbm;
        let lbm = if let Some(l) = cached_lbm {
            l
        } else {
            let Ok(created) =
                CoCreateInstance::<_, ITfLangBarMgr>(&CLSID_TF_LangBarMgr, None, CLSCTX_INPROC_SERVER)
            else {
                return false;
            };
            owned_lbm = created;
            &owned_lbm
        };
        let primary_tids = collect_target_tsf_tids(last_external_fg_tid);
        for &(tid, owner_pid) in &primary_tids {
            if is_stopped() {
                break;
            }
            if try_tid(lbm, icon_rect, anchor_pt, tid, owner_pid, &is_stopped) {
                return true;
            }
        }
        false
    }
}

pub fn try_native_tsf_right_click(
    hwnd: HWND,
    icon_rect: RECT,
    click_pt: POINT,
    is_top: bool,
    last_external_fg_tid: u32,
    restore_fg_hwnd: Option<HWND>,
) -> TsfRightClickOutcome {
    run_native_tsf_right_click(&TsfRightClickRequest {
        hwnd,
        icon_rect,
        click_pt,
        anchor_pt: click_pt,
        is_top,
        is_brand: false,
        last_external_fg_tid,
        restore_fg_hwnd,
    })
}

pub fn run_native_tsf_right_click(req: &TsfRightClickRequest) -> TsfRightClickOutcome {
    match prepare_native_tsf_right_click(req) {
        TsfPreparedRightClick::ModernMenu { items, button } => {
            TsfRightClickOutcome::ModernMenu { items, button }
        }
        TsfPreparedRightClick::NativePopup(popup) => {
            let _ = popup.show_modal();
            TsfRightClickOutcome::HandledNative
        }
        TsfPreparedRightClick::HandledNative => TsfRightClickOutcome::HandledNative,
        TsfPreparedRightClick::NotHandled => TsfRightClickOutcome::NotHandled,
    }
}

fn restore_tsf_external_focus(owner_pid: u32, restore_fg_hwnd: Option<HWND>) {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if owner_pid != 0 {
            let _ = AllowSetForegroundWindow(owner_pid);
        }
        if let Some(ext) = restore_fg_hwnd {
            if !ext.0.is_null() && IsWindow(ext).as_bool() && IsWindowVisible(ext).as_bool() {
                let mut ext_pid = 0;
                GetWindowThreadProcessId(ext, Some(&mut ext_pid));
                if owner_pid == 0 || ext_pid == owner_pid {
                    let _ = SetForegroundWindow(ext);
                }
            }
        }
    }
}

pub fn prepare_native_tsf_right_click(req: &TsfRightClickRequest) -> TsfPreparedRightClick {
    unsafe {
        for (info, btn, owner_pid, _) in collect_candidate_langbar_buttons(req.last_external_fg_tid) {
            let try_click_first =
                should_try_tsf_right_onclick_first(info.dwStyle, info.guidItem == GUID_LBI_INPUTMODE);
            if try_click_first {
                restore_tsf_external_focus(owner_pid, req.restore_fg_hwnd);
                if btn.on_click_hr(true, req.click_pt, &req.icon_rect) == S_OK {
                    return TsfPreparedRightClick::HandledNative;
                }
            }

            if let Ok(hmenu) = CreatePopupMenu() {
                let raw = ManualTfMenu::alloc(hmenu);
                tf_menu_addref(raw as *mut c_void);
                let popup = PendingNativeTsfPopup {
                    hmenu,
                    itf_menu: Some(ITfMenu::from_raw(raw.cast())),
                    raw,
                    button: btn.clone(),
                    owner_pid,
                    hwnd: req.hwnd,
                    icon_rect: req.icon_rect,
                    click_pt: req.click_pt,
                    is_top: req.is_top,
                    restore_fg_hwnd: req.restore_fg_hwnd,
                    cleaned_up: false,
                };
                if popup.itf_menu.as_ref().is_some_and(|menu| btn.init_menu(menu))
                    && (*raw).item_count > 0
                {
                    if !(*raw).has_submenu && !(*raw).has_bitmap && !(*raw).items.is_empty() {
                        return TsfPreparedRightClick::ModernMenu {
                            items: std::mem::take(&mut (*raw).items),
                            button: btn,
                        };
                    }
                    return TsfPreparedRightClick::NativePopup(popup);
                }
            }

            if !try_click_first {
                restore_tsf_external_focus(owner_pid, req.restore_fg_hwnd);
                if btn.on_click_hr(true, req.click_pt, &req.icon_rect) == S_OK {
                    return TsfPreparedRightClick::HandledNative;
                }
            }
        }

        TsfPreparedRightClick::NotHandled
    }
}

/// Legacy helper kept for compatibility; routes left/right click through foreground TSF LangBar items.
#[allow(dead_code)]
pub fn try_native_tsf_click(
    hwnd: HWND,
    icon_rect: RECT,
    anchor_pt: POINT,
    is_top: bool,
    right_click: bool,
) -> bool {
    if right_click {
        match try_native_tsf_right_click(hwnd, icon_rect, anchor_pt, is_top, 0, None) {
            TsfRightClickOutcome::ModernMenu { button, .. } => {
                button.on_click(true, anchor_pt, &icon_rect)
            }
            TsfRightClickOutcome::HandledNative => true,
            TsfRightClickOutcome::NotHandled => false,
        }
    } else {
        try_native_tsf_left_click(icon_rect, anchor_pt, 0)
    }
}

#[derive(Debug, Clone, Copy)]
struct PendingImeToggle {
    icon_rect: RECT,
    anchor_pt: POINT,
    fallback_fg: isize,
    extra_tid: u32,
}

struct PendingImeActivate {
    prof: ImeProfileInfo,
    restore_fg: isize,
    done: Option<Arc<(Mutex<Option<bool>>, Condvar)>>,
}

const IME_WATCHER_STOP_TIMEOUT: Duration = Duration::from_millis(250);

struct ImeWatcherRunState {
    stop: AtomicBool,
    done: Mutex<bool>,
    done_cv: Condvar,
}

impl ImeWatcherRunState {
    fn new() -> Self {
        Self {
            stop: AtomicBool::new(false),
            done: Mutex::new(false),
            done_cv: Condvar::new(),
        }
    }

    fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn mark_done(&self) {
        if let Ok(mut done) = self.done.lock() {
            *done = true;
            self.done_cv.notify_all();
        }
    }

    fn wait_done_timeout(&self, timeout: Duration) -> bool {
        let Ok(done) = self.done.lock() else {
            return false;
        };
        let Ok((done, _)) = self.done_cv.wait_timeout_while(done, timeout, |done| !*done) else {
            return false;
        };
        *done
    }
}

struct WatcherDoneGuard(Arc<ImeWatcherRunState>);

impl Drop for WatcherDoneGuard {
    fn drop(&mut self) {
        self.0.mark_done();
    }
}

struct ImeWatcherHandle {
    state: Arc<ImeWatcherRunState>,
    join: std::thread::JoinHandle<()>,
}

static IME_WAKE_EVENT: OnceLock<isize> = OnceLock::new();
static IME_SWITCH_KEY_SEQ: AtomicU64 = AtomicU64::new(0);
static IME_WATCHER_NOTIFY_HWND: AtomicIsize = AtomicIsize::new(0);
static IME_WATCHER_FALLBACK_FG: AtomicIsize = AtomicIsize::new(0);
static IME_WATCHER_ENABLED: AtomicBool = AtomicBool::new(false);
static IME_WATCHER_HAS_KB_HOOK: AtomicBool = AtomicBool::new(false);
static IME_WATCHER_TID: AtomicU32 = AtomicU32::new(0);
static IME_PENDING_TOGGLE: Mutex<Option<PendingImeToggle>> = Mutex::new(None);
static IME_PENDING_ACTIVATE: Mutex<Option<PendingImeActivate>> = Mutex::new(None);
static IME_LATEST_STATUS: Mutex<Option<ImeStatus>> = Mutex::new(None);
static IME_WATCHER_HANDLE: Mutex<Option<ImeWatcherHandle>> = Mutex::new(None);

pub(crate) fn compute_ime_watcher_wait_ms(
    enabled: bool,
    followup_stage: u8,
    kb_hook_active: bool,
) -> u32 {
    if !enabled {
        return INFINITE;
    }
    match followup_stage {
        1 => 45,
        2 => 120,
        _ => {
            if kb_hook_active {
                INFINITE
            } else {
                1200
            }
        }
    }
}

fn get_or_init_ime_wake_event() -> Option<HANDLE> {
    let raw = *IME_WAKE_EVENT.get_or_init(|| unsafe {
        CreateEventW(None, false, false, PCWSTR::null())
            .map(|event| event.0 as isize)
            .unwrap_or(0)
    });
    (raw != 0).then(|| HANDLE(raw as *mut _))
}

#[inline]
fn signal_ime_wake_event() {
    if let Some(&raw) = IME_WAKE_EVENT.get() {
        if raw != 0 {
            unsafe {
                let _ = SetEvent(HANDLE(raw as *mut _));
            }
        }
    }
}

/// Lock-free wake triggered directly from `WH_KEYBOARD_LL` on Shift / Ctrl+Space / CapsLock / Kana.
pub fn notify_ime_switch_key() {
    if !IME_WATCHER_ENABLED.load(Ordering::Relaxed) {
        return;
    }
    IME_SWITCH_KEY_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
}

pub fn notify_ime_foreground_changed(fallback_fg: Option<HWND>) {
    if let Some(h) = fallback_fg {
        if !h.0.is_null() {
            IME_WATCHER_FALLBACK_FG.store(h.0 as isize, Ordering::Release);
        }
    }
    if IME_WATCHER_ENABLED.load(Ordering::Relaxed) {
        signal_ime_wake_event();
    }
}

pub fn request_ime_refresh_async(fallback_fg: Option<HWND>) {
    if let Some(h) = fallback_fg {
        if !h.0.is_null() {
            IME_WATCHER_FALLBACK_FG.store(h.0 as isize, Ordering::Release);
        }
    }
    IME_SWITCH_KEY_SEQ.fetch_add(1, Ordering::Release);
    signal_ime_wake_event();
}

pub fn request_ime_toggle_async(
    icon_rect: RECT,
    anchor_pt: POINT,
    fallback_fg: Option<HWND>,
    extra_tid: u32,
) {
    let fb_raw = fallback_fg.map(|h| h.0 as isize).unwrap_or(0);
    if fb_raw != 0 {
        IME_WATCHER_FALLBACK_FG.store(fb_raw, Ordering::Release);
    }
    if let Ok(mut guard) = IME_PENDING_TOGGLE.lock() {
        *guard = Some(PendingImeToggle {
            icon_rect,
            anchor_pt,
            fallback_fg: fb_raw,
            extra_tid,
        });
    }
    signal_ime_wake_event();
}

pub fn take_latest_ime_status() -> Option<ImeStatus> {
    IME_LATEST_STATUS.lock().ok().and_then(|mut g| g.take())
}

pub fn set_ime_watcher_flags(show_ime: bool, kb_hook_active: bool) {
    let prev_show = IME_WATCHER_ENABLED.swap(show_ime, Ordering::SeqCst);
    let prev_kb = IME_WATCHER_HAS_KB_HOOK.swap(kb_hook_active, Ordering::SeqCst);
    if show_ime && (!prev_show || (prev_kb && !kb_hook_active)) {
        signal_ime_wake_event();
    }
}

pub(crate) fn should_freeze_ime_for_foreground(
    is_self_pid: bool,
    visible: bool,
    width: i32,
    height: i32,
    ex_style: u32,
    class_name: &str,
) -> bool {
    if is_self_pid {
        return !matches!(
            class_name,
            "BattenSearchEditHost"
                | "BattenStartMenu"
                | "BattenLauncher"
                | "FluentBarSettingsV3"
        );
    }
    matches!(
        class_name,
        "#32768"
            | "SysShadow"
            | "tooltips_class32"
            | "ComboLBox"
            | "DropDown"
            | "NotifyIconOverflowWindow"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Xaml_WindowedPopupClass"
    ) || !visible
        || width <= 4
        || height <= 4
        || ((ex_style & WS_EX_TOOLWINDOW.0) != 0 && (ex_style & WS_EX_APPWINDOW.0) == 0)
        || (ex_style & WS_EX_NOACTIVATE.0) != 0
}

fn foreground_should_freeze_ime_watcher() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        let is_self_pid = pid != 0 && pid == GetCurrentProcessId();
        let visible = IsWindowVisible(fg).as_bool();
        let mut rc = RECT::default();
        let (width, height) = if GetWindowRect(fg, &mut rc).is_ok() {
            (rc.right - rc.left, rc.bottom - rc.top)
        } else {
            (0, 0)
        };
        let ex_style = GetWindowLongPtrW(fg, GWL_EXSTYLE) as u32;
        let mut cls = [0u16; 96];
        let clen = GetClassNameW(fg, &mut cls).max(0) as usize;
        let cname = String::from_utf16_lossy(&cls[..clen]);
        should_freeze_ime_for_foreground(is_self_pid, visible, width, height, ex_style, &cname)
    }
}

fn publish_ime_status_if_changed(
    state: &ImeWatcherRunState,
    last_published: &mut Option<ImeStatus>,
    status: ImeStatus,
) -> bool {
    if last_published.as_ref() == Some(&status) {
        return false;
    }
    let Ok(mut slot) = IME_LATEST_STATUS.lock() else {
        return false;
    };
    // Hold the slot through the notification so shutdown can drain both together.
    if state.is_stopped() {
        return false;
    }
    *last_published = Some(status.clone());
    *slot = Some(status);
    let notify_raw = IME_WATCHER_NOTIFY_HWND.load(Ordering::Acquire);
    if notify_raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(notify_raw as *mut _),
                crate::native::WM_APP_IME_UPDATED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
    true
}

fn drain_pending_ime_activate_cancelled() {
    if let Ok(mut pending) = IME_PENDING_ACTIVATE.lock() {
        if let Some(act) = pending.take() {
            if let Some(done) = act.done {
                let (mtx, cv) = &*done;
                if let Ok(mut res) = mtx.lock() {
                    *res = Some(false);
                    cv.notify_all();
                }
            }
        }
    }
}

fn run_ime_watcher_loop(state: Arc<ImeWatcherRunState>, ev_raw: isize) {
    let _done = WatcherDoneGuard(Arc::clone(&state));
    if state.is_stopped() {
        return;
    }
    IME_WATCHER_TID.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let prof_mgr = (!state.is_stopped())
        .then(|| unsafe {
            CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
                &CLSID_TF_InputProcessorProfiles,
                None,
                CLSCTX_INPROC_SERVER,
            )
            .ok()
        })
        .flatten();
    let lbm = (!state.is_stopped())
        .then(|| unsafe {
            CoCreateInstance::<_, ITfLangBarMgr>(&CLSID_TF_LangBarMgr, None, CLSCTX_INPROC_SERVER)
                .ok()
        })
        .flatten();
    let input_switch = (!state.is_stopped())
        .then(|| InputSwitchClient::new(true))
        .flatten();
    if !state.is_stopped() {
        drain_sta_messages(&|| state.is_stopped());
    }

    let mut last_published: Option<ImeStatus> = None;
    let mut last_switch_seq = IME_SWITCH_KEY_SEQ.load(Ordering::Acquire);
    let mut last_input_switch_seq = IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire);
    let mut followup_stage: u8 = 0;

    let handles = [HANDLE(ev_raw as *mut _)];
    while !state.is_stopped() {
        drain_sta_messages(&|| state.is_stopped());
        if state.is_stopped() {
            break;
        }
        let enabled = IME_WATCHER_ENABLED.load(Ordering::Acquire);
        let kb_hook = IME_WATCHER_HAS_KB_HOOK.load(Ordering::Acquire);
        let wait_ms = compute_ime_watcher_wait_ms(enabled, followup_stage, kb_hook);
        let wr = unsafe {
            MsgWaitForMultipleObjectsEx(
                Some(&handles),
                wait_ms,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        if state.is_stopped() {
            // An exiting waiter can consume the auto-reset event for its successor.
            if wr == WAIT_OBJECT_0 {
                signal_ime_wake_event();
            }
            break;
        }
        if wr == WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
            drain_sta_messages(&|| state.is_stopped());
            continue;
        }

        let pending_activate = IME_PENDING_ACTIVATE.lock().ok().and_then(|mut pending| {
            if state.is_stopped() {
                None
            } else {
                pending.take()
            }
        });
        if state.is_stopped() {
            break;
        }
        if let Some(act) = pending_activate {
            if !act.prof.enabled {
                let _ = set_ime_profile_enabled(&act.prof, true);
            }
            if act.restore_fg != 0
                && restore_external_foreground_for_ime_switch(Some(HWND(act.restore_fg as *mut _)))
            {
                pump_sta_messages_for(Duration::from_millis(15), || state.is_stopped());
            }
            if state.is_stopped() {
                if let Some(done) = act.done {
                    let (mtx, cv) = &*done;
                    if let Ok(mut res) = mtx.lock() {
                        *res = Some(false);
                        cv.notify_all();
                    }
                }
                break;
            }
            let ok = activate_ime_profile_with_client(
                input_switch.as_ref(),
                prof_mgr.as_ref(),
                &act.prof,
            );
            pump_sta_messages_for(Duration::from_millis(25), || state.is_stopped());
            if let Some(snap) = input_switch
                .as_ref()
                .and_then(|sw| sw.get_current_profile())
                .filter(InputSwitchSnapshot::is_meaningful)
            {
                store_last_input_switch_snapshot(Some(snap));
            }
            if let Some(done) = act.done {
                let (mtx, cv) = &*done;
                if let Ok(mut res) = mtx.lock() {
                    *res = Some(ok);
                    cv.notify_all();
                }
            }
            if state.is_stopped() {
                break;
            }
            if IME_WATCHER_ENABLED.load(Ordering::Acquire) {
                let fb_raw = IME_WATCHER_FALLBACK_FG.load(Ordering::Acquire);
                let fb_hwnd = (fb_raw != 0).then(|| HWND(fb_raw as *mut _));
                let st = query_ime_status_inner(
                    fb_hwnd,
                    prof_mgr.as_ref(),
                    lbm.as_ref(),
                    input_switch.as_ref(),
                    true,
                    last_published.as_ref(),
                );
                if publish_ime_status_if_changed(&state, &mut last_published, st) {
                    followup_stage = 0;
                } else {
                    followup_stage = 1;
                }
            }
            last_switch_seq = IME_SWITCH_KEY_SEQ.load(Ordering::Acquire);
            last_input_switch_seq = IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire);
            continue;
        }

        if !IME_WATCHER_ENABLED.load(Ordering::Acquire) {
            followup_stage = 0;
            continue;
        }

        let pending_toggle = IME_PENDING_TOGGLE.lock().ok().and_then(|mut pending| {
            if state.is_stopped() { None } else { pending.take() }
        });
        if state.is_stopped() {
            break;
        }
        if let Some(tog) = pending_toggle {
            let fb_hwnd = (tog.fallback_fg != 0).then(|| HWND(tog.fallback_fg as *mut _));
            let toggled_sync = try_toggle_ime_via_imm_control(fb_hwnd, || state.is_stopped());
            if state.is_stopped() {
                break;
            }
            if !toggled_sync {
                let clicked = if tog.icon_rect.right > tog.icon_rect.left {
                    try_native_tsf_left_click_with_com(
                        tog.icon_rect,
                        tog.anchor_pt,
                        tog.extra_tid,
                        lbm.as_ref(),
                        || state.is_stopped(),
                    )
                } else {
                    false
                };
                if state.is_stopped() {
                    break;
                }
                if !clicked {
                    unsafe {
                        send_shift_tap_fallback();
                    }
                }
                pump_sta_messages_for(Duration::from_millis(12), || state.is_stopped());
                if state.is_stopped() {
                    break;
                }
            }
            let st = query_ime_status_inner(
                fb_hwnd,
                prof_mgr.as_ref(),
                lbm.as_ref(),
                input_switch.as_ref(),
                true,
                last_published.as_ref(),
            );
            if publish_ime_status_if_changed(&state, &mut last_published, st) {
                followup_stage = 0;
            } else {
                followup_stage = 1;
            }
            last_switch_seq = IME_SWITCH_KEY_SEQ.load(Ordering::Acquire);
            last_input_switch_seq = IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire);
            continue;
        }

        let fb_raw = IME_WATCHER_FALLBACK_FG.load(Ordering::Acquire);
        let fb_hwnd = (fb_raw != 0).then(|| HWND(fb_raw as *mut _));

        if wr == WAIT_OBJECT_0 {
            let cur_seq = IME_SWITCH_KEY_SEQ.load(Ordering::Acquire);
            let is_switch = cur_seq != last_switch_seq;
            last_switch_seq = cur_seq;
            let cur_is_seq = IME_INPUT_SWITCH_EVENT_SEQ.load(Ordering::Acquire);
            let is_input_switch_event = cur_is_seq != last_input_switch_seq;
            last_input_switch_seq = cur_is_seq;
            if !is_switch
                && !is_input_switch_event
                && last_published.is_some()
                && foreground_should_freeze_ime_watcher()
            {
                continue;
            }
            let delay_ms = if is_input_switch_event && !is_switch {
                0
            } else if is_switch {
                12
            } else {
                20
            };
            if delay_ms > 0 {
                pump_sta_messages_for(Duration::from_millis(delay_ms), || state.is_stopped());
                if state.is_stopped() {
                    break;
                }
            }
            let st = query_ime_status_inner(
                fb_hwnd,
                prof_mgr.as_ref(),
                lbm.as_ref(),
                input_switch.as_ref(),
                true,
                last_published.as_ref(),
            );
            if publish_ime_status_if_changed(&state, &mut last_published, st) {
                followup_stage = 0;
            } else if is_switch {
                followup_stage = 1;
            }
        } else {
            if followup_stage == 0
                && last_published.is_some()
                && foreground_should_freeze_ime_watcher()
            {
                continue;
            }
            let st = query_ime_status_inner(
                fb_hwnd,
                prof_mgr.as_ref(),
                lbm.as_ref(),
                input_switch.as_ref(),
                true,
                last_published.as_ref(),
            );
            if publish_ime_status_if_changed(&state, &mut last_published, st) {
                followup_stage = 0;
            } else {
                followup_stage = match followup_stage {
                    1 => 2,
                    _ => 0,
                };
            }
        }
    }

    IME_WATCHER_TID.store(0, Ordering::Release);
    drain_pending_ime_activate_cancelled();
    store_last_input_switch_snapshot(None);
    drop(input_switch);
    drop(lbm);
    drop(prof_mgr);
    if com_hr.is_ok() {
        unsafe {
            CoUninitialize();
        }
    }
}

pub fn start_ime_watcher(notify_hwnd: HWND) {
    let Ok(mut handle) = IME_WATCHER_HANDLE.lock() else {
        return;
    };
    stop_ime_watcher_run(handle.take());
    if notify_hwnd.0.is_null() {
        return;
    }
    let Some(ev) = get_or_init_ime_wake_event() else {
        return;
    };
    unsafe {
        let _ = ResetEvent(ev);
    }
    IME_WATCHER_NOTIFY_HWND.store(notify_hwnd.0 as isize, Ordering::SeqCst);
    let state = Arc::new(ImeWatcherRunState::new());
    let worker_state = Arc::clone(&state);
    let ev_raw = ev.0 as isize;
    match std::thread::Builder::new()
        .name("batten-ime-watcher".into())
        .spawn(move || run_ime_watcher_loop(worker_state, ev_raw))
    {
        Ok(join) => *handle = Some(ImeWatcherHandle { state, join }),
        Err(_) => IME_WATCHER_NOTIFY_HWND.store(0, Ordering::SeqCst),
    }
}

pub fn stop_ime_watcher() {
    if let Ok(mut handle) = IME_WATCHER_HANDLE.lock() {
        stop_ime_watcher_run(handle.take());
    }
}

fn stop_ime_watcher_run(handle: Option<ImeWatcherHandle>) {
    IME_WATCHER_NOTIFY_HWND.store(0, Ordering::SeqCst);
    if let Some(handle) = handle {
        handle.state.request_stop();
        signal_ime_wake_event();
        if handle.state.wait_done_timeout(IME_WATCHER_STOP_TIMEOUT) {
            let _ = handle.join.join();
        } else {
            drop(handle.join);
        }
    }
    drain_pending_ime_activate_cancelled();
    store_last_input_switch_snapshot(None);
    if let Ok(mut p) = IME_PENDING_TOGGLE.lock() {
        *p = None;
    }
    if let Ok(mut s) = IME_LATEST_STATUS.lock() {
        *s = None;
    }
}

pub fn list_ime_profiles_for_menu(include_disabled: bool) -> Vec<ImeProfileInfo> {
    enumerate_ime_profiles_filtered(include_disabled)
}

pub fn list_ime_profiles_for_menu_ordered(
    include_disabled: bool,
    custom_order: &[String],
) -> Vec<ImeProfileInfo> {
    enumerate_ime_profiles_filtered_ordered(include_disabled, custom_order)
}

pub fn activate_ime_profile_by_ref(prof: &ImeProfileInfo) -> bool {
    if !prof.enabled {
        let _ = set_ime_profile_enabled(prof, true);
    }
    activate_ime_profile(prof)
}

#[allow(dead_code)]
pub fn activate_ime_profile_by_index(idx: usize) {
    let profiles = enumerate_ime_profiles();
    if let Some(p) = profiles.get(idx) {
        activate_ime_profile(p);
    } else if profiles.is_empty() {
        cycle_input_method_win_space();
    }
}

#[derive(Debug, Clone, Default)]
pub struct ImeRestartOutcome {
    pub success: bool,
    pub killed_count: usize,
    pub launched_exe: Option<String>,
    pub refreshed_tsf: bool,
    pub access_denied_count: usize,
    pub used_system_fallback: bool,
    pub busy: bool,
}

static IME_RESTART_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

struct ImeRestartGuard;

impl ImeRestartGuard {
    fn try_acquire() -> Option<Self> {
        if IME_RESTART_IN_FLIGHT
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            Some(Self)
        } else {
            None
        }
    }
}

impl Drop for ImeRestartGuard {
    fn drop(&mut self) {
        IME_RESTART_IN_FLIGHT.store(false, Ordering::Release);
    }
}

#[allow(dead_code)]
pub fn is_ime_restart_in_flight() -> bool {
    IME_RESTART_IN_FLIGHT.load(Ordering::Acquire)
}

struct ComStaInitGuard(bool);

impl ComStaInitGuard {
    fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComStaInitGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

pub(crate) fn normalize_windows_path_for_prefix(raw: &str) -> String {
    let mut s = raw
        .trim()
        .trim_matches('"')
        .trim()
        .replace('/', "\\");
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    if s.len() == 2 && s.as_bytes()[1] == b':' {
        s.push('\\');
    }
    s.to_ascii_lowercase()
}

pub(crate) fn is_path_under_dir(path: &str, dir: &str) -> bool {
    let p = normalize_windows_path_for_prefix(path);
    let d = normalize_windows_path_for_prefix(dir);
    if p.is_empty() || d.is_empty() {
        return false;
    }
    if d.ends_with('\\') {
        p.starts_with(&d)
    } else {
        p == d || (p.len() > d.len() && p.starts_with(&d) && p.as_bytes()[d.len()] == b'\\')
    }
}

pub(crate) fn is_safe_ime_install_root(dir: &str) -> bool {
    let expanded = expand_env_vars_in_path(dir);
    let norm = normalize_windows_path_for_prefix(&expanded);
    if norm.len() < 4 {
        return false;
    }
    let trimmed = norm.trim_end_matches('\\');
    let Some(rest) = trimmed.get(3..) else {
        return false;
    };
    if !(trimmed.as_bytes().get(1) == Some(&b':') && trimmed.as_bytes().get(2) == Some(&b'\\')) {
        return false;
    }
    let parts: Vec<&str> = rest.split('\\').filter(|s| !s.is_empty()).collect();
    if parts.len() < 2 {
        return false;
    }
    let sys_root = normalize_windows_path_for_prefix(
        &std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string()),
    );
    let local_app = std::env::var("LOCALAPPDATA")
        .ok()
        .map(|s| normalize_windows_path_for_prefix(&s));
    let roaming_app = std::env::var("APPDATA")
        .ok()
        .map(|s| normalize_windows_path_for_prefix(&s));
    let user_profile = std::env::var("USERPROFILE")
        .ok()
        .map(|s| normalize_windows_path_for_prefix(&s));

    let blocked = [
        sys_root.clone(),
        format!(r"{sys_root}\system32"),
        format!(r"{sys_root}\syswow64"),
        format!(r"{sys_root}\system32\ime"),
        format!(r"{sys_root}\syswow64\ime"),
        format!(r"{sys_root}\system32\inputmethod"),
        format!(r"{sys_root}\syswow64\inputmethod"),
        r"c:\windows".to_string(),
        r"c:\windows\system32".to_string(),
        r"c:\windows\syswow64".to_string(),
        r"c:\windows\system32\ime".to_string(),
        r"c:\windows\syswow64\ime".to_string(),
        r"c:\windows\system32\inputmethod".to_string(),
        r"c:\program files".to_string(),
        r"c:\program files (x86)".to_string(),
        r"c:\programdata".to_string(),
    ];
    if blocked.iter().any(|b| trimmed == b.trim_end_matches('\\')) {
        return false;
    }
    for env_root in [local_app, roaming_app, user_profile].into_iter().flatten() {
        let env_t = env_root.trim_end_matches('\\');
        if trimmed == env_t {
            return false;
        }
        if let Some(sub) = trimmed.strip_prefix(&format!(r"{env_t}\")) {
            if !sub.contains('\\') && (sub == "programs" || sub == "microsoft") {
                return false;
            }
        }
    }
    true
}

pub(crate) fn extract_path_from_registry_command(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if let Some(after_quote) = trimmed.strip_prefix('"') {
        let end = after_quote.find('"')?;
        &after_quote[..end]
    } else {
        let lower = trimmed.to_ascii_lowercase();
        let mut cut = trimmed.len();
        for ext in [".exe", ".dll", ".ico"] {
            if let Some(pos) = lower.find(ext) {
                let end = pos + ext.len();
                let next = trimmed.as_bytes().get(end).copied();
                if next.is_none() || matches!(next, Some(b' ' | b'\t' | b',')) {
                    cut = cut.min(end);
                }
            }
        }
        trimmed[..cut].trim()
    };
    let candidate = if let Some((left, right)) = candidate.rsplit_once(',') {
        if right.trim().parse::<i32>().is_ok() {
            left.trim()
        } else {
            candidate
        }
    } else {
        candidate
    };
    let expanded = expand_env_vars_in_path(candidate);
    if expanded.is_empty() {
        None
    } else {
        Some(expanded)
    }
}

pub(crate) fn uninstall_display_name_matches_ime(ime_desc: &str, display_name: &str) -> bool {
    let desc = ime_desc.trim().to_ascii_lowercase();
    let disp = display_name.trim().to_ascii_lowercase();
    if desc.is_empty()
        || disp.is_empty()
        || desc == "中文输入法"
        || desc == "input method"
        || desc.chars().count() < 2
    {
        return false;
    }
    // Critical guard: e.g. "豆包输入法" must never match "豆包" desktop app.
    if disp.chars().count() < desc.chars().count() {
        return false;
    }
    if disp == desc {
        return true;
    }
    if let Some(rest) = disp.strip_prefix(&desc) {
        if let Some(ch) = rest.chars().next() {
            if ch.is_whitespace() || matches!(ch, '-' | '_' | '(' | '/' | 'v') || ch.is_ascii_digit()
            {
                return true;
            }
        }
    }
    let tokens: Vec<&str> = desc
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '(' | ')' | '/'))
        .filter(|t| !t.is_empty() && *t != "ime" && *t != "输入法")
        .collect();
    if tokens.len() >= 2 && tokens.iter().all(|t| disp.contains(t)) {
        return true;
    }
    false
}

pub(crate) fn classify_ime_exe_kill_priority(exe_name: &str) -> u8 {
    let lower = exe_name.trim().to_ascii_lowercase();
    if lower.contains("watchdog")
        || lower.contains("guard")
        || lower.contains("bootstrap")
        || lower.contains("monitor")
    {
        0
    } else if lower.contains("service")
        || lower.contains("server")
        || lower.contains("daemon")
        || lower.contains("ime")
        || lower.contains("tray")
    {
        1
    } else {
        2
    }
}

pub(crate) fn is_excluded_ime_kill_exe(exe_name: &str) -> bool {
    let lower = exe_name.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower == "batten.exe"
        || lower == "fluentbar.exe"
        || lower.starts_with("unins")
        || lower.contains("uninst")
        || lower.contains("setup")
        || lower.contains("installer")
        || lower.contains("settings")
}

pub(crate) fn is_excluded_ime_relaunch_exe(exe_name: &str) -> bool {
    let lower = exe_name.trim().to_ascii_lowercase();
    is_excluded_ime_kill_exe(&lower)
        || lower.starts_with('.')
        || lower.contains("config")
        || lower.contains("update")
        || lower.contains("updater")
        || lower.contains("crash")
        || lower.contains("handler")
        || lower.contains("webview")
        || lower.contains("notification")
        || lower.contains("dictionary")
        || lower.contains("dict")
        || lower.contains("clipboard")
        || lower.contains("panel")
        || lower.contains("emoji")
        || lower.contains("handwriting")
        || lower.contains("keyboard")
        || lower.contains("holder")
}

fn exe_file_name_from_path(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string()
}

pub(crate) fn select_ime_relaunch_target(
    killed_exes: &[String],
    discovered_exes: &[String],
    preferred_server_paths: &[String],
) -> Option<String> {
    let can_launch = |p: &str| {
        let name = exe_file_name_from_path(p);
        !name.is_empty() && !is_excluded_ime_relaunch_exe(&name)
    };
    // 1. Killed watchdog/bootstrap (e.g. ImeWatchdog.exe)
    if let Some(p) = killed_exes
        .iter()
        .find(|p| can_launch(p) && classify_ime_exe_kill_priority(&exe_file_name_from_path(p)) == 0)
    {
        return Some(p.clone());
    }
    // 2. Discovered watchdog/bootstrap even if it had crashed earlier
    if let Some(p) = discovered_exes
        .iter()
        .find(|p| can_launch(p) && classify_ime_exe_kill_priority(&exe_file_name_from_path(p)) == 0)
    {
        return Some(p.clone());
    }
    // 3. Killed server/service (e.g. qingjian-server.exe)
    if let Some(p) = killed_exes
        .iter()
        .find(|p| can_launch(p) && classify_ime_exe_kill_priority(&exe_file_name_from_path(p)) == 1)
    {
        return Some(p.clone());
    }
    // 4. Registry-configured preferred server path
    if let Some(p) = preferred_server_paths.iter().find(|p| can_launch(p)) {
        return Some(p.clone());
    }
    // 5. Discovered server/service even if it had crashed earlier
    if let Some(p) = discovered_exes
        .iter()
        .find(|p| can_launch(p) && classify_ime_exe_kill_priority(&exe_file_name_from_path(p)) == 1)
    {
        return Some(p.clone());
    }
    // 6. Any remaining killed non-excluded exe
    killed_exes.iter().find(|p| can_launch(p)).cloned()
}

fn read_reg_string_value(root: HKEY, sub: &str, value_name: Option<&str>) -> Option<String> {
    let sub_w = to_wide(sub);
    let val_w = value_name.map(to_wide);
    unsafe {
        let mut hkey = Default::default();
        if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut buf = [0u16; 520];
        let mut sz = (buf.len() * 2) as u32;
        let mut ty = REG_SZ;
        let ok = RegQueryValueExW(
            hkey,
            val_w.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && (ty == REG_SZ || ty == REG_EXPAND_SZ) && sz >= 2 {
            let max_chars = ((sz as usize) / 2).min(buf.len());
            let len = buf[..max_chars]
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(max_chars);
            let s = expand_env_vars_in_path(&String::from_utf16_lossy(&buf[..len]));
            (!s.trim().is_empty()).then(|| s.trim().to_string())
        } else {
            None
        }
    }
}

fn push_unique_dir(dirs: &mut Vec<String>, seen: &mut HashSet<String>, raw: &str) {
    let expanded = expand_env_vars_in_path(raw);
    if !is_safe_ime_install_root(&expanded) {
        return;
    }
    let norm = normalize_windows_path_for_prefix(&expanded);
    if seen.insert(norm) {
        dirs.push(expanded);
    }
}

fn push_unique_path(paths: &mut Vec<String>, seen: &mut HashSet<String>, raw: &str) {
    let expanded = expand_env_vars_in_path(raw);
    if expanded.trim().is_empty() {
        return;
    }
    let norm = normalize_windows_path_for_prefix(&expanded);
    if seen.insert(norm) {
        paths.push(expanded);
    }
}

fn read_com_inproc_server_paths(clsid: &GUID) -> Vec<String> {
    if *clsid == GUID::zeroed() {
        return Vec::new();
    }
    let cs = guid_to_braced_str(clsid);
    let candidates = [
        (HKEY_LOCAL_MACHINE, format!("SOFTWARE\\Classes\\CLSID\\{cs}\\InprocServer32")),
        (
            HKEY_LOCAL_MACHINE,
            format!("SOFTWARE\\Classes\\WOW6432Node\\CLSID\\{cs}\\InprocServer32"),
        ),
        (HKEY_CURRENT_USER, format!("Software\\Classes\\CLSID\\{cs}\\InprocServer32")),
    ];
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (root, sub) in candidates {
        if let Some(raw) = read_reg_string_value(root, &sub, None) {
            let path = extract_path_from_registry_command(&raw).unwrap_or(raw);
            push_unique_path(&mut out, &mut seen, &path);
        }
    }
    out
}

fn scan_uninstall_roots_for_ime(ime_desc: &str) -> Vec<String> {
    let roots = [
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
    ];
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (hive, path) in roots {
        for sub in enum_reg_subkeys(hive, path) {
            let full = format!("{path}\\{sub}");
            let Some(disp) = read_reg_string_value(hive, &full, Some("DisplayName")) else {
                continue;
            };
            if !uninstall_display_name_matches_ime(ime_desc, &disp) {
                continue;
            }
            if let Some(loc) = read_reg_string_value(hive, &full, Some("InstallLocation")) {
                push_unique_dir(&mut out, &mut seen, &loc);
            }
            for val in ["UninstallString", "DisplayIcon"] {
                if let Some(cmd) = read_reg_string_value(hive, &full, Some(val)) {
                    if let Some(exe_path) = extract_path_from_registry_command(&cmd) {
                        if let Some(parent) = Path::new(&exe_path).parent().and_then(|p| p.to_str()) {
                            push_unique_dir(&mut out, &mut seen, parent);
                        }
                    }
                }
            }
        }
    }
    out
}

struct ImeDiscoveryResult {
    install_roots: Vec<String>,
    version_dirs: Vec<String>,
    preferred_servers: Vec<String>,
    inproc_paths: Vec<String>,
}

fn discover_ime_install_info(prof: &ImeProfileInfo) -> ImeDiscoveryResult {
    let mut install_roots = Vec::new();
    let mut seen_roots = HashSet::new();
    let mut version_dirs = Vec::new();
    let mut seen_vdirs = HashSet::new();
    let mut preferred_servers = Vec::new();
    let mut seen_servers = HashSet::new();

    let inproc_paths = read_com_inproc_server_paths(&prof.clsid);
    for p in &inproc_paths {
        if let Some(parent) = Path::new(p).parent().and_then(|d| d.to_str()) {
            push_unique_dir(&mut install_roots, &mut seen_roots, parent);
        }
    }
    if !prof.icon_file.trim().is_empty() {
        if let Some(icon_p) = extract_path_from_registry_command(&prof.icon_file) {
            if let Some(parent) = Path::new(&icon_p).parent().and_then(|d| d.to_str()) {
                push_unique_dir(&mut install_roots, &mut seen_roots, parent);
            }
        }
    }
    for root in scan_uninstall_roots_for_ime(&prof.description) {
        push_unique_dir(&mut install_roots, &mut seen_roots, &root);
    }

    let desc_l = prof.description.to_ascii_lowercase();
    let clsid_s = guid_to_braced_str(&prof.clsid).to_ascii_uppercase();
    let inproc_l = inproc_paths.join(";").to_ascii_lowercase();

    // Doubao IME (`tsf-oime.dll` / `{9D2B2E2B-...}`)
    if clsid_s == "{9D2B2E2B-3C93-4D2F-9D35-6EEB85F0D2B0}"
        || inproc_l.contains("tsf-oime")
        || desc_l.contains("豆包")
        || desc_l.contains("doubao")
    {
        if let Some(vdir) =
            read_reg_string_value(HKEY_LOCAL_MACHINE, "SOFTWARE\\DoubaoIme", Some("VersionDir"))
        {
            push_unique_dir(&mut version_dirs, &mut seen_vdirs, &vdir);
            push_unique_dir(&mut install_roots, &mut seen_roots, &vdir);
            if let Some(root) = Path::new(&vdir)
                .parent()
                .and_then(|p| p.parent())
                .and_then(|p| p.to_str())
            {
                push_unique_dir(&mut install_roots, &mut seen_roots, root);
            }
        }
    }

    // Metasequoia IME
    if clsid_s == "{E3062E9A-D834-4637-8958-ED8CFA427D01}"
        || inproc_l.contains("metasequoia")
        || desc_l.contains("metasequoia")
        || desc_l.contains("水杉")
    {
        if let Some(srv) = read_reg_string_value(
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Metasequoia\\MetasequoiaIME",
            Some("ServerPath"),
        ) {
            push_unique_path(&mut preferred_servers, &mut seen_servers, &srv);
            if let Some(parent) = Path::new(&srv).parent() {
                if let Some(ps) = parent.to_str() {
                    push_unique_dir(&mut install_roots, &mut seen_roots, ps);
                }
                if let Some(gp) = parent.parent().and_then(|p| p.to_str()) {
                    push_unique_dir(&mut install_roots, &mut seen_roots, gp);
                }
            }
        }
    }

    // Rime / Weasel
    if inproc_l.contains("weasel") || desc_l.contains("weasel") || desc_l.contains("小狼毫") || desc_l.contains("rime") {
        for (hive, sub) in [
            (HKEY_LOCAL_MACHINE, "SOFTWARE\\Rime\\Weasel"),
            (HKEY_LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\Rime\\Weasel"),
            (HKEY_CURRENT_USER, "Software\\Rime\\Weasel"),
        ] {
            if let Some(root) = read_reg_string_value(hive, sub, Some("WeaselRoot")) {
                push_unique_dir(&mut install_roots, &mut seen_roots, &root);
            }
        }
    }

    // Other common third-party IMEs (Sogou / Baidu / QQ / WeType)
    let vendor_keys: &[(&str, &str, &str)] = &[
        ("sogou", "SOFTWARE\\SogouInput", "InstallDir"),
        ("搜狗", "SOFTWARE\\SogouInput", "InstallDir"),
        ("baidu", "SOFTWARE\\Baidu\\BaiduPinyin", "InstallDir"),
        ("百度", "SOFTWARE\\Baidu\\BaiduPinyin", "InstallDir"),
        ("qq", "SOFTWARE\\Tencent\\QQPinyin", "InstallDir"),
        ("wetype", "SOFTWARE\\Tencent\\WeType", "InstallDir"),
        ("微信", "SOFTWARE\\Tencent\\WeType", "InstallDir"),
    ];
    for (kw, sub, val) in vendor_keys {
        if desc_l.contains(kw) || inproc_l.contains(kw) {
            for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
                if let Some(dir) = read_reg_string_value(hive, sub, Some(val)) {
                    push_unique_dir(&mut install_roots, &mut seen_roots, &dir);
                }
            }
        }
    }

    // Collapse nested roots if a parent safe root (e.g. C:\Program Files\DoubaoIME) is already present,
    // keeping version_dirs intact for exe scanning.
    let mut collapsed = Vec::new();
    for r in &install_roots {
        let covered_by_parent = install_roots.iter().any(|other| {
            normalize_windows_path_for_prefix(other) != normalize_windows_path_for_prefix(r)
                && is_path_under_dir(r, other)
        });
        if !covered_by_parent {
            collapsed.push(r.clone());
        }
    }
    if collapsed.is_empty() {
        collapsed = install_roots;
    }

    ImeDiscoveryResult {
        install_roots: collapsed,
        version_dirs,
        preferred_servers,
        inproc_paths,
    }
}

fn collect_exes_in_dir(dir: &Path, out: &mut Vec<String>, seen: &mut HashSet<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            if let Some(s) = path.to_str() {
                push_unique_path(out, seen, s);
            }
        }
    }
}

fn scan_ime_install_exes(install_roots: &[String], version_dirs: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for root in install_roots {
        let root_p = Path::new(root);
        if !root_p.is_dir() {
            continue;
        }
        collect_exes_in_dir(root_p, &mut out, &mut seen);
        if let Ok(rd) = std::fs::read_dir(root_p) {
            for entry in rd.flatten() {
                let sub = entry.path();
                if !sub.is_dir() {
                    continue;
                }
                let name = sub
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                // Skip `versions` folder here so old version binaries are never picked;
                // active VersionDir is scanned explicitly below.
                if name == "versions" {
                    continue;
                }
                collect_exes_in_dir(&sub, &mut out, &mut seen);
            }
        }
    }
    for vdir in version_dirs {
        let vp = Path::new(vdir);
        if vp.is_dir() {
            collect_exes_in_dir(vp, &mut out, &mut seen);
        }
    }
    out.sort_by(|a, b| {
        let pa = classify_ime_exe_kill_priority(&exe_file_name_from_path(a));
        let pb = classify_ime_exe_kill_priority(&exe_file_name_from_path(b));
        pa.cmp(&pb).then_with(|| a.cmp(b))
    });
    out
}

#[derive(Debug, Clone)]
struct SessionProcInfo {
    pid: u32,
    ppid: u32,
    exe_name: String,
    full_path: String,
}

fn snapshot_current_session_processes() -> Vec<SessionProcInfo> {
    let mut out = Vec::new();
    let self_pid = unsafe { GetCurrentProcessId() };
    let self_session = crate::native::compat::current_session_id();

    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    let Ok(snap) = snap else {
        return out;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut path_buf = [0u16; 520];
    if unsafe { Process32FirstW(snap, &mut entry) }.is_ok() {
        loop {
            let pid = entry.th32ProcessID;
            if pid != 0 && pid != self_pid {
                let same_session = match self_session {
                    Some(ss) => crate::native::compat::process_session_id(pid) == Some(ss),
                    None => true,
                };
                if same_session {
                    let name_len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let exe_name = String::from_utf16_lossy(&entry.szExeFile[..name_len]);
                    let mut full_path = String::new();
                    unsafe {
                        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                            let mut len = path_buf.len() as u32;
                            if QueryFullProcessImageNameW(
                                h,
                                PROCESS_NAME_WIN32,
                                PWSTR(path_buf.as_mut_ptr()),
                                &mut len,
                            )
                            .is_ok()
                                && len > 0
                            {
                                full_path = String::from_utf16_lossy(&path_buf[..len as usize]);
                            }
                            let _ = CloseHandle(h);
                        }
                    }
                    out.push(SessionProcInfo {
                        pid,
                        ppid: entry.th32ParentProcessID,
                        exe_name,
                        full_path,
                    });
                }
            }
            if unsafe { Process32NextW(snap, &mut entry) }.is_err() {
                break;
            }
        }
    }
    unsafe {
        let _ = CloseHandle(snap);
    }
    out
}

fn collect_matching_ime_processes(
    procs: &[SessionProcInfo],
    install_roots: &[String],
) -> Vec<SessionProcInfo> {
    let mut selected_pids: HashSet<u32> = HashSet::new();
    for p in procs {
        if is_excluded_ime_kill_exe(&p.exe_name) {
            continue;
        }
        if !p.full_path.is_empty() && install_roots.iter().any(|r| is_path_under_dir(&p.full_path, r))
        {
            selected_pids.insert(p.pid);
        }
    }
    // Transitive closure over parent-child links so UIAccess children (e.g. ImeService.exe under ImeWatchdog.exe)
    // are always included even when QueryFullProcessImageNameW returns empty.
    loop {
        let mut added = false;
        for p in procs {
            if !selected_pids.contains(&p.pid)
                && p.ppid != 0
                && selected_pids.contains(&p.ppid)
                && !is_excluded_ime_kill_exe(&p.exe_name)
            {
                selected_pids.insert(p.pid);
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    let mut matched: Vec<SessionProcInfo> = procs
        .iter()
        .filter(|p| selected_pids.contains(&p.pid))
        .cloned()
        .collect();
    matched.sort_by(|a, b| {
        classify_ime_exe_kill_priority(&a.exe_name)
            .cmp(&classify_ime_exe_kill_priority(&b.exe_name))
            .then_with(|| a.pid.cmp(&b.pid))
    });
    matched
}

fn terminate_and_wait_processes(procs: &[SessionProcInfo], wait_budget: Duration) -> (usize, usize) {
    let mut killed = 0usize;
    let mut access_denied = 0usize;
    let mut wait_handles: Vec<HANDLE> = Vec::new();
    for p in procs {
        unsafe {
            match OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, p.pid) {
                Ok(h) => {
                    if TerminateProcess(h, 0).is_ok() {
                        killed += 1;
                        wait_handles.push(h);
                    } else {
                        let err = windows::core::Error::from_win32().code();
                        if err == HRESULT::from_win32(ERROR_ACCESS_DENIED.0) {
                            access_denied += 1;
                        }
                        let _ = CloseHandle(h);
                    }
                }
                Err(e) => {
                    if e.code() == HRESULT::from_win32(ERROR_ACCESS_DENIED.0) {
                        access_denied += 1;
                    }
                }
            }
        }
    }
    let deadline = Instant::now() + wait_budget;
    for h in wait_handles {
        let rem_ms = deadline
            .saturating_duration_since(Instant::now())
            .as_millis()
            .min(1500) as u32;
        if rem_ms > 0 {
            unsafe {
                let _ = WaitForSingleObject(h, rem_ms);
            }
        }
        unsafe {
            let _ = CloseHandle(h);
        }
    }
    (killed, access_denied)
}

fn is_windows_builtin_ime(prof: &ImeProfileInfo, inproc_paths: &[String]) -> bool {
    let sys_root = normalize_windows_path_for_prefix(
        &std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string()),
    );
    let clsid_s = guid_to_braced_str(&prof.clsid).to_ascii_uppercase();
    if matches!(
        clsid_s.as_str(),
        "{81D4E9C9-1D3B-41BC-9E6C-4B40BF79E35E}" // Microsoft Pinyin
            | "{6A498709-E00B-4C45-A018-8F9E4081AE40}" // Microsoft Wubi
            | "{531FDEBF-9B4C-4A43-A2AA-960E8FCDC732}" // Microsoft Bopomofo
            | "{B115690A-EA02-48D5-A231-E3578D2FDF80}" // Microsoft ChangJie
            | "{F3BA9077-6C7E-11D4-97FA-0080C882687E}" // Microsoft Quick
            | "{03B5835F-F03C-411B-9CE2-AA23E1171E36}" // Microsoft Japanese IME
            | "{A028AE76-01B1-46C2-99C4-ACD9858AE02F}" // Microsoft Korean IME
    ) {
        return true;
    }
    !inproc_paths.is_empty()
        && inproc_paths
            .iter()
            .all(|p| is_path_under_dir(p, &format!(r"{sys_root}\system32")) || is_path_under_dir(p, &format!(r"{sys_root}\syswow64")))
        && !inproc_paths.iter().any(|p| {
            let low = p.to_ascii_lowercase();
            low.contains("tsf-oime") || low.contains("metasequoia")
        })
}

fn builtin_ime_exe_names(lang_id: u16) -> &'static [&'static str] {
    match lang_id {
        0x0804 | 0x1004 => &["ChsIME.exe", "TextInputHost.exe"],
        0x0404 | 0x0C04 | 0x1404 => &["ChtIME.exe", "TextInputHost.exe"],
        0x0411 => &["IMJPUEX.exe", "TextInputHost.exe"],
        0x0412 => &["IMKRMIG.exe", "TextInputHost.exe"],
        _ => &["TextInputHost.exe"],
    }
}

fn ensure_ctfmon_running() -> Option<String> {
    let procs = snapshot_current_session_processes();
    if procs
        .iter()
        .any(|p| p.exe_name.eq_ignore_ascii_case("ctfmon.exe"))
    {
        return None;
    }
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let ctfmon = format!(r"{sys_root}\System32\ctfmon.exe");
    let dir = format!(r"{sys_root}\System32");
    if crate::native::shell_open_deelevated_hidden(&ctfmon, None, Some(&dir)) {
        Some(ctfmon)
    } else {
        None
    }
}

fn bounce_active_tsf_profile(prof: &ImeProfileInfo) -> bool {
    let enabled = enumerate_enabled_ime_profiles();
    let target_k = profile_identity_key(prof);
    if let Some(other) = enabled
        .iter()
        .find(|p| profile_identity_key(p) != target_k)
    {
        let _ = activate_ime_profile(other);
        std::thread::sleep(Duration::from_millis(120));
    }
    activate_ime_profile(prof)
}

pub fn restart_ime_profile(prof: &ImeProfileInfo) -> ImeRestartOutcome {
    let Some(_guard) = ImeRestartGuard::try_acquire() else {
        return ImeRestartOutcome {
            busy: true,
            ..Default::default()
        };
    };
    let _com = ComStaInitGuard::enter();

    let discovery = discover_ime_install_info(prof);
    let discovered_exes = scan_ime_install_exes(&discovery.install_roots, &discovery.version_dirs);
    let all_procs = snapshot_current_session_processes();
    let matched_procs = collect_matching_ime_processes(&all_procs, &discovery.install_roots);

    if !discovery.install_roots.is_empty()
        || !matched_procs.is_empty()
        || !discovered_exes.is_empty()
    {
        let (killed_count, access_denied_count) =
            terminate_and_wait_processes(&matched_procs, Duration::from_millis(1500));
        let killed_paths: Vec<String> = matched_procs
            .iter()
            .filter(|p| !p.full_path.is_empty())
            .map(|p| p.full_path.clone())
            .collect();
        let relaunch_exe = select_ime_relaunch_target(
            &killed_paths,
            &discovered_exes,
            &discovery.preferred_servers,
        );
        let mut launched_exe = None;
        if let Some(exe) = relaunch_exe {
            let dir = Path::new(&exe).parent().and_then(|p| p.to_str());
            if crate::native::shell_open_deelevated_hidden(&exe, None, dir) {
                launched_exe = Some(exe);
                let deadline = Instant::now() + Duration::from_millis(1000);
                while Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(100));
                    let now_procs = snapshot_current_session_processes();
                    if !collect_matching_ime_processes(&now_procs, &discovery.install_roots).is_empty() {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        let refreshed_tsf = if prof.is_active {
            bounce_active_tsf_profile(prof)
        } else {
            false
        };
        request_ime_refresh_async(None);
        let success = if access_denied_count > 0 && killed_count == 0 && launched_exe.is_none() {
            false
        } else {
            launched_exe.is_some() || killed_count > 0 || refreshed_tsf
        };
        return ImeRestartOutcome {
            success,
            killed_count,
            launched_exe,
            refreshed_tsf,
            access_denied_count,
            used_system_fallback: false,
            busy: false,
        };
    }

    if is_windows_builtin_ime(prof, &discovery.inproc_paths) {
        let names = builtin_ime_exe_names(prof.lang_id);
        let matched: Vec<SessionProcInfo> = all_procs
            .into_iter()
            .filter(|p| names.iter().any(|n| p.exe_name.eq_ignore_ascii_case(n)))
            .collect();
        let (killed_count, access_denied_count) =
            terminate_and_wait_processes(&matched, Duration::from_millis(1000));
        std::thread::sleep(Duration::from_millis(250));
        let launched_exe = ensure_ctfmon_running();
        let refreshed_tsf = if prof.is_active {
            bounce_active_tsf_profile(prof)
        } else {
            false
        };
        request_ime_refresh_async(None);
        let success = if access_denied_count > 0 && killed_count == 0 && launched_exe.is_none() {
            false
        } else {
            killed_count > 0 || launched_exe.is_some() || refreshed_tsf
        };
        return ImeRestartOutcome {
            success,
            killed_count,
            launched_exe,
            refreshed_tsf,
            access_denied_count,
            used_system_fallback: true,
            busy: false,
        };
    }

    let refreshed_tsf = if prof.is_active {
        bounce_active_tsf_profile(prof)
    } else {
        false
    };
    request_ime_refresh_async(None);
    ImeRestartOutcome {
        success: refreshed_tsf,
        refreshed_tsf,
        ..Default::default()
    }
}

pub fn restart_windows_text_input_service() -> ImeRestartOutcome {
    let Some(_guard) = ImeRestartGuard::try_acquire() else {
        return ImeRestartOutcome {
            busy: true,
            ..Default::default()
        };
    };
    let _com = ComStaInitGuard::enter();
    let targets = ["TextInputHost.exe", "ChsIME.exe", "ChtIME.exe", "ctfmon.exe"];
    let matched: Vec<SessionProcInfo> = snapshot_current_session_processes()
        .into_iter()
        .filter(|p| targets.iter().any(|t| p.exe_name.eq_ignore_ascii_case(t)))
        .collect();
    let (killed_count, access_denied_count) =
        terminate_and_wait_processes(&matched, Duration::from_millis(1000));
    std::thread::sleep(Duration::from_millis(250));
    let launched_exe = ensure_ctfmon_running();
    request_ime_refresh_async(None);
    let success = if access_denied_count > 0 && killed_count == 0 && launched_exe.is_none() {
        false
    } else {
        killed_count > 0 || launched_exe.is_some()
    };
    ImeRestartOutcome {
        success,
        killed_count,
        launched_exe,
        refreshed_tsf: false,
        access_denied_count,
        used_system_fallback: true,
        busy: false,
    }
}

pub fn format_ime_restart_feedback(desc: &str, outcome: &ImeRestartOutcome, zh: bool) -> (String, bool) {
    if outcome.busy {
        return (
            if zh {
                "正在重启输入法，请稍候...".to_string()
            } else {
                "IME restart is already in progress...".to_string()
            },
            false,
        );
    }
    if outcome.success {
        let mut msg = if let Some(ref exe) = outcome.launched_exe {
            let name = exe_file_name_from_path(exe);
            if zh {
                format!("已重启「{desc}」（已重拉 {name}）")
            } else {
                format!("Restarted {desc} (relaunched {name})")
            }
        } else if outcome.used_system_fallback {
            if zh {
                format!("已重置系统内置输入法「{desc}」")
            } else {
                format!("Reset system input method {desc}")
            }
        } else if zh {
            format!("已刷新「{desc}」输入法状态")
        } else {
            format!("Refreshed {desc}")
        };
        if outcome.access_denied_count > 0 {
            msg.push_str(&if zh {
                format!(
                    "（另有 {} 个受保护 UIAccess 进程无权限结束，请以管理员身份运行 Batten）",
                    outcome.access_denied_count
                )
            } else {
                format!(
                    " ({} protected UIAccess process(es) denied; run Batten as administrator)",
                    outcome.access_denied_count
                )
            });
            return (msg, true);
        }
        (msg, false)
    } else if outcome.access_denied_count > 0 {
        (
            if zh {
                format!("重启「{desc}」权限不足，请尝试以管理员身份运行 Batten 或点击下方「重启系统输入服务」")
            } else {
                format!("Access denied restarting {desc}; try running Batten as administrator or restart Input Service")
            },
            true,
        )
    } else {
        (
            if zh {
                format!("未找到「{desc}」的独立后台进程，可尝试下方「重启系统输入服务」")
            } else {
                format!("No standalone backend process found for {desc}; try Restart Input Service below")
            },
            true,
        )
    }
}

pub fn format_text_input_service_restart_feedback(
    outcome: &ImeRestartOutcome,
    zh: bool,
) -> (String, bool) {
    if outcome.busy {
        return (
            if zh {
                "正在重启系统输入服务，请稍候...".to_string()
            } else {
                "Input service restart is already in progress...".to_string()
            },
            false,
        );
    }
    if outcome.success {
        let mut msg = if zh {
            "已重启 Windows 系统输入服务 (ctfmon / TextInputHost)".to_string()
        } else {
            "Restarted Windows Text Input Service (ctfmon / TextInputHost)".to_string()
        };
        if outcome.access_denied_count > 0 {
            msg.push_str(&if zh {
                format!(
                    "（另有 {} 个受保护 UIAccess 进程无权限结束，请以管理员身份运行 Batten）",
                    outcome.access_denied_count
                )
            } else {
                format!(
                    " ({} protected UIAccess process(es) denied; run Batten as administrator)",
                    outcome.access_denied_count
                )
            });
            return (msg, true);
        }
        (msg, false)
    } else if outcome.access_denied_count > 0 {
        (
            if zh {
                "重启系统输入服务权限不足，请以管理员身份运行 Batten".to_string()
            } else {
                "Access denied restarting Windows Text Input Service; run Batten as administrator"
                    .to_string()
            },
            true,
        )
    } else {
        (
            if zh {
                "未能重置系统输入服务".to_string()
            } else {
                "Could not reset Windows Text Input Service".to_string()
            },
            true,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ime_watcher_done_wait_returns_immediately_after_completion() {
        let state = Arc::new(ImeWatcherRunState::new());
        drop(WatcherDoneGuard(Arc::clone(&state)));
        let started = std::time::Instant::now();
        assert!(state.wait_done_timeout(IME_WATCHER_STOP_TIMEOUT));
        assert!(started.elapsed() < Duration::from_millis(50));
    }

    #[test]
    fn ime_watcher_done_wait_times_out_without_resetting_the_old_stop_flag() {
        let old = ImeWatcherRunState::new();
        old.request_stop();
        let timeout = Duration::from_millis(40);
        let started = std::time::Instant::now();
        assert!(!old.wait_done_timeout(timeout));
        let elapsed = started.elapsed();
        assert!(elapsed >= timeout && elapsed < IME_WATCHER_STOP_TIMEOUT);
        assert!(!ImeWatcherRunState::new().is_stopped());
        assert!(old.is_stopped());
    }

    #[test]
    fn format_tip_profile_string_and_language_helpers_work() {
        let tip = ImeProfileInfo {
            description: "青简".to_string(),
            icon_file: String::new(),
            icon_index: 0,
            dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
            lang_id: 0x0804,
            clsid: GUID::from_u128(0x4FDCA82D_E923_49BF_9E75_BB906B93B8BB),
            guid_profile: GUID::from_u128(0x8119F8E0_CF81_423B_9189_C0D7374324B3),
            hkl: 0,
            is_active: true,
            enabled: true,
            is_default: false,
        };
        assert_eq!(
            format_tip_profile_string(&tip).as_deref(),
            Some("0804:{4FDCA82D-E923-49BF-9E75-BB906B93B8BB}{8119F8E0-CF81-423B-9189-C0D7374324B3}")
        );
        assert_eq!(ime_lang_badge(0x0804), "中");
        assert_eq!(ime_lang_badge(0x0409), "EN");
        assert_eq!(ime_lang_label(0x0804, true), "简体中文");
        assert_eq!(ime_lang_label(0x0409, false), "English (US)");

        let kbd = ImeProfileInfo {
            description: "US".to_string(),
            icon_file: String::new(),
            icon_index: 0,
            dw_profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
            lang_id: 0x0409,
            clsid: GUID::zeroed(),
            guid_profile: GUID::zeroed(),
            hkl: 0x0409_0409,
            is_active: false,
            enabled: true,
            is_default: false,
        };
        assert_eq!(
            format_tip_profile_string(&kbd).as_deref(),
            Some("0409:00000409")
        );
        assert_eq!(hkl_to_klid(0x0409_0409, 0x0409), "00000409");
        assert_eq!(hkl_to_klid(0x0409_0804, 0x0804), "00000409");
        assert_eq!(hkl_to_klid(0x0804_0804, 0x0804), "00000804");
        let zh_us_kbd = ImeProfileInfo {
            hkl: 0x0409_0804,
            lang_id: 0x0804,
            ..kbd.clone()
        };
        assert_eq!(
            format_tip_profile_string(&zh_us_kbd).as_deref(),
            Some("0804:00000409")
        );
    }

    #[test]
    fn sort_and_dedup_ime_profiles_merges_flags_and_orders_enabled_by_rank() {
        let c1 = GUID::from_u128(0x4FDCA82D_E923_49BF_9E75_BB906B93B8BB);
        let p1 = GUID::from_u128(0x8119F8E0_CF81_423B_9189_C0D7374324B3);
        let c2 = GUID::from_u128(0x9D2B2E2B_3C93_4D2F_9D35_6EEB85F0D2B0);
        let p2 = GUID::from_u128(0x2B4D4B3A_4D4F_4C0A_8E66_7F771A2B9C10);
        let c3 = GUID::from_u128(0xE3062E9A_D834_4637_8958_ED8CFA427D01);
        let p3 = GUID::from_u128(0x4D59B1B4_D503_44AE_9259_BAD9BB2778AB);

        let out = sort_and_dedup_ime_profiles(vec![
            (
                ImeProfileInfo {
                    description: "水杉".to_string(),
                    icon_file: String::new(),
                    icon_index: 0,
                    dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                    lang_id: 0x0804,
                    clsid: c3,
                    guid_profile: p3,
                    hkl: 0,
                    is_active: false,
                    enabled: false,
                    is_default: false,
                },
                None,
            ),
            (
                ImeProfileInfo {
                    description: "豆包".to_string(),
                    icon_file: "db.ico".to_string(),
                    icon_index: 0,
                    dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                    lang_id: 0x0804,
                    clsid: c2,
                    guid_profile: p2,
                    hkl: 0,
                    is_active: false,
                    enabled: true,
                    is_default: false,
                },
                Some(2),
            ),
            (
                ImeProfileInfo {
                    description: "青简".to_string(),
                    icon_file: String::new(),
                    icon_index: 0,
                    dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                    lang_id: 0x0804,
                    clsid: c1,
                    guid_profile: p1,
                    hkl: 0,
                    is_active: false,
                    enabled: false,
                    is_default: false,
                },
                None,
            ),
            (
                ImeProfileInfo {
                    description: "青简".to_string(),
                    icon_file: "qj.ico".to_string(),
                    icon_index: 0,
                    dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                    lang_id: 0x0804,
                    clsid: c1,
                    guid_profile: p1,
                    hkl: 0,
                    is_active: true,
                    enabled: true,
                    is_default: true,
                },
                Some(1),
            ),
        ]);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].description, "青简");
        assert!(out[0].enabled && out[0].is_active);
        assert_eq!(out[0].icon_file, "qj.ico");
        assert_eq!(out[1].description, "豆包");
        assert_eq!(out[2].description, "水杉");
        assert!(!out[2].enabled);
    }

    #[test]
    fn filter_ime_profiles_restricts_disabled_to_user_languages() {
        let mut allowed = HashSet::new();
        allowed.insert(0x0804);

        assert!(!should_include_ime_profile(0, false, &allowed));
        assert!(!should_include_ime_profile(0, true, &allowed));
        assert!(!should_include_ime_profile(0x045E, false, &allowed));
        assert!(!should_include_ime_profile(0x0439, false, &allowed));
        assert!(!should_include_ime_profile(0x0404, false, &allowed));

        assert!(should_include_ime_profile(0x0804, false, &allowed));
        assert!(should_include_ime_profile(0x0409, true, &allowed));
    }

    #[test]
    fn ime_mode_button_visibility_hides_pure_keyboards_and_shows_imes() {
        // Pure keyboard layouts (English US 0x0409 or Chinese US Keyboard 0x0804) never force a left mode icon.
        assert!(!should_show_ime_mode_button(false, false, 0x0409, TsfModeProbe::Unavailable));
        assert!(!should_show_ime_mode_button(false, false, 0x0409, TsfModeProbe::Absent));
        assert!(!should_show_ime_mode_button(false, false, 0x0804, TsfModeProbe::Unavailable));

        // CJK TSF IMEs (e.g. QingJian / Doubao / MS Pinyin) keep the mode button when Present or when TSF probe is Unavailable.
        assert!(should_show_ime_mode_button(true, true, 0x0804, TsfModeProbe::Present));
        assert!(should_show_ime_mode_button(true, true, 0x0804, TsfModeProbe::Unavailable));
        assert!(should_show_ime_mode_button(true, true, 0x0411, TsfModeProbe::Unavailable));
        assert!(should_show_ime_mode_button(true, true, 0x0412, TsfModeProbe::Unavailable));

        // Non-CJK TIP without GUID_LBI_INPUTMODE hides left mode button; explicit Present shows it.
        assert!(!should_show_ime_mode_button(true, false, 0x0409, TsfModeProbe::Absent));
        assert!(!should_show_ime_mode_button(true, false, 0x0409, TsfModeProbe::Unavailable));
        assert!(should_show_ime_mode_button(true, false, 0x0409, TsfModeProbe::Present));

        assert_eq!(ime_lang_short_code(0x0409), "EN");
        assert_eq!(ime_lang_short_code(0x0804), "ZH");
        assert_eq!(ime_lang_short_code(0x0411), "JP");
        assert_eq!(ime_lang_short_code(0x0412), "KO");
        assert_eq!(fallback_mode_label(0x0804, true), "中");
        assert_eq!(fallback_mode_label(0x0804, false), "英");
        assert_eq!(fallback_mode_label(0x0411, true), "あ");
        assert_eq!(fallback_mode_label(0x0412, true), "한");
    }

    #[test]
    fn ime_profile_order_stays_fixed_across_active_switches_and_supports_reordering() {
        let c_qj = GUID::from_u128(0x4FDCA82D_E923_49BF_9E75_BB906B93B8BB);
        let p_qj = GUID::from_u128(0x8119F8E0_CF81_423B_9189_C0D7374324B3);
        let c_db = GUID::from_u128(0x9D2B2E2B_3C93_4D2F_9D35_6EEB85F0D2B0);
        let p_db = GUID::from_u128(0x2B4D4B3A_4D4F_4C0A_8E66_7F771A2B9C10);

        let mk_items = |active_idx: usize| {
            vec![
                (
                    ImeProfileInfo {
                        description: "青简".to_string(),
                        icon_file: String::new(),
                        icon_index: 0,
                        dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                        lang_id: 0x0804,
                        clsid: c_qj,
                        guid_profile: p_qj,
                        hkl: 0,
                        is_active: active_idx == 0,
                        enabled: true,
                        is_default: false,
                    },
                    Some(1u32),
                ),
                (
                    ImeProfileInfo {
                        description: "豆包".to_string(),
                        icon_file: String::new(),
                        icon_index: 0,
                        dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                        lang_id: 0x0804,
                        clsid: c_db,
                        guid_profile: p_db,
                        hkl: 0,
                        is_active: active_idx == 1,
                        enabled: true,
                        is_default: false,
                    },
                    Some(2u32),
                ),
                (
                    ImeProfileInfo {
                        description: "English (US Keyboard)".to_string(),
                        icon_file: String::new(),
                        icon_index: 0,
                        dw_profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
                        lang_id: 0x0409,
                        clsid: GUID::zeroed(),
                        guid_profile: GUID::zeroed(),
                        hkl: 0x0409_0409,
                        is_active: active_idx == 2,
                        enabled: true,
                        is_default: false,
                    },
                    Some((1u32 << 16) | 1u32),
                ),
                (
                    ImeProfileInfo {
                        description: "微软拼音".to_string(),
                        icon_file: String::new(),
                        icon_index: 0,
                        dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                        lang_id: 0x0804,
                        clsid: GUID::from_u128(0x81D4E9C9_1D3B_41BC_9E6C_4B40BF79E35E),
                        guid_profile: GUID::from_u128(0xFA550B04_5AD7_411F_A5AC_CA038EC515D7),
                        hkl: 0,
                        is_active: false,
                        enabled: false,
                        is_default: false,
                    },
                    None,
                ),
            ]
        };

        let o0 = sort_and_dedup_ime_profiles(mk_items(0));
        let o1 = sort_and_dedup_ime_profiles(mk_items(1));
        let o2 = sort_and_dedup_ime_profiles(mk_items(2));
        let keys0: Vec<String> = o0.iter().map(ime_profile_order_key).collect();
        let keys1: Vec<String> = o1.iter().map(ime_profile_order_key).collect();
        let keys2: Vec<String> = o2.iter().map(ime_profile_order_key).collect();
        assert_eq!(keys0, keys1);
        assert_eq!(keys1, keys2);
        assert_eq!(o0[0].description, "青简");
        assert_eq!(o0[1].description, "豆包");
        assert_eq!(o0[2].description, "English (US Keyboard)");
        assert_eq!(o0[3].description, "微软拼音");

        // Move English (US Keyboard) up from index 2 -> 1
        assert!(move_ime_profile_in_order(&o0, &[], 0, -1).is_none());
        assert!(move_ime_profile_in_order(&o0, &[], 2, 1).is_none());
        assert!(move_ime_profile_in_order(&o0, &[], 3, -1).is_none());
        let saved_extra = vec!["kbd:0809:00000809".to_string()];
        let custom = move_ime_profile_in_order(&o0, &saved_extra, 2, -1).unwrap();
        assert!(custom.contains(&"kbd:0809:00000809".to_string()));

        let mut reordered = o2.clone();
        apply_custom_ime_order(&mut reordered, &custom);
        assert_eq!(reordered[0].description, "青简");
        assert_eq!(reordered[1].description, "English (US Keyboard)");
        assert_eq!(reordered[2].description, "豆包");
        assert_eq!(reordered[3].description, "微软拼音");
        assert!(!reordered[3].enabled);

        // Drag-reorder directly from index 2 -> 0 and 0 -> 2
        let drag_up = reorder_ime_profile_in_order(&reordered, &saved_extra, 2, 0).unwrap();
        assert!(drag_up.contains(&"kbd:0809:00000809".to_string()));
        let mut dragged = reordered.clone();
        apply_custom_ime_order(&mut dragged, &drag_up);
        assert_eq!(dragged[0].description, "豆包");
        assert_eq!(dragged[1].description, "青简");
        assert_eq!(dragged[2].description, "English (US Keyboard)");
        assert_eq!(dragged[3].description, "微软拼音");

        let drag_dn = reorder_ime_profile_in_order(&dragged, &drag_up, 0, 2).unwrap();
        apply_custom_ime_order(&mut dragged, &drag_dn);
        assert_eq!(dragged[0].description, "青简");
        assert_eq!(dragged[1].description, "English (US Keyboard)");
        assert_eq!(dragged[2].description, "豆包");
        assert!(reorder_ime_profile_in_order(&dragged, &drag_dn, 1, 1).is_none());
        assert!(reorder_ime_profile_in_order(&dragged, &drag_dn, 0, 3).is_none());
    }

    #[test]
    fn tsf_right_click_prefers_onclick_for_buttons_and_init_menu_for_pure_menus() {
        const TF_LBI_STYLE_SHOWNINTRAY: u32 = 0x0002;
        // Doubao uses TF_LBI_STYLE_BTN_MENU | TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_SHOWNINTRAY (0x30002)
        // on GUID_LBI_INPUTMODE to show its custom Acrylic icon menu in OnClick(TF_LBI_CLK_RIGHT).
        assert!(should_try_tsf_right_onclick_first(
            TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_BTN_MENU | TF_LBI_STYLE_SHOWNINTRAY,
            true
        ));
        assert!(should_try_tsf_right_onclick_first(TF_LBI_STYLE_BTN_BUTTON, true));
        // Pure dropdown menu items (even GUID_LBI_INPUTMODE) go straight to InitMenu first
        // so a no-op OnClick returning S_OK cannot swallow their context menu.
        assert!(!should_try_tsf_right_onclick_first(TF_LBI_STYLE_BTN_MENU, true));
        assert!(!should_try_tsf_right_onclick_first(TF_LBI_STYLE_BTN_MENU, false));
    }

    #[test]
    fn default_ime_override_normalization_and_matching_work() {
        assert_eq!(
            normalize_tip_profile_string(" 0x0409:0x00000409 ").as_deref(),
            Some("0409:00000409")
        );
        assert_eq!(
            normalize_tip_profile_string(
                "0804:{4fdca82d-e923-49bf-9e75-bb906b93b8bb}{8119f8e0-cf81-423b-9189-c0d7374324b3}"
            )
            .as_deref(),
            Some("0804:{4FDCA82D-E923-49BF-9E75-BB906B93B8BB}{8119F8E0-CF81-423B-9189-C0D7374324B3}")
        );
        assert!(normalize_tip_profile_string("invalid").is_none());

        let qj = ImeProfileInfo {
            description: "青简".to_string(),
            icon_file: String::new(),
            icon_index: 0,
            dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
            lang_id: 0x0804,
            clsid: GUID::from_u128(0x4FDCA82D_E923_49BF_9E75_BB906B93B8BB),
            guid_profile: GUID::from_u128(0x8119F8E0_CF81_423B_9189_C0D7374324B3),
            hkl: 0,
            is_active: false,
            enabled: true,
            is_default: false,
        };
        assert!(tip_profile_matches_override(
            &qj,
            "0804:{4fdca82d-e923-49bf-9e75-bb906b93b8bb}{8119f8e0-cf81-423b-9189-c0d7374324b3}"
        ));
        assert!(!tip_profile_matches_override(&qj, "0409:00000409"));

        let en_kbd = ImeProfileInfo {
            description: "English (US Keyboard)".to_string(),
            icon_file: String::new(),
            icon_index: 0,
            dw_profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
            lang_id: 0x0409,
            clsid: GUID::zeroed(),
            guid_profile: GUID::zeroed(),
            hkl: 0x0409_0409,
            is_active: false,
            enabled: true,
            is_default: false,
        };
        assert!(tip_profile_matches_override(&en_kbd, "0x0409:0x00000409"));
        assert!(!tip_profile_matches_override(&en_kbd, "0804:00000409"));
    }

    #[test]
    fn ime_watcher_wait_schedule_avoids_polling_when_hook_active() {
        assert_eq!(compute_ime_watcher_wait_ms(false, 0, false), INFINITE);
        assert_eq!(compute_ime_watcher_wait_ms(false, 1, true), INFINITE);
        assert_eq!(compute_ime_watcher_wait_ms(true, 1, true), 45);
        assert_eq!(compute_ime_watcher_wait_ms(true, 2, true), 120);
        // Zero periodic polling when keyboard hook is active and no follow-up pending
        assert_eq!(compute_ime_watcher_wait_ms(true, 0, true), INFINITE);
        // Gentle fallback poll only when keyboard hook is off
        assert_eq!(compute_ime_watcher_wait_ms(true, 0, false), 1200);
    }

    #[test]
    fn compute_toggled_ime_conversion_mode_keeps_ime_open_and_preserves_flags() {
        // Switching Zh -> En must keep IME open (need_open = false) and only clear IME_CMODE_NATIVE (0x1).
        assert_eq!(compute_toggled_ime_conversion_mode(true, 0x0409), (false, 0x0408));
        // Switching En -> Zh while open sets bit 0x1 without extra reopen.
        assert_eq!(compute_toggled_ime_conversion_mode(true, 0x0408), (false, 0x0409));
        // Switching Closed -> Zh requests open = true and sets bit 0x1.
        assert_eq!(compute_toggled_ime_conversion_mode(false, 0x0000), (true, 0x0001));
    }

    #[test]
    fn ime_watcher_freezes_on_tray_menus_and_chrome_but_allows_text_inputs() {
        assert!(should_freeze_ime_for_foreground(true, true, 320, 400, 0, "BattenTrayOverflow"));
        assert!(should_freeze_ime_for_foreground(true, true, 220, 320, 0, "BattenContextMenu"));
        assert!(!should_freeze_ime_for_foreground(true, true, 400, 40, 0, "BattenSearchEditHost"));
        assert!(!should_freeze_ime_for_foreground(true, true, 720, 640, 0, "BattenStartMenu"));
        assert!(!should_freeze_ime_for_foreground(true, true, 960, 700, 0, "FluentBarSettingsV3"));

        assert!(should_freeze_ime_for_foreground(false, true, 240, 300, 0, "#32768"));
        assert!(should_freeze_ime_for_foreground(false, false, 400, 300, 0, "TrayHostWindow"));
        assert!(should_freeze_ime_for_foreground(false, true, 0, 0, 0, "HiddenHelper"));
        assert!(should_freeze_ime_for_foreground(
            false,
            true,
            240,
            300,
            WS_EX_TOOLWINDOW.0,
            "Popup"
        ));
        assert!(!should_freeze_ime_for_foreground(
            false,
            true,
            1280,
            800,
            WS_EX_APPWINDOW.0,
            "Chrome_WidgetWin_1"
        ));
    }

    #[test]
    fn input_switch_abi_layout_matches_windows_contracts() {
        assert!(!input_switch_uses_sv2_abi(10, 19045));
        assert!(!input_switch_uses_sv2_abi(10, 22000));
        assert!(input_switch_uses_sv2_abi(10, 22621));
        assert!(input_switch_uses_sv2_abi(10, 26200));

        assert_eq!(std::mem::size_of::<InputSwitchProfileDataSv2>(), 0x70);
        assert_eq!(std::mem::size_of::<InputSwitchProfileDataLegacy>(), 0x68);
        assert_eq!(std::mem::size_of::<InputSwitchImeModeData>(), 0x28);

        assert_eq!(std::mem::offset_of!(InputSwitchProfileDataSv2, layout_name), 0x20);
        assert_eq!(std::mem::offset_of!(InputSwitchProfileDataSv2, is_ime), 0x2C);
        assert_eq!(
            std::mem::offset_of!(InputSwitchProfileDataSv2, font_size_adjustment),
            0x50
        );
        assert_eq!(
            std::mem::offset_of!(InputSwitchProfileDataSv2, ime_icon_file_name),
            0x60
        );
        assert_eq!(
            std::mem::offset_of!(InputSwitchProfileDataSv2, ime_icon_index),
            0x68
        );
    }

    #[test]
    fn input_switch_snapshot_matches_same_language_tips_accurately() {
        let mut profiles = vec![
            ImeProfileInfo {
                description: "青简".to_string(),
                icon_file: r"C:\ProgramData\Qingjian\qingjian.ico".to_string(),
                icon_index: 0,
                dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                lang_id: 0x0804,
                clsid: GUID::from_u128(0x4FDCA82D_E923_49BF_9E75_BB906B93B8BB),
                guid_profile: GUID::from_u128(0x8119F8E0_CF81_423B_9189_C0D7374324B3),
                hkl: 0,
                is_active: true,
                enabled: true,
                is_default: true,
            },
            ImeProfileInfo {
                description: "豆包输入法".to_string(),
                icon_file: r"C:\Windows\System32\tsf-oime.dll".to_string(),
                icon_index: 0,
                dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                lang_id: 0x0804,
                clsid: GUID::from_u128(0x9D2B2E2B_3C93_4D2F_9D35_6EEB85F0D2B0),
                guid_profile: GUID::from_u128(0x2B4D4B3A_4D4F_4C0A_8E66_7F771A2B9C10),
                hkl: 0,
                is_active: false,
                enabled: true,
                is_default: false,
            },
            ImeProfileInfo {
                description: "微软拼音".to_string(),
                icon_file: r"%SystemRoot%\System32\ime\imesc\imsc.ico".to_string(),
                icon_index: 0,
                dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
                lang_id: 0x0804,
                clsid: GUID::from_u128(0x81D4E9C9_1D3B_41BC_9E6C_4B40BF79E35E),
                guid_profile: GUID::from_u128(0xFA550B04_5AD7_411F_A5AC_CA038EC515D7),
                hkl: 0,
                is_active: false,
                enabled: true,
                is_default: false,
            },
            ImeProfileInfo {
                description: "English (US Keyboard)".to_string(),
                icon_file: String::new(),
                icon_index: 0,
                dw_profile_type: TF_PROFILETYPE_KEYBOARDLAYOUT,
                lang_id: 0x0409,
                clsid: GUID::zeroed(),
                guid_profile: GUID::zeroed(),
                hkl: 0x0409_0409,
                is_active: false,
                enabled: true,
                is_default: false,
            },
        ];

        let doubao_snap = InputSwitchSnapshot {
            hkl: 0,
            lang_id: bcp47_to_lang_id("zh-Hans-CN"),
            short_lang: "中文".to_string(),
            layout_name: "豆包输入法".to_string(),
            is_ime: true,
            bcp47: "zh-Hans-CN".to_string(),
            icon_file: r"C:\Windows\System32\tsf-oime.dll".to_string(),
            icon_index: 99,
        };
        assert!(doubao_snap.is_meaningful());
        assert!(apply_input_switch_active_profile(&mut profiles, &doubao_snap));
        assert!(!profiles[0].is_active);
        assert!(profiles[1].is_active);
        assert!(!profiles[2].is_active);
        assert!(!profiles[3].is_active);

        let qingjian_snap = InputSwitchSnapshot {
            hkl: 0,
            lang_id: bcp47_to_lang_id("zh-Hans-CN"),
            short_lang: "中文".to_string(),
            layout_name: "青简".to_string(),
            is_ime: true,
            bcp47: "zh-Hans-CN".to_string(),
            icon_file: String::new(),
            icon_index: 0,
        };
        assert!(qingjian_snap.is_meaningful());
        assert!(apply_input_switch_active_profile(&mut profiles, &qingjian_snap));
        assert!(profiles[0].is_active);
        assert!(!profiles[1].is_active);

        let mspy_localized_snap = InputSwitchSnapshot {
            hkl: 0,
            lang_id: bcp47_to_lang_id("zh-CN"),
            short_lang: "中文".to_string(),
            layout_name: "Microsoft Pinyin".to_string(),
            is_ime: true,
            bcp47: "zh-CN".to_string(),
            icon_file: format!(
                r"{}\System32\ime\imesc\imsc.ico",
                std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string())
            ),
            icon_index: 0,
        };
        assert!(apply_input_switch_active_profile(
            &mut profiles,
            &mspy_localized_snap
        ));
        assert!(profiles[2].is_active);

        let en_snap = InputSwitchSnapshot {
            hkl: 0x0409_0409,
            lang_id: 0x0409,
            short_lang: "ENG".to_string(),
            layout_name: "US".to_string(),
            is_ime: false,
            bcp47: "en-US".to_string(),
            icon_file: String::new(),
            icon_index: 0,
        };
        assert!(apply_input_switch_active_profile(&mut profiles, &en_snap));
        assert!(profiles[3].is_active);
    }

    #[test]
    fn input_switch_snapshot_ignores_empty_uninitialized_data() {
        let empty = InputSwitchSnapshot {
            hkl: 0x0409_0409,
            lang_id: 0x0409,
            short_lang: String::new(),
            layout_name: String::new(),
            is_ime: false,
            bcp47: String::new(),
            icon_file: String::new(),
            icon_index: 0,
        };
        assert!(!empty.is_meaningful());

        let zero_empty = InputSwitchSnapshot {
            hkl: 0,
            lang_id: 0,
            short_lang: String::new(),
            layout_name: String::new(),
            is_ime: false,
            bcp47: String::new(),
            icon_file: String::new(),
            icon_index: 0,
        };
        assert!(!zero_empty.is_meaningful());

        let tsf_zero_hkl = InputSwitchSnapshot {
            hkl: 0,
            lang_id: 0x0804,
            short_lang: "中文".to_string(),
            layout_name: "青简".to_string(),
            is_ime: true,
            bcp47: "zh-Hans-CN".to_string(),
            icon_file: String::new(),
            icon_index: 0,
        };
        assert!(tsf_zero_hkl.is_meaningful());
    }

    #[test]
    fn bcp47_to_lang_id_and_env_path_expansion_work() {
        assert_eq!(bcp47_to_lang_id("zh-Hans-CN"), 0x0804);
        assert_eq!(bcp47_to_lang_id("en-US"), 0x0409);
        assert_eq!(bcp47_to_lang_id("ja-JP"), 0x0411);
        assert_eq!(bcp47_to_lang_id(""), 0);

        let sysroot = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        assert_eq!(
            expand_env_vars_in_path(r"%SystemRoot%\System32\imsc.ico"),
            format!(r"{sysroot}\System32\imsc.ico")
        );
        assert_eq!(
            expand_env_vars_in_path(r"C:\ProgramData\Qingjian\qingjian.ico"),
            r"C:\ProgramData\Qingjian\qingjian.ico"
        );
    }

    #[test]
    fn input_switch_mode_glyph_and_tooltip_fallback_infers_native_mode() {
        let en_glyph = InputSwitchModeSnapshot {
            tooltip: String::new(),
            disabled: false,
            hidden: false,
            glyph: "\u{E97E}".to_string(),
            has_icon: false,
        };
        assert_eq!(infer_native_mode_from_input_switch_mode(&en_glyph), Some(false));

        let ja_glyph = InputSwitchModeSnapshot {
            tooltip: String::new(),
            disabled: false,
            hidden: false,
            glyph: "\u{E986}".to_string(),
            has_icon: false,
        };
        assert_eq!(infer_native_mode_from_input_switch_mode(&ja_glyph), Some(true));

        let zh_tooltip = InputSwitchModeSnapshot {
            tooltip: "中文模式".to_string(),
            disabled: false,
            hidden: false,
            glyph: String::new(),
            has_icon: true,
        };
        assert_eq!(infer_native_mode_from_input_switch_mode(&zh_tooltip), Some(true));

        let ambiguous_tooltip = InputSwitchModeSnapshot {
            tooltip: "中/英文切换".to_string(),
            disabled: false,
            hidden: false,
            glyph: String::new(),
            has_icon: true,
        };
        assert_eq!(
            infer_native_mode_from_input_switch_mode(&ambiguous_tooltip),
            None
        );
    }

    fn mk_test_tip(desc: &str, clsid_u128: u128, prof_u128: u128) -> ImeProfileInfo {
        ImeProfileInfo {
            description: desc.to_string(),
            icon_file: String::new(),
            icon_index: 0,
            dw_profile_type: TF_PROFILETYPE_INPUTPROCESSOR,
            lang_id: 0x0804,
            clsid: GUID::from_u128(clsid_u128),
            guid_profile: GUID::from_u128(prof_u128),
            hkl: 0,
            is_active: false,
            enabled: true,
            is_default: false,
        }
    }

    #[test]
    fn win_space_hidden_filter_and_toggle_preserve_fallback() {
        let qj = mk_test_tip(
            "青简",
            0x4FDCA82D_E923_49BF_9E75_BB906B93B8BB,
            0x8119F8E0_CF81_423B_9189_C0D7374324B3,
        );
        let db = mk_test_tip(
            "豆包输入法",
            0x9D2B2E2B_3C93_4D2F_9D35_6EEB85F0D2B0,
            0x2B4D4B3A_4D4F_4C0A_8E66_7F771A2B9C10,
        );
        let mut hidden = Vec::new();
        assert!(!is_ime_hidden_in_win_space(&db, &hidden));
        assert!(set_ime_hidden_in_win_space(&mut hidden, &db, true));
        assert!(!set_ime_hidden_in_win_space(&mut hidden, &db, true));
        assert!(is_ime_hidden_in_win_space(&db, &hidden));
        assert!(!is_ime_hidden_in_win_space(&qj, &hidden));

        let filtered = filter_win_space_ime_profiles(vec![qj.clone(), db.clone()], &hidden);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].description, "青简");

        // Fallback when all profiles are marked hidden: never return empty list.
        let mut hidden_all = hidden.clone();
        assert!(set_ime_hidden_in_win_space(&mut hidden_all, &qj, true));
        let fallback = filter_win_space_ime_profiles(vec![qj.clone(), db.clone()], &hidden_all);
        assert_eq!(fallback.len(), 2);

        assert!(set_ime_hidden_in_win_space(&mut hidden, &db, false));
        assert!(hidden.is_empty());
    }

    #[test]
    fn ime_restart_path_and_uninstall_matching_guards_false_positives() {
        // Critical: "豆包输入法" must NOT match the "豆包" desktop app, and must match "豆包输入法".
        assert!(!uninstall_display_name_matches_ime("豆包输入法", "豆包"));
        assert!(uninstall_display_name_matches_ime("豆包输入法", "豆包输入法"));
        assert!(uninstall_display_name_matches_ime("青简", "青简 0.4.1"));
        assert!(uninstall_display_name_matches_ime(
            "Metasequoia 水杉输入法",
            "Metasequoia IME 水杉输入法"
        ));
        assert!(!uninstall_display_name_matches_ime("中文输入法", "中文输入法"));

        // Boundary check: C:\Program Files\Doubao must not match DoubaoIME.
        assert!(!is_path_under_dir(
            r"C:\Program Files\DoubaoIME\bootstrap\ImeWatchdog.exe",
            r"C:\Program Files\Doubao"
        ));
        assert!(is_path_under_dir(
            r"C:/Program Files/DoubaoIME/bootstrap/ImeWatchdog.exe",
            r"C:\Program Files\DoubaoIME\"
        ));

        // Safe root guards.
        assert!(!is_safe_ime_install_root(r"C:\Windows\System32"));
        assert!(!is_safe_ime_install_root(r"C:\Windows\System32\IME"));
        assert!(!is_safe_ime_install_root(r"C:\Program Files"));
        assert!(is_safe_ime_install_root(r"C:\Program Files\Qingjian"));
        assert!(is_safe_ime_install_root(r"C:\Program Files\DoubaoIME"));

        assert_eq!(
            extract_path_from_registry_command(r#""C:\Program Files\DoubaoIME\unins000.exe" /VERYSILENT"#).as_deref(),
            Some(r"C:\Program Files\DoubaoIME\unins000.exe")
        );
        assert_eq!(
            extract_path_from_registry_command(r#"C:\Program Files\Qingjian\qingjian.ico,0"#).as_deref(),
            Some(r"C:\Program Files\Qingjian\qingjian.ico")
        );

        // Kill priority and relaunch selection.
        assert_eq!(classify_ime_exe_kill_priority("ImeWatchdog.exe"), 0);
        assert_eq!(classify_ime_exe_kill_priority("qingjian-server.exe"), 1);
        assert_eq!(classify_ime_exe_kill_priority("parfait_crash_handler.exe"), 2);
        assert!(is_excluded_ime_relaunch_exe("unins000.exe"));
        assert!(is_excluded_ime_relaunch_exe("parfait_crash_handler.exe"));
        assert!(is_excluded_ime_relaunch_exe("qingjian-settings.exe"));

        // Watchdog preferred over service.
        let picked_db = select_ime_relaunch_target(
            &[
                r"C:\Program Files\DoubaoIME\versions\v1.1.3.7\ImeService.exe".to_string(),
                r"C:\Program Files\DoubaoIME\bootstrap\ImeWatchdog.exe".to_string(),
            ],
            &[],
            &[],
        );
        assert_eq!(
            picked_db.as_deref(),
            Some(r"C:\Program Files\DoubaoIME\bootstrap\ImeWatchdog.exe")
        );

        // Crashed server fallback from discovered exes.
        let picked_qj = select_ime_relaunch_target(
            &[],
            &[
                r"C:\Program Files\Qingjian\qingjian-settings.exe".to_string(),
                r"C:\Program Files\Qingjian\qingjian-server.exe".to_string(),
            ],
            &[],
        );
        assert_eq!(
            picked_qj.as_deref(),
            Some(r"C:\Program Files\Qingjian\qingjian-server.exe")
        );
    }

    #[test]
    fn ime_restart_feedback_flags_partial_access_denied() {
        let clean = ImeRestartOutcome {
            success: true,
            killed_count: 2,
            launched_exe: Some(r"C:\Program Files\DoubaoIME\bootstrap\ImeWatchdog.exe".to_string()),
            ..Default::default()
        };
        let (msg_zh, err_zh) = format_ime_restart_feedback("豆包输入法", &clean, true);
        assert!(!err_zh);
        assert!(msg_zh.contains("ImeWatchdog.exe"));

        let partial = ImeRestartOutcome {
            success: true,
            killed_count: 1,
            launched_exe: Some(r"C:\Program Files\DoubaoIME\bootstrap\ImeWatchdog.exe".to_string()),
            access_denied_count: 1,
            ..Default::default()
        };
        let (p_zh, p_err_zh) = format_ime_restart_feedback("豆包输入法", &partial, true);
        assert!(p_err_zh);
        assert!(p_zh.contains("UIAccess"));

        let (svc_msg, svc_err) = format_text_input_service_restart_feedback(&partial, false);
        assert!(svc_err);
        assert!(svc_msg.contains("UIAccess"));
    }
}
