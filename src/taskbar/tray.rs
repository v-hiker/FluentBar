use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, BOOL, COLORREF, ERROR_SUCCESS, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_OBJECT_0, WPARAM,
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
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, ABE_BOTTOM, ABE_TOP, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyWindow, EnumWindows, FindWindowW, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetGUIThreadInfo, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, KillTimer, LoadCursorW,
    PostMessageW, RegisterClassW, RegisterWindowMessageW, SendMessageTimeoutW, SendNotifyMessageW,
    SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, WindowFromPoint, ASFW_ANY, CREATESTRUCTW, CS_DBLCLKS, GUITHREADINFO, GUI_INMENUMODE,
    GUI_POPUPMENUMODE, GWLP_USERDATA, GWL_EXSTYLE, GWL_STYLE, GW_HWNDPREV, GW_OWNER, HICON,
    HTTRANSPARENT, HWND_BOTTOM, HWND_NOTOPMOST,
    HWND_TOPMOST, IDC_ARROW,
    LWA_ALPHA, MSGFLT_ALLOW, SET_WINDOW_POS_FLAGS, SMTO_ABORTIFHUNG, SWP_ASYNCWINDOWPOS,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, SW_SHOWNOACTIVATE, WA_INACTIVE, WM_ACTIVATE, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_CONTEXTMENU, WM_COPYDATA, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_EX_APPWINDOW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};

use crate::config::{BackdropMaterial, BarEdge, Config, TrayOverflowLayout};
use crate::i18n::{strings, Lang};
use crate::native::{
    apply_window_material, enter_wndproc_lock, find_lowest_protected_topmost_above,
    find_lowest_protected_topmost_above_except, monitor_bounds_for_rect, os_capabilities, to_wide,
    try_enter_wndproc_lock, MonitorDesc, WM_APP_TRAY_UPDATED,
};
use crate::render::motion::Spring;
use crate::render::{
    bgra_to_d2d_bitmap, draw_bitmap_alpha, draw_flyout_surface, draw_soft_shadow, draw_text,
    draw_text_layout, extract_hicon_premul_bgra, fill_round_rect, stroke_round_rect, DCompSurface,
    HitRect, RenderEngine, Rgba, ThemePalette,
};
use crate::taskbar::extract_d2d_icon;
use crate::taskbar::plugins::attached_drawings;

const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_APP_OVERFLOW_ACTION: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 21;

const NIM_ADD: u32 = 0x0000_0000;
const NIM_MODIFY: u32 = 0x0000_0001;
const NIM_DELETE: u32 = 0x0000_0002;
const NIM_SETVERSION: u32 = 0x0000_0004;

const NIF_MESSAGE: u32 = 0x0000_0001;
const NIF_ICON: u32 = 0x0000_0002;
const NIF_TIP: u32 = 0x0000_0004;
const NIF_STATE: u32 = 0x0000_0008;
const NIF_GUID: u32 = 0x0000_0020;
const NIF_SHOWTIP: u32 = 0x0000_0080;
const NIS_HIDDEN: u32 = 0x0000_0001;

const NIN_SELECT: isize = 0x0400;
pub const NIN_POPUPOPEN: u32 = 0x0406;
pub const NIN_POPUPCLOSE: u32 = 0x0407;

#[repr(C)]
#[derive(Clone, Copy)]
struct NotifyIconDataWire {
    cb_size: u32,
    hwnd: u32,
    u_id: u32,
    u_flags: u32,
    u_callback_message: u32,
    h_icon: u32,
    sz_tip: [u16; 128],
    dw_state: u32,
    dw_state_mask: u32,
    sz_info: [u16; 256],
    u_timeout_or_version: u32,
    sz_info_title: [u16; 64],
    dw_info_flags: u32,
    guid_item: [u8; 16],
    h_balloon_icon: u32,
}

#[repr(C)]
struct ShellTrayDataHeader {
    dw_unk: u32,
    dw_message: u32,
    nid: NotifyIconDataWire,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WinNotifyIconIdentifier {
    dw_magic: i32,
    dw_message: i32,
    cb_size: i32,
    dw_padding: i32,
    hwnd: u32,
    u_id: u32,
    guid_item: [u8; 16],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AppBarDataV2 {
    cb_size: i32,
    hwnd: u32,
    u_callback_message: u32,
    u_edge: u32,
    rc: RECT,
    l_param: i64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AppBarMsgDataV3 {
    abd: AppBarDataV2,
    dw_message: i32,
    dw_padding1: i32,
    h_shared_memory: i64,
    dw_source_process_id: i32,
    dw_padding3: i32,
}

#[derive(Clone)]
pub struct TrayPlacementState {
    pub bar_rect: RECT,
    pub bar_edge: u32,
    pub chevron_rect: RECT,
    pub auto_hide: bool,
    pub icon_rects: HashMap<String, RECT>,
}

impl Default for TrayPlacementState {
    fn default() -> Self {
        Self {
            bar_rect: RECT {
                left: 0,
                top: 2112,
                right: 3840,
                bottom: 2160,
            },
            bar_edge: ABE_BOTTOM,
            chevron_rect: RECT::default(),
            auto_hide: false,
            icon_rects: HashMap::new(),
        }
    }
}

#[inline]
fn make_lparam(x: i32, y: i32) -> isize {
    ((((y as i16) as u16 as usize) << 16) | ((x as i16) as u16 as usize)) as isize
}

#[derive(Debug, PartialEq, Eq)]
pub struct OwnedHicon(pub isize);

impl Drop for OwnedHicon {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                let _ = DestroyIcon(HICON(self.0 as *mut _));
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct TrayIconEntry {
    pub key: String,
    pub stable_id: String,
    pub owner_hwnd: isize,
    pub owner_pid: u32,
    pub u_id: u32,
    pub callback_msg: u32,
    pub hicon: isize,
    pub hicon_owner: Option<Arc<OwnedHicon>>,
    pub icon_pixels: Option<(u32, u32, Arc<Vec<u8>>)>,
    pub icon_rev: u64,
    pub tooltip: String,
    pub exe_name: String,
    pub exe_path: String,
    pub guid_str: String,
    pub hidden: bool,
    pub version: u32,
    pub show_standard_tip: bool,
}

#[inline]
pub fn should_show_standard_tooltip(entry: &TrayIconEntry) -> bool {
    entry.version < 4 || entry.show_standard_tip
}

#[derive(Clone)]
pub enum OverflowAction {
    Promote(String),
    RequestPinMenu {
        id: String,
        anchor: POINT,
    },
    PromoteAt {
        id: String,
        key: String,
        screen_x: i32,
        screen_y: i32,
        source_bar_idx: Option<usize>,
    },
    DragPromoteMove {
        id: String,
        key: String,
        hicon: isize,
        screen_x: i32,
        screen_y: i32,
        source_bar_idx: Option<usize>,
    },
    DragPromoteCancel,
    ReorderOverflow(Vec<(String, String)>),
    DragOutsideState(bool),
    HoverChanged(Option<(TrayIconEntry, RECT)>),
    VisibilityChanged,
}

#[derive(Clone, Default)]
pub struct NativePromotedMatch {
    pub exes: HashSet<String>,
    pub guids: HashSet<String>,
}

#[derive(Clone, Debug, Default)]
pub struct NativeTrayRecord {
    pub subkey: String,
    pub subkey_u64: Option<u64>,
    pub exe_path_lower: String,
    pub exe_name_lower: String,
    pub guid_norm: Option<String>,
    pub uid: Option<u32>,
    pub is_promoted: Option<bool>,
    pub order_idx: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct NativeTrayRegistryState {
    pub records: Vec<NativeTrayRecord>,
    pub ui_order_list: Vec<u64>,
}

const NOTIFY_ICON_SETTINGS_ROOT: &str = "Control Panel\\NotifyIconSettings";

struct TrayRegistryWatch {
    key: HKEY,
    event: HANDLE,
}

impl TrayRegistryWatch {
    fn new() -> Option<Self> {
        let name = to_wide(NOTIFY_ICON_SETTINGS_ROOT);
        unsafe {
            let mut key = HKEY::default();
            RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(name.as_ptr()), 0, KEY_NOTIFY, &mut key).ok().ok()?;
            let Ok(event) = CreateEventW(None, false, false, PCWSTR::null()) else {
                let _ = RegCloseKey(key);
                return None;
            };
            let watch = Self { key, event };
            watch.arm().then_some(watch)
        }
    }

    fn arm(&self) -> bool {
        unsafe {
            RegNotifyChangeKeyValue(self.key, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
                self.event, true) == ERROR_SUCCESS
        }
    }
}

impl Drop for TrayRegistryWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.key);
            let _ = CloseHandle(self.event);
        }
    }
}

fn normalize_guid_str(raw: &str) -> String {
    raw.trim()
        .trim_matches(|c| c == '{' || c == '}')
        .to_ascii_lowercase()
}

/// Filters out legacy Windows 11 shell tray GUIDs (`SndVolSSO.dll` volume, network, power, action center)
/// that Windows 11 moved exclusively to Quick Settings and hides from the tray overflow.
pub fn is_hidden_win11_shell_tray_guid(guid: &str, exe_path: &str, _tooltip: &str) -> bool {
    let g = normalize_guid_str(guid);
    if matches!(
        g.as_str(),
        "7820ae73-23e3-4229-82c1-e41cb67d5b9c"
            | "7820ae74-23e3-4229-82c1-e41cb67d5b9c"
            | "7820ae75-23e3-4229-82c1-e41cb67d5b9c"
            | "7820ae76-23e3-4229-82c1-e41cb67d5b9c"
    ) {
        return true;
    }
    let exe_l = exe_path.to_ascii_lowercase();
    exe_l.ends_with("sndvolsso.dll") || exe_l.ends_with("pnidui.dll") || exe_l.ends_with("batmeter.dll")
}

fn resolve_known_folder_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 38 && trimmed.starts_with('{') {
        if let Some(end) = trimmed.find('}') {
            let guid_part = &trimmed[..=end];
            let guid_w = to_wide(guid_part);
            unsafe {
                if let Ok(clsid) = CLSIDFromString(PCWSTR(guid_w.as_ptr())) {
                    if let Ok(base_pw) = SHGetKnownFolderPath(&clsid, KF_FLAG_DEFAULT, None) {
                        let base = base_pw.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(base_pw.0 as *const _));
                        if !base.is_empty() {
                            return format!("{base}{}", &trimmed[end + 1..]);
                        }
                    }
                }
            }
        }
    }
    trimmed.to_string()
}

fn format_guid_bytes(b: &[u8; 16]) -> String {
    if b == &[0u8; 16] {
        return String::new();
    }
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        d1, d2, d3, b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

pub fn load_native_tray_registry_state() -> NativeTrayRegistryState {
    let mut state = NativeTrayRegistryState::default();
    let root_w = to_wide(NOTIFY_ICON_SETTINGS_ROOT);
    unsafe {
        let mut hroot = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(root_w.as_ptr()), 0, KEY_READ, &mut hroot).is_err() {
            return state;
        }

        let mut order_map: HashMap<u64, usize> = HashMap::new();
        let k_order = to_wide("UIOrderList");
        let mut obuf = vec![0u8; 8192];
        let mut osz = obuf.len() as u32;
        let mut oty = REG_BINARY;
        if RegQueryValueExW(
            hroot,
            PCWSTR(k_order.as_ptr()),
            None,
            Some(&mut oty),
            Some(obuf.as_mut_ptr()),
            Some(&mut osz),
        )
        .is_ok()
            && oty == REG_BINARY
            && osz >= 8
        {
            for (idx, chunk) in obuf[..osz as usize].chunks_exact(8).enumerate() {
                let id = u64::from_le_bytes([
                    chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
                ]);
                state.ui_order_list.push(id);
                order_map.entry(id).or_insert(idx);
            }
        }

        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            if RegEnumKeyExW(
                hroot,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            idx += 1;
            let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let sub_w = to_wide(&sub_name);
            let mut hsub = Default::default();
            if RegOpenKeyExW(hroot, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hsub).is_ok() {
                let mut rec = NativeTrayRecord {
                    subkey_u64: sub_name.parse::<u64>().ok(),
                    subkey: sub_name,
                    order_idx: None,
                    ..Default::default()
                };
                if let Some(id_u64) = rec.subkey_u64 {
                    rec.order_idx = order_map.get(&id_u64).copied();
                }

                let k_prom = to_wide("IsPromoted");
                let mut val: u32 = 0;
                let mut vsz = std::mem::size_of::<u32>() as u32;
                let mut vty = REG_DWORD;
                if RegQueryValueExW(
                    hsub,
                    PCWSTR(k_prom.as_ptr()),
                    None,
                    Some(&mut vty),
                    Some(&mut val as *mut u32 as *mut u8),
                    Some(&mut vsz),
                )
                .is_ok()
                {
                    rec.is_promoted = Some(val != 0);
                }

                let k_uid = to_wide("UID");
                let mut uval: u32 = 0;
                let mut usz = std::mem::size_of::<u32>() as u32;
                let mut uty = REG_DWORD;
                if RegQueryValueExW(
                    hsub,
                    PCWSTR(k_uid.as_ptr()),
                    None,
                    Some(&mut uty),
                    Some(&mut uval as *mut u32 as *mut u8),
                    Some(&mut usz),
                )
                .is_ok()
                {
                    rec.uid = Some(uval);
                }

                let k_exe = to_wide("ExecutablePath");
                let mut pbuf = [0u16; 520];
                let mut psz = (pbuf.len() * 2) as u32;
                let mut pty = REG_SZ;
                if RegQueryValueExW(
                    hsub,
                    PCWSTR(k_exe.as_ptr()),
                    None,
                    Some(&mut pty),
                    Some(pbuf.as_mut_ptr() as *mut u8),
                    Some(&mut psz),
                )
                .is_ok()
                {
                    let slen = pbuf.iter().position(|&c| c == 0).unwrap_or(pbuf.len());
                    let full = resolve_known_folder_path(&String::from_utf16_lossy(&pbuf[..slen]));
                    rec.exe_path_lower = full.replace('/', "\\").to_ascii_lowercase();
                    rec.exe_name_lower = Path::new(&rec.exe_path_lower)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_string();
                }

                let k_guid = to_wide("IconGuid");
                let mut gbuf = [0u8; 128];
                let mut gsz = gbuf.len() as u32;
                let mut gty = REG_BINARY;
                if RegQueryValueExW(
                    hsub,
                    PCWSTR(k_guid.as_ptr()),
                    None,
                    Some(&mut gty),
                    Some(gbuf.as_mut_ptr()),
                    Some(&mut gsz),
                )
                .is_ok()
                {
                    if gty == REG_BINARY && gsz == 16 {
                        let mut arr = [0u8; 16];
                        arr.copy_from_slice(&gbuf[..16]);
                        let gs = format_guid_bytes(&arr);
                        if !gs.is_empty() {
                            rec.guid_norm = Some(gs);
                        }
                    } else if gty == REG_SZ && gsz >= 4 {
                        let u16_len = (gsz as usize / 2).min(64);
                        let sl = std::slice::from_raw_parts(gbuf.as_ptr() as *const u16, u16_len);
                        let slen = sl.iter().position(|&c| c == 0).unwrap_or(sl.len());
                        let s = normalize_guid_str(&String::from_utf16_lossy(&sl[..slen]));
                        if !s.is_empty() {
                            rec.guid_norm = Some(s);
                        }
                    }
                }

                if !rec.exe_path_lower.is_empty() || rec.guid_norm.is_some() {
                    state.records.push(rec);
                }
                let _ = RegCloseKey(hsub);
            }
        }
        let _ = RegCloseKey(hroot);
    }
    state
}

impl NativeTrayRegistryState {
    pub fn to_promoted_match(&self) -> NativePromotedMatch {
        let mut out = NativePromotedMatch::default();
        for rec in &self.records {
            if rec.is_promoted == Some(true) {
                if !rec.exe_name_lower.is_empty() {
                    out.exes.insert(rec.exe_name_lower.clone());
                }
                if let Some(g) = &rec.guid_norm {
                    out.guids.insert(g.clone());
                }
            }
        }
        out
    }

    pub fn match_entry(&self, ic: &TrayIconEntry) -> Option<&NativeTrayRecord> {
        let ic_guid = normalize_guid_str(&ic.guid_str);
        if !ic_guid.is_empty() {
            if let Some(r) = self
                .records
                .iter()
                .find(|r| r.guid_norm.as_deref() == Some(ic_guid.as_str()))
            {
                return Some(r);
            }
        }
        let ic_path = ic.exe_path.replace('/', "\\").to_ascii_lowercase();
        let ic_name = ic.exe_name.to_ascii_lowercase();
        if !ic_path.is_empty() {
            if let Some(r) = self
                .records
                .iter()
                .find(|r| r.exe_path_lower == ic_path && r.uid == Some(ic.u_id))
            {
                return Some(r);
            }
        }
        if !ic_name.is_empty() {
            if let Some(r) = self
                .records
                .iter()
                .find(|r| r.exe_name_lower == ic_name && r.uid == Some(ic.u_id))
            {
                return Some(r);
            }
        }
        if !ic_path.is_empty() {
            if let Some(r) = self
                .records
                .iter()
                .filter(|r| r.exe_path_lower == ic_path)
                .max_by_key(|r| r.is_promoted == Some(true))
            {
                return Some(r);
            }
        }
        if !ic_name.is_empty() && ic_name != "explorer.exe" {
            if let Some(r) = self
                .records
                .iter()
                .filter(|r| r.exe_name_lower == ic_name)
                .max_by_key(|r| r.is_promoted == Some(true))
            {
                return Some(r);
            }
        }
        None
    }

    pub fn matching_subkeys(&self, ic: &TrayIconEntry) -> Vec<&NativeTrayRecord> {
        let ic_guid = normalize_guid_str(&ic.guid_str);
        if !ic_guid.is_empty() {
            let hits: Vec<&NativeTrayRecord> = self
                .records
                .iter()
                .filter(|r| r.guid_norm.as_deref() == Some(ic_guid.as_str()))
                .collect();
            if !hits.is_empty() {
                return hits;
            }
        }
        let ic_path = ic.exe_path.replace('/', "\\").to_ascii_lowercase();
        let ic_name = ic.exe_name.to_ascii_lowercase();
        let by_path_uid: Vec<&NativeTrayRecord> = self
            .records
            .iter()
            .filter(|r| !ic_path.is_empty() && r.exe_path_lower == ic_path && r.uid == Some(ic.u_id))
            .collect();
        if !by_path_uid.is_empty() {
            return by_path_uid;
        }
        let by_path: Vec<&NativeTrayRecord> = self
            .records
            .iter()
            .filter(|r| !ic_path.is_empty() && r.exe_path_lower == ic_path)
            .collect();
        if !by_path.is_empty() {
            return by_path;
        }
        if !ic_name.is_empty() && ic_name != "explorer.exe" {
            return self
                .records
                .iter()
                .filter(|r| r.exe_name_lower == ic_name)
                .collect();
        }
        Vec::new()
    }
}

#[derive(Debug, Clone)]
enum RegValBackup {
    Present(u32),
    Absent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeTrayWriteResult {
    Synced,
    SkippedUnsupported,
    WriteFailed,
}

impl NativeTrayWriteResult {
    pub fn combine(self, other: Self) -> Self {
        match (self, other) {
            (Self::WriteFailed, _) | (_, Self::WriteFailed) => Self::WriteFailed,
            (Self::Synced, _) | (_, Self::Synced) => Self::Synced,
            _ => Self::SkippedUnsupported,
        }
    }

    pub fn is_failure(self) -> bool {
        matches!(self, Self::WriteFailed)
    }
}

#[derive(Debug, Clone, Default)]
pub struct NativeTrayRegBackup {
    snapshot_complete: bool,
    root_existed: bool,
    entries: Vec<(String, RegValBackup)>,
    ui_order_list: Option<Vec<u8>>,
    ui_order_present: bool,
}

impl NativeTrayRegBackup {
    pub fn empty_complete() -> Self {
        Self {
            snapshot_complete: true,
            root_existed: false,
            entries: Vec::new(),
            ui_order_list: None,
            ui_order_present: false,
        }
    }

    pub fn is_complete(&self) -> bool {
        self.snapshot_complete
    }
}

pub fn snapshot_native_tray_reg(entries: &[TrayIconEntry]) -> NativeTrayRegBackup {
    if !os_capabilities().supports_notify_icon_settings {
        return NativeTrayRegBackup::empty_complete();
    }
    let reg = load_native_tray_registry_state();
    let mut subkeys: HashSet<String> = HashSet::new();
    let mut backup = NativeTrayRegBackup {
        snapshot_complete: true,
        root_existed: false,
        entries: Vec::new(),
        ui_order_list: None,
        ui_order_present: false,
    };
    let root_w = to_wide(NOTIFY_ICON_SETTINGS_ROOT);
    let k_prom = to_wide("IsPromoted");
    let k_order = to_wide("UIOrderList");
    unsafe {
        let mut hroot = Default::default();
        let open_root = RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(root_w.as_ptr()), 0, KEY_READ, &mut hroot);
        if open_root.is_ok() {
            backup.root_existed = true;
            let mut ty = REG_BINARY;
            let mut sz = 0u32;
            let q1 = RegQueryValueExW(hroot, PCWSTR(k_order.as_ptr()), None, Some(&mut ty), None, Some(&mut sz));
            if q1.is_ok() {
                if ty != REG_BINARY || (sz % 8 != 0) {
                    backup.snapshot_complete = false;
                } else if sz > 0 {
                    let mut buf = vec![0u8; sz as usize];
                    let mut q2_ty = REG_BINARY;
                    let mut q2_sz = sz;
                    let q2 = RegQueryValueExW(
                        hroot,
                        PCWSTR(k_order.as_ptr()),
                        None,
                        Some(&mut q2_ty),
                        Some(buf.as_mut_ptr()),
                        Some(&mut q2_sz),
                    );
                    if q2.is_ok() && q2_ty == REG_BINARY && (q2_sz as usize % 8 == 0) {
                        buf.truncate(q2_sz as usize);
                        backup.ui_order_list = Some(buf);
                        backup.ui_order_present = true;
                    } else {
                        backup.snapshot_complete = false;
                    }
                } else {
                    backup.ui_order_list = Some(Vec::new());
                    backup.ui_order_present = true;
                }
            } else if q1 != windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                backup.snapshot_complete = false;
            }
            for e in entries {
                for rec in reg.matching_subkeys(e) {
                    if subkeys.insert(rec.subkey.clone()) {
                        let sub_w = to_wide(&rec.subkey);
                        let mut hsub = Default::default();
                        let open_sub = RegOpenKeyExW(hroot, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hsub);
                        if open_sub.is_ok() {
                            let mut d = 0u32;
                            let mut dsz = std::mem::size_of::<u32>() as u32;
                            let mut dty = REG_DWORD;
                            let qv = RegQueryValueExW(
                                hsub,
                                PCWSTR(k_prom.as_ptr()),
                                None,
                                Some(&mut dty),
                                Some(&mut d as *mut u32 as *mut u8),
                                Some(&mut dsz),
                            );
                            let val_state = if qv.is_ok() {
                                if dty == REG_DWORD && dsz == std::mem::size_of::<u32>() as u32 {
                                    Some(RegValBackup::Present(d))
                                } else {
                                    backup.snapshot_complete = false;
                                    None
                                }
                            } else if qv == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                                Some(RegValBackup::Absent)
                            } else {
                                backup.snapshot_complete = false;
                                None
                            };
                            let _ = RegCloseKey(hsub);
                            if let Some(st) = val_state {
                                backup.entries.push((rec.subkey.clone(), st));
                            }
                        } else {
                            backup.snapshot_complete = false;
                        }
                    }
                }
            }
            let _ = RegCloseKey(hroot);
        } else if open_root != windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
            backup.snapshot_complete = false;
        }
    }
    backup
}

pub fn restore_native_tray_reg(backup: &NativeTrayRegBackup) -> bool {
    if !backup.snapshot_complete {
        return false;
    }
    if !backup.root_existed {
        return true;
    }
    let root_w = to_wide(NOTIFY_ICON_SETTINGS_ROOT);
    let k_prom = to_wide("IsPromoted");
    let k_order = to_wide("UIOrderList");
    let mut all_ok = true;
    unsafe {
        let mut hroot = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(root_w.as_ptr()), 0, KEY_READ | KEY_WRITE, &mut hroot).is_err() {
            return false;
        }
        if backup.ui_order_present {
            if let Some(ref bytes) = backup.ui_order_list {
                if RegSetValueExW(hroot, PCWSTR(k_order.as_ptr()), 0, REG_BINARY, Some(bytes)).is_err() {
                    all_ok = false;
                } else {
                    let mut rty = REG_BINARY;
                    let mut rsz = 0u32;
                    let q1 = RegQueryValueExW(hroot, PCWSTR(k_order.as_ptr()), None, Some(&mut rty), None, Some(&mut rsz));
                    if q1.is_err() || rty != REG_BINARY || rsz as usize != bytes.len() {
                        all_ok = false;
                    } else if !bytes.is_empty() {
                        let mut rbuf = vec![0u8; rsz as usize];
                        let q2 = RegQueryValueExW(
                            hroot,
                            PCWSTR(k_order.as_ptr()),
                            None,
                            Some(&mut rty),
                            Some(rbuf.as_mut_ptr()),
                            Some(&mut rsz),
                        );
                        if q2.is_err() || rty != REG_BINARY || rsz as usize != bytes.len() || rbuf != *bytes {
                            all_ok = false;
                        }
                    }
                }
            }
        } else {
            let del = windows::Win32::System::Registry::RegDeleteValueW(hroot, PCWSTR(k_order.as_ptr()));
            if del.is_err() && del != windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                all_ok = false;
            } else {
                let mut chk_ty = REG_BINARY;
                let mut chk_sz = 0u32;
                let chk = RegQueryValueExW(
                    hroot,
                    PCWSTR(k_order.as_ptr()),
                    None,
                    Some(&mut chk_ty),
                    None,
                    Some(&mut chk_sz),
                );
                if chk != windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                    all_ok = false;
                }
            }
        }
        for (subkey, prev_val) in &backup.entries {
            let sub_w = to_wide(subkey);
            let mut hsub = Default::default();
            if RegOpenKeyExW(hroot, PCWSTR(sub_w.as_ptr()), 0, KEY_READ | KEY_WRITE, &mut hsub).is_ok() {
                match prev_val {
                    RegValBackup::Present(v) => {
                        let vb = v.to_le_bytes();
                        if RegSetValueExW(hsub, PCWSTR(k_prom.as_ptr()), 0, REG_DWORD, Some(&vb)).is_err() {
                            all_ok = false;
                        } else {
                            let mut d = 0u32;
                            let mut dsz = std::mem::size_of::<u32>() as u32;
                            let mut dty = REG_DWORD;
                            if RegQueryValueExW(
                                hsub,
                                PCWSTR(k_prom.as_ptr()),
                                None,
                                Some(&mut dty),
                                Some(&mut d as *mut u32 as *mut u8),
                                Some(&mut dsz),
                            )
                            .is_err()
                                || dty != REG_DWORD
                                || dsz != std::mem::size_of::<u32>() as u32
                                || d != *v
                            {
                                all_ok = false;
                            }
                        }
                    }
                    RegValBackup::Absent => {
                        let del = windows::Win32::System::Registry::RegDeleteValueW(hsub, PCWSTR(k_prom.as_ptr()));
                        if del.is_err() && del != windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                            all_ok = false;
                        } else {
                            let mut d = 0u32;
                            let mut dsz = std::mem::size_of::<u32>() as u32;
                            let mut dty = REG_DWORD;
                            let chk = RegQueryValueExW(
                                hsub,
                                PCWSTR(k_prom.as_ptr()),
                                None,
                                Some(&mut dty),
                                Some(&mut d as *mut u32 as *mut u8),
                                Some(&mut dsz),
                            );
                            if chk != windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                                all_ok = false;
                            }
                        }
                    }
                }
                let _ = RegCloseKey(hsub);
            } else {
                all_ok = false;
            }
        }
        let _ = RegCloseKey(hroot);
    }
    all_ok
}

/// Writes `IsPromoted` back to `HKCU\Control Panel\NotifyIconSettings\*` when available (Win11 22H2+).
pub fn write_native_tray_promotion(entry: &TrayIconEntry, promoted: bool) -> NativeTrayWriteResult {
    if !os_capabilities().supports_notify_icon_settings {
        return NativeTrayWriteResult::SkippedUnsupported;
    }
    let reg = load_native_tray_registry_state();
    let targets = reg.matching_subkeys(entry);
    if targets.is_empty() {
        return NativeTrayWriteResult::SkippedUnsupported;
    }
    let root_w = to_wide(NOTIFY_ICON_SETTINGS_ROOT);
    let k_prom = to_wide("IsPromoted");
    let val: u32 = if promoted { 1 } else { 0 };
    let val_bytes = val.to_le_bytes();
    let mut updated = false;
    let mut all_ok = true;
    unsafe {
        let mut hroot = Default::default();
        let open_res = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(root_w.as_ptr()),
            0,
            KEY_READ | KEY_WRITE,
            &mut hroot,
        );
        if open_res.is_err() {
            return if open_res == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                NativeTrayWriteResult::SkippedUnsupported
            } else {
                NativeTrayWriteResult::WriteFailed
            };
        }
        for rec in targets {
            let sub_w = to_wide(&rec.subkey);
            let mut hsub = Default::default();
            if RegOpenKeyExW(hroot, PCWSTR(sub_w.as_ptr()), 0, KEY_READ | KEY_WRITE, &mut hsub).is_ok() {
                if RegSetValueExW(hsub, PCWSTR(k_prom.as_ptr()), 0, REG_DWORD, Some(&val_bytes)) == ERROR_SUCCESS {
                    let mut d = 0u32;
                    let mut dsz = std::mem::size_of::<u32>() as u32;
                    let mut dty = REG_DWORD;
                    if RegQueryValueExW(
                        hsub,
                        PCWSTR(k_prom.as_ptr()),
                        None,
                        Some(&mut dty),
                        Some(&mut d as *mut u32 as *mut u8),
                        Some(&mut dsz),
                    )
                    .is_ok()
                        && dty == REG_DWORD
                        && dsz == std::mem::size_of::<u32>() as u32
                        && d == val
                    {
                        updated = true;
                    } else {
                        all_ok = false;
                    }
                } else {
                    all_ok = false;
                }
                let _ = RegCloseKey(hsub);
            } else {
                all_ok = false;
            }
        }
        let _ = RegCloseKey(hroot);
    }
    if updated && all_ok {
        NativeTrayWriteResult::Synced
    } else {
        NativeTrayWriteResult::WriteFailed
    }
}

/// Updates `UIOrderList` inside `HKCU\Control Panel\NotifyIconSettings` to match Batten's reordered tray icons.
pub fn write_native_tray_order(ordered_entries: &[TrayIconEntry]) -> NativeTrayWriteResult {
    if !os_capabilities().supports_notify_icon_settings || ordered_entries.is_empty() {
        return NativeTrayWriteResult::SkippedUnsupported;
    }
    let reg = load_native_tray_registry_state();
    let mut new_ids: Vec<u64> = Vec::new();
    let mut seen: HashSet<u64> = HashSet::new();
    for entry in ordered_entries {
        let Some(rec) = reg.match_entry(entry) else {
            continue;
        };
        let Some(id) = rec.subkey_u64 else {
            continue;
        };
        if seen.insert(id) {
            new_ids.push(id);
        }
    }
    if new_ids.is_empty() {
        return NativeTrayWriteResult::SkippedUnsupported;
    }
    for &id in &reg.ui_order_list {
        if seen.insert(id) {
            new_ids.push(id);
        }
    }
    let mut bytes = Vec::with_capacity(new_ids.len() * 8);
    for id in new_ids {
        bytes.extend_from_slice(&id.to_le_bytes());
    }
    let root_w = to_wide(NOTIFY_ICON_SETTINGS_ROOT);
    let k_order = to_wide("UIOrderList");
    unsafe {
        let mut hroot = Default::default();
        let open_res = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(root_w.as_ptr()),
            0,
            KEY_READ | KEY_WRITE,
            &mut hroot,
        );
        if open_res.is_err() {
            return if open_res == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                NativeTrayWriteResult::SkippedUnsupported
            } else {
                NativeTrayWriteResult::WriteFailed
            };
        }
        let mut ok = false;
        if RegSetValueExW(hroot, PCWSTR(k_order.as_ptr()), 0, REG_BINARY, Some(&bytes)).is_ok() {
            let mut rty = REG_BINARY;
            let mut rsz = 0u32;
            if RegQueryValueExW(hroot, PCWSTR(k_order.as_ptr()), None, Some(&mut rty), None, Some(&mut rsz)).is_ok()
                && rty == REG_BINARY
                && rsz as usize == bytes.len()
            {
                let mut rbuf = vec![0u8; rsz as usize];
                if RegQueryValueExW(
                    hroot,
                    PCWSTR(k_order.as_ptr()),
                    None,
                    Some(&mut rty),
                    Some(rbuf.as_mut_ptr()),
                    Some(&mut rsz),
                )
                .is_ok()
                    && rty == REG_BINARY
                    && rsz as usize == bytes.len()
                    && rbuf == bytes
                {
                    ok = true;
                }
            }
        }
        let _ = RegCloseKey(hroot);
        if ok {
            NativeTrayWriteResult::Synced
        } else {
            NativeTrayWriteResult::WriteFailed
        }
    }
}

/// Reads `HKCU\Control Panel\NotifyIconSettings\*` where `IsPromoted == 1` (both ExecutablePath & IconGuid).
pub fn load_native_promoted_settings() -> NativePromotedMatch {
    load_native_tray_registry_state().to_promoted_match()
}

pub fn load_native_promoted_exes() -> HashSet<String> {
    load_native_promoted_settings().exes
}

fn resolve_exe_info_for_hwnd(hwnd: isize) -> (String, String) {
    if hwnd == 0 {
        return (String::new(), String::new());
    }
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut pid));
        if pid == 0 {
            return (String::new(), String::new());
        }
        // PROCESS_QUERY_LIMITED_INFORMATION works even for elevated/admin processes!
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (String::new(), String::new());
        };
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(h);
        if !ok || len == 0 {
            return (String::new(), String::new());
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        let name = Path::new(&full)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        (name, full)
    }
}

pub fn partition_tray_icons_with_registry(
    all: &[TrayIconEntry],
    native_reg: &NativeTrayRegistryState,
    user_pinned: &[String],
    user_hidden: &[String],
    tray_order: &[String],
) -> (Vec<TrayIconEntry>, Vec<TrayIconEntry>) {
    let mut promoted = Vec::new();
    let mut overflow = Vec::new();

    for ic in all {
        if is_hidden_win11_shell_tray_guid(&ic.guid_str, &ic.exe_path, &ic.tooltip) {
            continue;
        }
        let matches_id = |list: &[String]| {
            list.iter().any(|p| {
                p == &ic.stable_id
                    || (!ic.exe_name.is_empty() && p == &ic.exe_name)
                    || (!ic.guid_str.is_empty() && p == &ic.guid_str)
                    || p == &ic.key
            })
        };
        let is_pin = if let Some(rec) = native_reg.match_entry(ic) {
            if let Some(p) = rec.is_promoted {
                p
            } else if matches_id(user_hidden) {
                false
            } else {
                matches_id(user_pinned)
            }
        } else if matches_id(user_hidden) {
            false
        } else {
            matches_id(user_pinned)
        };
        if is_pin {
            promoted.push(ic.clone());
        } else {
            overflow.push(ic.clone());
        }
    }

    sort_tray_entries_by_order(&mut promoted, native_reg, tray_order);
    sort_tray_entries_by_order(&mut overflow, native_reg, tray_order);

    (promoted, overflow)
}

fn tray_entry_user_position(ic: &TrayIconEntry, tray_order: &[String]) -> Option<usize> {
    tray_order.iter().position(|k| {
        k == &ic.stable_id
            || (!ic.exe_name.is_empty() && k == &ic.exe_name)
            || (!ic.guid_str.is_empty() && k == &ic.guid_str)
            || k == &ic.key
    })
}

fn sort_tray_entries_by_order(
    entries: &mut [TrayIconEntry],
    native_reg: &NativeTrayRegistryState,
    tray_order: &[String],
) {
    if !tray_order.is_empty() || !native_reg.ui_order_list.is_empty() {
        entries.sort_by_cached_key(|ic| {
            let native_pos = native_reg.match_entry(ic).and_then(|r| r.order_idx);
            let user_pos = tray_entry_user_position(ic, tray_order);
            (native_pos.unwrap_or(usize::MAX), user_pos.unwrap_or(usize::MAX))
        });
    }
}

pub(crate) fn combine_tray_overflow(
    promoted: &[TrayIconEntry],
    visible_promoted: usize,
    overflow: &[TrayIconEntry],
    native_reg: &NativeTrayRegistryState,
    tray_order: &[String],
) -> Vec<TrayIconEntry> {
    let folded = &promoted[visible_promoted.min(promoted.len())..];
    let mut combined: Vec<_> = folded.iter().chain(overflow.iter()).cloned().collect();
    sort_tray_entries_by_order(&mut combined, native_reg, tray_order);
    if folded.is_empty() || tray_order.is_empty() {
        return combined;
    }

    let mut record_counts = HashMap::new();
    for entry in promoted.iter().chain(overflow.iter()) {
        if let Some(record) = native_reg.match_entry(entry) {
            *record_counts.entry(record.subkey.as_str()).or_insert(0usize) += 1;
        }
    }
    let mut shared_folded: Vec<_> = folded.iter().filter_map(|entry| {
        let record = native_reg.match_entry(entry)?;
        if record_counts.get(record.subkey.as_str()).copied().unwrap_or_default() < 2 {
            return None;
        }
        tray_entry_user_position(entry, tray_order).map(|position| (entry, position))
    }).collect();
    shared_folded.sort_by_key(|(_, position)| *position);

    // Windows only stores one rank for a shared record. Apply the user's drop position
    // to its folded item while leaving the other overflow items in native order.
    for (entry, user_position) in shared_folded {
        let Some(current) = combined.iter().position(|item| item.key == entry.key) else {
            continue;
        };
        let mut previous = None;
        let mut next = None;
        for (index, item) in combined.iter().enumerate() {
            let Some(position) = tray_entry_user_position(item, tray_order) else {
                continue;
            };
            if position < user_position && previous.is_none_or(|(_, best)| position > best) {
                previous = Some((index, position));
            }
            if position > user_position && next.is_none_or(|(_, best)| position < best) {
                next = Some((index, position));
            }
        }
        if let Some(target) = previous.map(|(index, _)| index + 1).or(next.map(|(index, _)| index)) {
            let item = combined.remove(current);
            combined.insert(target - usize::from(current < target), item);
        }
    }
    combined
}

pub fn partition_tray_icons(
    all: &[TrayIconEntry],
    native_promoted: &NativePromotedMatch,
    user_pinned: &[String],
    user_hidden: &[String],
    tray_order: &[String],
) -> (Vec<TrayIconEntry>, Vec<TrayIconEntry>) {
    let mut promoted = Vec::new();
    let mut overflow = Vec::new();

    for ic in all {
        if is_hidden_win11_shell_tray_guid(&ic.guid_str, &ic.exe_path, &ic.tooltip) {
            continue;
        }
        let matches_id = |list: &[String]| {
            list.iter().any(|p| {
                p == &ic.stable_id
                    || (!ic.exe_name.is_empty() && p == &ic.exe_name)
                    || (!ic.guid_str.is_empty() && p == &ic.guid_str)
                    || p == &ic.key
            })
        };
        if matches_id(user_hidden) {
            overflow.push(ic.clone());
            continue;
        }
        let is_pin = matches_id(user_pinned)
            || (!ic.exe_name.is_empty() && native_promoted.exes.contains(&ic.exe_name))
            || (!ic.guid_str.is_empty() && native_promoted.guids.contains(&ic.guid_str));
        if is_pin {
            promoted.push(ic.clone());
        } else {
            overflow.push(ic.clone());
        }
    }

    if !tray_order.is_empty() {
        let pos_of = |ic: &TrayIconEntry| -> usize {
            tray_order
                .iter()
                .position(|k| {
                    k == &ic.stable_id
                        || (!ic.exe_name.is_empty() && k == &ic.exe_name)
                        || (!ic.guid_str.is_empty() && k == &ic.guid_str)
                        || k == &ic.key
                })
                .unwrap_or(usize::MAX)
        };
        promoted.sort_by_key(|ic| pos_of(ic));
        overflow.sort_by_key(|ic| pos_of(ic));
    }

    (promoted, overflow)
}

pub(crate) fn tray_click_messages(msg: u32, version: u32) -> Vec<u32> {
    match msg {
        WM_LBUTTONUP => {
            let mut seq = vec![WM_LBUTTONDOWN, WM_LBUTTONUP];
            if version >= 3 {
                seq.push(NIN_SELECT as u32);
            }
            seq
        }
        WM_LBUTTONDBLCLK => {
            let mut seq = vec![WM_LBUTTONDBLCLK, WM_LBUTTONUP];
            if version >= 3 {
                seq.push(NIN_SELECT as u32);
            }
            seq
        }
        WM_RBUTTONUP => vec![WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
        other => vec![other],
    }
}

pub(crate) fn should_set_foreground_tray_owner(msg: u32, owner_visible: bool) -> bool {
    msg == WM_RBUTTONUP && !owner_visible
}

pub fn forward_tray_mouse(entry: &TrayIconEntry, msg: u32, screen_pt: POINT) {
    forward_tray_mouse_inner(entry, msg, screen_pt, true);
}

fn forward_tray_mouse_inner(
    entry: &TrayIconEntry,
    msg: u32,
    screen_pt: POINT,
    record_layer: bool,
) {
    if entry.owner_hwnd == 0 || entry.callback_msg == 0 {
        return;
    }
    let target = HWND(entry.owner_hwnd as *mut _);
    if !unsafe { IsWindow(target).as_bool() } {
        return;
    }
    if record_layer && matches!(msg, WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONUP) {
        begin_tray_click_layer(entry, screen_pt, msg);
    }
    unsafe {
        if matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_LBUTTONDBLCLK) {
            let mut owner_pid = 0u32;
            GetWindowThreadProcessId(target, Some(&mut owner_pid));
            if owner_pid != 0 {
                let _ = AllowSetForegroundWindow(owner_pid);
            }
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            if should_set_foreground_tray_owner(msg, IsWindowVisible(target).as_bool()) {
                let _ = SetForegroundWindow(target);
            }
        }
        let (wp, lp_base) = if entry.version >= 4 {
            let x = (screen_pt.x as i16) as u16 as usize;
            let y = (screen_pt.y as i16) as u16 as usize;
            let wp = x | (y << 16);
            (WPARAM(wp), ((entry.u_id as usize) << 16))
        } else {
            (WPARAM(entry.u_id as usize), 0usize)
        };

        for m in tray_click_messages(msg, entry.version) {
            let lp = if entry.version >= 4 {
                LPARAM((lp_base | (m as usize & 0xFFFF)) as isize)
            } else {
                LPARAM(m as isize)
            };
            if SendNotifyMessageW(target, entry.callback_msg, wp, lp).is_err() {
                let _ = PostMessageW(target, entry.callback_msg, wp, lp);
            }
        }
    }
}

pub(crate) fn parse_notify_icon_hidden(
    u_flags: u32,
    dw_state: u32,
    dw_state_mask: u32,
) -> Option<bool> {
    if (u_flags & NIF_STATE) != 0 && (dw_state_mask & NIS_HIDDEN) != 0 {
        Some((dw_state & NIS_HIDDEN) != 0)
    } else {
        None
    }
}

pub(crate) fn should_forward_notify_to_explorer(
    dw_message: u32,
    harvest_done: bool,
    owner_alive: bool,
) -> bool {
    if harvest_done {
        true
    } else if dw_message == NIM_DELETE {
        !owner_alive
    } else {
        // Backfill Explorer with NIM_ADD/NIM_MODIFY/NIM_SETVERSION while blocking synthetic live NIM_DELETE
        true
    }
}

pub(crate) fn should_skip_explorer_harvest_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Progman"
            | "WorkerW"
            | "CabinetWClass"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "TaskListThumbnailWnd"
            | "Shell_InputSwitchTopLevelWindow"
            | "TaskSwitcherWnd"
            | "ForegroundStaging"
            | "ApplicationManager_DesktopShellWindow"
            | "EdgeUiInputWndClass"
            | "EdgeUiInputTopWndClass"
            | "DummyDWMListenerWindow"
    )
}

pub(crate) fn overflow_click_close_delay_ms(
    is_double_click: bool,
    system_dblclk_ms: u32,
) -> u32 {
    if is_double_click {
        220
    } else {
        system_dblclk_ms.clamp(400, 580)
    }
}

pub(crate) fn should_ignore_overflow_deactivate_bounce(
    visible: bool,
    shown_elapsed: Option<Duration>,
    reclaims_used: u8,
    pending_click_close: bool,
    any_mouse_btn_down: bool,
    nav_key_down: bool,
) -> bool {
    visible
        && !pending_click_close
        && !any_mouse_btn_down
        && !nav_key_down
        && reclaims_used < 2
        && shown_elapsed.is_some_and(|el| el <= Duration::from_millis(280))
}

unsafe fn any_mouse_button_down_tray() -> bool {
    ((GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16) & 0x8000) != 0
        || ((GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16) & 0x8000) != 0
        || ((GetAsyncKeyState(VK_MBUTTON.0 as i32) as u16) & 0x8000) != 0
}

unsafe fn any_nav_switch_key_down_tray() -> bool {
    ((GetAsyncKeyState(VK_MENU.0 as i32) as u16) & 0x8000) != 0
        || ((GetAsyncKeyState(VK_TAB.0 as i32) as u16) & 0x8000) != 0
        || ((GetAsyncKeyState(VK_LWIN.0 as i32) as u16) & 0x8000) != 0
        || ((GetAsyncKeyState(VK_RWIN.0 as i32) as u16) & 0x8000) != 0
        || ((GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16) & 0x8000) != 0
}

pub struct TrayProxy {
    pub hwnd: HWND,
    pub start_hwnd: HWND,
    pub tray_notify_hwnd: HWND,
    pub rebar_hwnd: HWND,
    pub mstask_sw_hwnd: HWND,
    pub mstask_list_hwnd: HWND,
    _dcomp_target: Option<IDCompositionTarget>,
    _dcomp_visual: Option<IDCompositionVisual>,
    pub icons: Arc<Mutex<Vec<TrayIconEntry>>>,
    pub native_promoted: NativePromotedMatch,
    pub native_registry: NativeTrayRegistryState,
    pub placement: Arc<Mutex<TrayPlacementState>>,
    notify_target: isize,
    startup_broadcast_done: Arc<AtomicBool>,
    initial_harvest_until: Arc<Mutex<Option<Instant>>>,
    harvest_retries: Arc<AtomicU32>,
    last_harvest_at: Arc<Mutex<Option<Instant>>>,
    plugin_clip: RefCell<Option<Vec<RECT>>>,
    registry_watch: Option<TrayRegistryWatch>,
}

fn broadcast_taskbar_created_windows(
    exp_pid: u32,
    missing_exes: Option<&HashSet<&str>>,
) -> bool {
    unsafe {
        let tc_name = to_wide("TaskbarCreated");
        let tc_msg = RegisterWindowMessageW(PCWSTR(tc_name.as_ptr()));
        if tc_msg == 0 {
            return false;
        }
        let self_pid = windows::Win32::System::Threading::GetCurrentProcessId();
        struct HarvestCtx<'a> {
            tc_msg: u32,
            self_pid: u32,
            exp_pid: u32,
            missing_exes: Option<&'a HashSet<&'a str>>,
            matches: HashMap<u32, bool>,
            sent_any: bool,
        }
        unsafe extern "system" fn enum_top(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut HarvestCtx<'_>);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == ctx.self_pid {
                return BOOL(1);
            }
            if ctx.exp_pid != 0 && pid == ctx.exp_pid {
                let mut cls = [0u16; 96];
                let n = GetClassNameW(hwnd, &mut cls);
                if n <= 0 {
                    return BOOL(1);
                }
                let cname = String::from_utf16_lossy(&cls[..n as usize]);
                if should_skip_explorer_harvest_class(&cname) {
                    return BOOL(1);
                }
            }
            if let Some(missing_exes) = ctx.missing_exes {
                let matches = ctx.matches.entry(pid).or_insert_with(|| {
                    crate::native::window_exe_name(hwnd)
                        .is_some_and(|exe| missing_exes.contains(exe.as_str()))
                });
                if !*matches {
                    return BOOL(1);
                }
            }
            if SendNotifyMessageW(hwnd, ctx.tc_msg, WPARAM(0), LPARAM(0)).is_ok() {
                ctx.sent_any = true;
            }
            BOOL(1)
        }
        let mut ctx = HarvestCtx {
            tc_msg,
            self_pid,
            exp_pid,
            missing_exes,
            matches: HashMap::new(),
            sent_any: false,
        };
        let ctx_raw = LPARAM(&mut ctx as *mut HarvestCtx<'_> as isize);
        let _ = EnumWindows(Some(enum_top), ctx_raw);
        {
            use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, HWND_MESSAGE};
            let mut hwnd = HWND::default();
            while let Ok(next) = FindWindowExW(HWND_MESSAGE, hwnd, PCWSTR::null(), PCWSTR::null()) {
                if next.0.is_null() {
                    break;
                }
                hwnd = next;
                let _ = enum_top(hwnd, ctx_raw);
            }
        }
        ctx.sent_any
    }
}

impl TrayProxy {
    pub fn start(notify_target: HWND, engine: &RenderEngine, init_rect: RECT, edge: BarEdge) -> Option<Self> {
        let icons = Arc::new(Mutex::new(Vec::new()));
        let mut init_place = TrayPlacementState::default();
        if init_rect.right > init_rect.left && init_rect.bottom > init_rect.top {
            init_place.bar_rect = init_rect;
        }
        init_place.bar_edge = match edge {
            BarEdge::Top => ABE_TOP,
            BarEdge::Bottom => ABE_BOTTOM,
        };
        let placement = Arc::new(Mutex::new(init_place));
        let registry_watch = TrayRegistryWatch::new();
        let native_registry = load_native_tray_registry_state();
        let native_promoted = native_registry.to_promoted_match();
        let startup_broadcast_done = Arc::new(AtomicBool::new(false));
        let initial_harvest_until = Arc::new(Mutex::new(None));
        let harvest_retries = Arc::new(AtomicU32::new(0));
        let last_harvest_at = Arc::new(Mutex::new(None));
        let state = Box::new(ProxyState {
            icons: Arc::clone(&icons),
            placement: Arc::clone(&placement),
            notify_target: notify_target.0 as isize,
            initial_harvest_until: Arc::clone(&initial_harvest_until),
        });
        let init_w = (init_rect.right - init_rect.left).max(320);
        let init_h = (init_rect.bottom - init_rect.top).max(36);

        unsafe {
            let cls = to_wide("Shell_TrayWnd");
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proxy_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            // Older restore helpers distinguish the proxy from Explorer using this title.
            let title = to_wide("FluentBarTrayProxy");
            // Keep Windows redirection enabled so layered plugin children can draw on this host.
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP | WS_CLIPCHILDREN,
                init_rect.left,
                init_rect.top,
                init_w,
                init_h,
                None,
                None,
                hinst,
                Some(Box::into_raw(state) as *const _),
            )
            .ok()?;
            let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            let excl_peek: BOOL = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_EXCLUDED_FROM_PEEK,
                &excl_peek as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
            let dcomp_visual = engine.dcomp_device.CreateVisual().ok();
            let dcomp_target = engine.dcomp_device.CreateTargetForHwnd(hwnd, false).ok();
            if let (Some(tgt), Some(vis)) = (&dcomp_target, &dcomp_visual) {
                let _ = tgt.SetRoot(vis);
                let _ = engine.dcomp_device.Commit();
            }

            // Allow elevated processes to send WM_COPYDATA across UIPI
            let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);

            unsafe extern "system" fn tray_child_def_wndproc(
                hwnd: HWND,
                msg: u32,
                wparam: WPARAM,
                lparam: LPARAM,
            ) -> windows::Win32::Foundation::LRESULT {
                if msg == WM_NCHITTEST {
                    return windows::Win32::Foundation::LRESULT(HTTRANSPARENT as isize);
                }
                if msg == WM_ERASEBKGND {
                    return windows::Win32::Foundation::LRESULT(1);
                }
                if msg == WM_PAINT {
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(hwnd, &mut ps);
                    let _ = EndPaint(hwnd, &ps);
                    return windows::Win32::Foundation::LRESULT(0);
                }
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }

            // Create native child hierarchy (Start + ReBarWindow32 -> MSTaskSwWClass -> MSTaskListWClass
            // + TrayNotifyWnd) so third-party taskbar monitors (e.g. ArgusTaskbarMonitor) can locate slots cleanly.
            let cls_start = to_wide("Start");
            let wc_start = WNDCLASSW {
                lpfnWndProc: Some(tray_child_def_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls_start.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc_start);
            let start_hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                PCWSTR(cls_start.as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                48,
                init_h,
                hwnd,
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
            if !start_hwnd.0.is_null() {
                let _ = SetLayeredWindowAttributes(start_hwnd, COLORREF(0), 0, LWA_ALPHA);
            }

            let cls_rebar = to_wide("ReBarWindow32");
            let wc_empty = WNDCLASSW {
                lpfnWndProc: Some(tray_child_def_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls_rebar.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc_empty);
            let rebar_hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                PCWSTR(cls_rebar.as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                (init_w - 160).max(80),
                init_h,
                hwnd,
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
            if !rebar_hwnd.0.is_null() {
                let _ = SetLayeredWindowAttributes(rebar_hwnd, COLORREF(0), 0, LWA_ALPHA);
            }

            let cls_tasksw = to_wide("MSTaskSwWClass");
            let wc_tasksw = WNDCLASSW {
                lpfnWndProc: Some(tray_child_def_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls_tasksw.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc_tasksw);
            let mstask_sw_hwnd = if !rebar_hwnd.0.is_null() {
                let h = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                    PCWSTR(cls_tasksw.as_ptr()),
                    PCWSTR::null(),
                    WS_CHILD | WS_VISIBLE,
                    0,
                    0,
                    240,
                    48,
                    rebar_hwnd,
                    None,
                    hinst,
                    None,
                )
                .unwrap_or_default();
                if !h.0.is_null() {
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
                }
                h
            } else {
                HWND::default()
            };

            let cls_tasklist = to_wide("MSTaskListWClass");
            let wc_tasklist = WNDCLASSW {
                lpfnWndProc: Some(tray_child_def_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls_tasklist.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc_tasklist);
            let mstask_list_hwnd = if !mstask_sw_hwnd.0.is_null() {
                let h = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                    PCWSTR(cls_tasklist.as_ptr()),
                    PCWSTR::null(),
                    WS_CHILD | WS_VISIBLE,
                    0,
                    0,
                    240,
                    48,
                    mstask_sw_hwnd,
                    None,
                    hinst,
                    None,
                )
                .unwrap_or_default();
                if !h.0.is_null() {
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
                }
                h
            } else {
                HWND::default()
            };

            let cls_notify = to_wide("TrayNotifyWnd");
            let wc_notify = WNDCLASSW {
                lpfnWndProc: Some(tray_child_def_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls_notify.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc_notify);
            let tray_notify_hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                PCWSTR(cls_notify.as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE,
                1500,
                0,
                420,
                48,
                hwnd,
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
            if !tray_notify_hwnd.0.is_null() {
                let _ = SetLayeredWindowAttributes(tray_notify_hwnd, COLORREF(0), 0, LWA_ALPHA);
            }

            let proxy = Self {
                hwnd,
                start_hwnd,
                tray_notify_hwnd,
                rebar_hwnd,
                mstask_sw_hwnd,
                mstask_list_hwnd,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                icons,
                native_promoted,
                native_registry,
                placement,
                notify_target: notify_target.0 as isize,
                startup_broadcast_done,
                initial_harvest_until,
                harvest_retries,
                last_harvest_at,
                plugin_clip: RefCell::new(None),
                registry_watch,
            };
            proxy.sync_plugin_clip();
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = proxy.ensure_findwindow_topmost();
            Some(proxy)
        }
    }

    pub fn sync_plugin_clip(&self) {
        let mut bounds = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut bounds) }.is_err() {
            return;
        }
        let mut boxes: Vec<RECT> = attached_drawings(self.hwnd)
            .into_iter()
            .filter_map(|drawing| {
                let rect = RECT {
                    left: (drawing.rect.left - bounds.left).max(0),
                    top: (drawing.rect.top - bounds.top).max(0),
                    right: (drawing.rect.right - bounds.left).min(bounds.right - bounds.left),
                    bottom: (drawing.rect.bottom - bounds.top).min(bounds.bottom - bounds.top),
                };
                (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
            })
            .collect();
        boxes.sort_unstable_by_key(|rc| (rc.left, rc.top, rc.right, rc.bottom));
        boxes.dedup();
        if self.plugin_clip.borrow().as_ref() == Some(&boxes) {
            return;
        }
        unsafe {
            let region = CreateRectRgn(0, 0, 0, 0);
            if region.0.is_null() {
                return;
            }
            for rect in &boxes {
                let part = CreateRectRgn(rect.left, rect.top, rect.right, rect.bottom);
                if part.0.is_null() {
                    let _ = DeleteObject(region);
                    return;
                }
                let combined = CombineRgn(region, region, part, RGN_OR);
                let _ = DeleteObject(part);
                if combined.0 == 0 {
                    let _ = DeleteObject(region);
                    return;
                }
            }
            // The window keeps its full taskbar geometry for shell queries. Only the
            // foreign child windows occupy its visible and hit-test region.
            if SetWindowRgn(self.hwnd, region, true) != 0 {
                *self.plugin_clip.borrow_mut() = Some(boxes);
            } else {
                let _ = DeleteObject(region);
            }
        }
    }

    pub fn is_findwindow_winner(&self) -> bool {
        unsafe {
            let cls = to_wide("Shell_TrayWnd");
            FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null())
                .is_ok_and(|first| first == self.hwnd)
        }
    }

    pub fn icon_count(&self) -> usize {
        self.icons.lock().map(|g| g.len()).unwrap_or(0)
    }

    pub fn ensure_findwindow_topmost(&self) -> bool {
        if crate::native::is_screenshot_overlay_active() {
            return self.is_findwindow_winner();
        }
        let bar_rect = self
            .placement
            .lock()
            .map(|p| p.bar_rect)
            .unwrap_or(TrayPlacementState::default().bar_rect);
        let mon_scope = monitor_bounds_for_rect(bar_rect);
        unsafe {
            let prot_below = find_lowest_protected_topmost_above(self.hwnd, mon_scope);
            let insert_after = prot_below.unwrap_or(HWND_TOPMOST);
            if !self.is_findwindow_winner() {
                let _ = SetWindowPos(
                    self.hwnd,
                    insert_after,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
                if !self.is_findwindow_winner() {
                    if let Some(exp) = crate::native::find_explorer_shell_tray() {
                        if exp != self.hwnd && !exp.0.is_null() {
                            let _ = SetWindowPos(
                                exp,
                                self.hwnd,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE
                                    | SWP_NOSIZE
                                    | SWP_NOACTIVATE
                                    | SWP_NOOWNERZORDER
                                    | SWP_ASYNCWINDOWPOS,
                            );
                            if !self.is_findwindow_winner() {
                                let _ = SetWindowPos(
                                    exp,
                                    HWND_BOTTOM,
                                    0,
                                    0,
                                    0,
                                    0,
                                    SWP_NOMOVE
                                        | SWP_NOSIZE
                                        | SWP_NOACTIVATE
                                        | SWP_NOOWNERZORDER
                                        | SWP_ASYNCWINDOWPOS,
                                );
                            }
                        }
                    }
                }
            }
        }
        self.is_findwindow_winner()
    }

    /// Targeted initial `TaskbarCreated` harvest at most once per proxy session (excluding Explorer
    /// and Batten itself) instead of global `HWND_BROADCAST`, keeping the 4-second harvest window.
    pub fn is_startup_broadcast_done(&self) -> bool {
        self.startup_broadcast_done.load(Ordering::SeqCst)
    }

    pub fn reset_harvest_for_explorer_restart(&self) {
        self.startup_broadcast_done.store(false, Ordering::SeqCst);
        self.harvest_retries.store(0, Ordering::SeqCst);
        let _ = self.ensure_findwindow_topmost();
    }

    fn send_taskbar_created_harvest(
        &self,
        exp_pid: u32,
        missing_exes: Option<&HashSet<&str>>,
        initial: bool,
    ) -> bool {
        let now = Instant::now();
        if initial {
            if let Ok(mut g) = self.initial_harvest_until.lock() {
                *g = Some(now + Duration::from_secs(4));
            }
        }
        if let Ok(mut g) = self.last_harvest_at.lock() {
            *g = Some(now);
        }
        broadcast_taskbar_created_windows(exp_pid, missing_exes)
    }

    /// Re-populates Explorer's native notification area after Batten releases `Shell_TrayWnd`.
    pub fn repopulate_native_tray() -> bool {
        let Some(exp) = crate::native::find_explorer_shell_tray() else {
            return false;
        };
        let exp_pid = crate::native::explorer_shell_pid();
        if exp_pid == 0 {
            return false;
        }
        let cls = to_wide("Shell_TrayWnd");
        let explorer_owns_shell_tray = unsafe {
            FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()).is_ok_and(|top| top == exp)
        };
        if !explorer_owns_shell_tray {
            return false;
        }
        broadcast_taskbar_created_windows(exp_pid, None)
    }

    pub fn rebroadcast_taskbar_created_once(&self) -> (bool, Option<Result<(), u32>>) {
        if self.startup_broadcast_done.load(Ordering::SeqCst) {
            return (false, None);
        }
        let exp_pid = crate::native::explorer_shell_pid();
        if exp_pid == 0 || crate::native::find_native_taskbars().iter().any(|&bar| unsafe { IsWindowVisible(bar).as_bool() }) {
            return (false, None);
        }
        if !self.ensure_findwindow_topmost() {
            return (false, None);
        }
        if self.startup_broadcast_done.swap(true, Ordering::SeqCst) {
            return (false, None);
        }
        let sent = self.send_taskbar_created_harvest(exp_pid, None, true);
        (sent, None)
    }

    pub fn retry_missing_promoted_icons(&self) -> bool {
        if !self.startup_broadcast_done.load(Ordering::SeqCst)
            || self.harvest_retries.load(Ordering::SeqCst) >= 2
        {
            return false;
        }
        let elapsed_ok = self
            .last_harvest_at
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(4));
        if !elapsed_ok {
            return false;
        }
        let exp_pid = crate::native::explorer_shell_pid();
        if exp_pid == 0 || crate::native::find_native_taskbars().iter().any(|&bar| unsafe { IsWindowVisible(bar).as_bool() }) {
            return false;
        }
        let captured = self.snapshot();
        let mut missing_exes: HashSet<&str> = self.native_promoted.exes.iter().map(String::as_str).collect();
        missing_exes.insert("nvdisplay.container.exe");
        missing_exes.insert("explorer.exe");
        for icon in &captured {
            missing_exes.remove(icon.exe_name.as_str());
        }
        if (!captured.is_empty() && missing_exes.is_empty()) || !self.ensure_findwindow_topmost() {
            return false;
        }
        let prev = self
            .harvest_retries
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
                if v < 2 {
                    Some(v + 1)
                } else {
                    None
                }
            });
        if prev.is_err() {
            return false;
        }
        self.send_taskbar_created_harvest(exp_pid, (!captured.is_empty()).then_some(&missing_exes), false)
    }

    /// Sends `TaskbarCreated` to top-level windows owned by the selected processes.
    pub fn notify_pids_taskbar_created(pids: &[u32]) -> (usize, usize) {
        if pids.is_empty() {
            return (0, 0);
        }
        unsafe {
            let tc_name = to_wide("TaskbarCreated");
            let tc_msg = RegisterWindowMessageW(PCWSTR(tc_name.as_ptr()));
            if tc_msg == 0 {
                return (0, 0);
            }
            struct Ctx<'a> {
                pids: &'a [u32],
                tc_msg: u32,
                sent: usize,
                denied: usize,
            }
            unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
                let ctx = &mut *(lparam.0 as *mut Ctx<'_>);
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if ctx.pids.contains(&pid) {
                    if SendNotifyMessageW(hwnd, ctx.tc_msg, WPARAM(0), LPARAM(0)).is_ok() {
                        ctx.sent += 1;
                    } else if windows::Win32::Foundation::GetLastError()
                        == windows::Win32::Foundation::ERROR_ACCESS_DENIED
                    {
                        ctx.denied += 1;
                    }
                }
                BOOL(1)
            }
            let mut ctx = Ctx {
                pids,
                tc_msg,
                sent: 0,
                denied: 0,
            };
            let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx<'_> as isize));
            (ctx.sent, ctx.denied)
        }
    }

    pub fn set_visible(&self, visible: bool) {
        unsafe {
            let cur = IsWindowVisible(self.hwnd).as_bool();
            if visible && !cur {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            } else if !visible && cur {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_geometry(
        &self,
        _above_overlay_z: bool,
        _below_hwnd: HWND,
        bar_x: i32,
        bar_y: i32,
        bar_w: i32,
        bar_h: i32,
        apps_left_rel: i32,
        apps_right_rel: i32,
        tray_left_rel: i32,
        tray_w: i32,
    ) {
        let apps_x = apps_left_rel.max(0);
        let max_apps_w = (tray_left_rel - apps_x).max(40);
        let apps_w = (apps_right_rel - apps_x).max(40).min(max_apps_w);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                bar_x,
                bar_y,
                bar_w.max(1),
                bar_h.max(1),
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            if !self.start_hwnd.0.is_null() {
                let _ = SetWindowPos(
                    self.start_hwnd,
                    None,
                    0,
                    0,
                    apps_x.clamp(36, 96),
                    bar_h.max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            if !self.rebar_hwnd.0.is_null() {
                let _ = SetWindowPos(
                    self.rebar_hwnd,
                    None,
                    0,
                    0,
                    tray_left_rel.max(60),
                    bar_h.max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            if !self.mstask_sw_hwnd.0.is_null() {
                let _ = SetWindowPos(
                    self.mstask_sw_hwnd,
                    None,
                    apps_x,
                    0,
                    apps_w,
                    bar_h.max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            if !self.mstask_list_hwnd.0.is_null() {
                let _ = SetWindowPos(
                    self.mstask_list_hwnd,
                    None,
                    0,
                    0,
                    apps_w,
                    bar_h.max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            if !self.tray_notify_hwnd.0.is_null() {
                let _ = SetWindowPos(
                    self.tray_notify_hwnd,
                    None,
                    tray_left_rel.max(0),
                    0,
                    tray_w.max(60),
                    bar_h.max(1),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
        let _ = self.ensure_findwindow_topmost();
    }

    pub fn refresh_native_registry(&mut self) {
        self.native_registry = load_native_tray_registry_state();
        self.native_promoted = self.native_registry.to_promoted_match();
    }

    pub fn refresh_native_registry_if_changed(&mut self) {
        if let Some(watch) = &self.registry_watch {
            if unsafe { WaitForSingleObject(watch.event, 0) } != WAIT_OBJECT_0 {
                return;
            }
            if !watch.arm() {
                self.registry_watch = None;
            }
        }
        self.refresh_native_registry();
    }

    pub fn snapshot(&self) -> Vec<TrayIconEntry> {
        let Ok(mut g) = self.icons.lock() else {
            return Vec::new();
        };
        g.retain(|e| {
            (e.owner_hwnd == 0
                || unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(HWND(e.owner_hwnd as *mut _)).as_bool() })
                && !is_hidden_win11_shell_tray_guid(&e.guid_str, &e.exe_path, &e.tooltip)
        });
        dedup_same_pid_twins(&mut g);
        g.iter()
            .filter(|i| {
                !i.hidden
                    && !is_hidden_win11_shell_tray_guid(&i.guid_str, &i.exe_path, &i.tooltip)
                    && (i.icon_pixels.is_some()
                        || i.hicon != 0
                        || (i.callback_msg != 0 && !i.tooltip.is_empty()))
            })
            .cloned()
            .collect()
    }

    pub fn forward_mouse(&self, entry: &TrayIconEntry, msg: u32, screen_pt: POINT) {
        forward_tray_mouse(entry, msg, screen_pt);
    }

    pub fn placement_arc(&self) -> Arc<Mutex<TrayPlacementState>> {
        Arc::clone(&self.placement)
    }

    pub fn update_bar_placement(
        &self,
        bar_rect: RECT,
        edge: BarEdge,
        chevron_rect: RECT,
        auto_hide: bool,
    ) {
        if let Ok(mut p) = self.placement.lock() {
            p.bar_rect = bar_rect;
            p.bar_edge = match edge {
                BarEdge::Top => ABE_TOP,
                BarEdge::Bottom => ABE_BOTTOM,
            };
            p.chevron_rect = chevron_rect;
            p.auto_hide = auto_hide;
        }
    }

    pub fn update_icon_rect(&self, entry: &TrayIconEntry, rect: RECT) {
        if let Ok(mut p) = self.placement.lock() {
            p.icon_rects.insert(entry.key.clone(), rect);
            if !entry.guid_str.is_empty() {
                p.icon_rects.insert(entry.guid_str.clone(), rect);
            }
        }
    }

    pub fn retain_live_icon_rects(&self, entries: &[TrayIconEntry]) {
        let keys: HashSet<&str> = entries
            .iter()
            .flat_map(|entry| [entry.key.as_str(), entry.guid_str.as_str()])
            .collect();
        if let Ok(mut placement) = self.placement.lock() {
            placement.icon_rects.retain(|key, _| keys.contains(key.as_str()));
        }
    }

    pub fn keep_topmost(&self, _above_overlay_z: bool, _below_hwnd: HWND) {
        if crate::native::is_screenshot_overlay_active() {
            return;
        }
        let bar_rect = self
            .placement
            .lock()
            .map(|p| p.bar_rect)
            .unwrap_or(TrayPlacementState::default().bar_rect);
        let mon_scope = monitor_bounds_for_rect(bar_rect);
        unsafe {
            let prot_below = find_lowest_protected_topmost_above(self.hwnd, mon_scope);
            let _ = SetWindowPos(
                self.hwnd,
                prot_below.unwrap_or(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
        let _ = self.ensure_findwindow_topmost();
    }
}

impl Drop for TrayProxy {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

struct ProxyState {
    icons: Arc<Mutex<Vec<TrayIconEntry>>>,
    placement: Arc<Mutex<TrayPlacementState>>,
    notify_target: isize,
    initial_harvest_until: Arc<Mutex<Option<Instant>>>,
}

fn resolve_shlwapi_shared_fns() -> Option<(
    unsafe extern "system" fn(HANDLE, u32) -> *mut std::ffi::c_void,
    unsafe extern "system" fn(*mut std::ffi::c_void) -> BOOL,
)> {
    static FNS: OnceLock<Option<(usize, usize)>> = OnceLock::new();
    let pair = FNS.get_or_init(|| unsafe {
        let dll = to_wide("shlwapi.dll");
        let hmod = LoadLibraryW(PCWSTR(dll.as_ptr())).ok()?;
        let p_lock = GetProcAddress(hmod, windows::core::s!("SHLockShared"))?;
        let p_unlock = GetProcAddress(hmod, windows::core::s!("SHUnlockShared"))?;
        Some((p_lock as usize, p_unlock as usize))
    });
    pair.map(|(lock_addr, unlock_addr)| unsafe {
        (std::mem::transmute(lock_addr), std::mem::transmute(unlock_addr))
    })
}

unsafe fn sh_lock_shared(hdata: HANDLE, pid: u32) -> *mut std::ffi::c_void {
    if let Some((lock_fn, _)) = resolve_shlwapi_shared_fns() {
        return lock_fn(hdata, pid);
    }
    std::ptr::null_mut()
}

unsafe fn sh_unlock_shared(pv: *mut std::ffi::c_void) -> bool {
    if let Some((_, unlock_fn)) = resolve_shlwapi_shared_fns() {
        return unlock_fn(pv).as_bool();
    }
    false
}

unsafe extern "system" fn proxy_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    if msg == WM_PAINT {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut paint);
        FillRect(dc, &paint.rcPaint, HBRUSH(GetStockObject(BLACK_BRUSH).0));
        let _ = EndPaint(hwnd, &paint);
        return LRESULT(0);
    }
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA)
        as *mut ProxyState;

    if !ptr.is_null() && msg == WM_COPYDATA {
        if lparam.0 == 0 {
            return LRESULT(0);
        }
        let st = &*ptr;
        let cds = &*(lparam.0 as *const COPYDATASTRUCT);
        if cds.lpData.is_null() {
            return LRESULT(0);
        }
        if cds.dwData == 0 && cds.cbData as usize == std::mem::size_of::<AppBarMsgDataV3>() {
            let amd = &*(cds.lpData as *const AppBarMsgDataV3);
            if amd.abd.cb_size == std::mem::size_of::<AppBarDataV2>() as i32 {
                const ABM_GETSTATE: i32 = 4;
                const ABM_GETTASKBARPOS: i32 = 5;
                const ABM_ACTIVATE: i32 = 6;
                const ABM_WINDOWPOSCHANGED: i32 = 9;
                let mut handled = false;
                let mut handled_res = LRESULT(0);
                match amd.dw_message {
                    ABM_GETTASKBARPOS => {
                        if amd.h_shared_memory != 0 {
                            let shared_ptr = sh_lock_shared(
                                HANDLE(amd.h_shared_memory as isize as *mut _),
                                amd.dw_source_process_id as u32,
                            );
                            if !shared_ptr.is_null() {
                                if let Ok(place) = st.placement.lock() {
                                    let abd = &mut *(shared_ptr as *mut AppBarDataV2);
                                    abd.rc = place.bar_rect;
                                    abd.u_edge = place.bar_edge;
                                    handled = true;
                                    handled_res = LRESULT(1);
                                }
                                let _ = sh_unlock_shared(shared_ptr);
                            }
                        }
                    }
                    ABM_GETSTATE => {
                        let auto_hide = st
                            .placement
                            .lock()
                            .map(|place| place.auto_hide)
                            .unwrap_or(false);
                        handled = true;
                        handled_res = LRESULT(if auto_hide { 1 } else { 0 });
                    }
                    ABM_ACTIVATE | ABM_WINDOWPOSCHANGED => {
                        handled = true;
                        handled_res = LRESULT(1);
                    }
                    _ => {}
                }
                if handled {
                    return handled_res;
                }
                if let Some(exp) = crate::native::find_explorer_shell_tray() {
                    if exp != hwnd && !exp.0.is_null() {
                        let mut res = 0usize;
                        let _ = SendMessageTimeoutW(
                            exp,
                            WM_COPYDATA,
                            wparam,
                            lparam,
                            SMTO_ABORTIFHUNG,
                            1000,
                            Some(&mut res),
                        );
                        return LRESULT(res as isize);
                    }
                }
            } else if let Some(exp) = crate::native::find_explorer_shell_tray() {
                if exp != hwnd && !exp.0.is_null() {
                    let mut res = 0usize;
                    let _ = SendMessageTimeoutW(
                        exp,
                        WM_COPYDATA,
                        wparam,
                        lparam,
                        SMTO_ABORTIFHUNG,
                        1000,
                        Some(&mut res),
                    );
                    return LRESULT(res as isize);
                }
            }
        } else if cds.dwData == 1 && cds.cbData as usize >= std::mem::size_of::<ShellTrayDataHeader>() {
            let hdr = &*(cds.lpData as *const ShellTrayDataHeader);
            let handled_ok = handle_notify_icon(&st.icons, hdr);
            if st.notify_target != 0 {
                let _ = PostMessageW(
                    HWND(st.notify_target as *mut _),
                    WM_APP_TRAY_UPDATED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
            let harvest_done = st
                .initial_harvest_until
                .lock()
                .ok()
                .and_then(|g| *g)
                .map(|until| Instant::now() >= until)
                .unwrap_or(true);
            let wire_owner = hdr.nid.hwnd as i32 as isize;
            let owner_alive = wire_owner != 0 && IsWindow(HWND(wire_owner as *mut _)).as_bool();
            if should_forward_notify_to_explorer(hdr.dw_message, harvest_done, owner_alive) {
                if let Some(exp) = crate::native::find_explorer_shell_tray() {
                    if exp != hwnd && !exp.0.is_null() {
                        let mut res = 0usize;
                        let _ = SendMessageTimeoutW(
                            exp,
                            WM_COPYDATA,
                            wparam,
                            lparam,
                            SMTO_ABORTIFHUNG,
                            if harvest_done { 150 } else { 60 },
                            Some(&mut res),
                        );
                    }
                }
            }
            return LRESULT(if handled_ok { 1 } else { 0 });
        } else if cds.dwData == 3 && cds.cbData as usize >= std::mem::size_of::<WinNotifyIconIdentifier>() {
            let id = &*(cds.lpData as *const WinNotifyIconIdentifier);
            let guid_s = format_guid_bytes(&id.guid_item);
            let key = format!("{}:{}", id.hwnd as i32 as isize, id.u_id);
            if let Ok(place) = st.placement.lock() {
                let rc = if !guid_s.is_empty() {
                    place.icon_rects.get(&guid_s).copied()
                } else {
                    None
                }
                .or_else(|| place.icon_rects.get(&key).copied())
                .unwrap_or_else(|| {
                    if place.chevron_rect.right > place.chevron_rect.left {
                        place.chevron_rect
                    } else {
                        RECT {
                            left: (place.bar_rect.right - 120).max(place.bar_rect.left),
                            top: place.bar_rect.top,
                            right: place.bar_rect.right - 80,
                            bottom: place.bar_rect.bottom,
                        }
                    }
                });
                return match id.dw_message {
                    1 => LRESULT(make_lparam(rc.left, rc.top)),
                    2 => LRESULT(make_lparam(rc.right, rc.bottom)),
                    _ => LRESULT(0),
                };
            }
        }
    }

    if msg == WM_NCDESTROY && !ptr.is_null() {
        drop(Box::from_raw(ptr));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub(crate) struct NotifyIconWireInput {
    pub dw_message: u32,
    pub owner_hwnd: isize,
    pub owner_pid: u32,
    pub u_id: u32,
    pub u_flags: u32,
    pub u_callback_message: u32,
    pub raw_guid: String,
    pub tip: String,
    pub hidden_update: Option<bool>,
    pub u_timeout_or_version: u32,
    pub copied_icon: isize,
    pub copied_owner: Option<Arc<OwnedHicon>>,
    pub extracted_pixels: Option<(u32, u32, Arc<Vec<u8>>)>,
}

fn tooltips_compatible_for_uid_dedup(
    tip_a: &str,
    tip_b: &str,
    pix_a: &Option<(u32, u32, Arc<Vec<u8>>)>,
    pix_b: &Option<(u32, u32, Arc<Vec<u8>>)>,
) -> bool {
    tip_a.is_empty()
        || tip_b.is_empty()
        || tip_a == tip_b
        || (pix_a.is_some() && pix_a == pix_b)
}

fn same_pid_entry_is_duplicate(
    existing: &TrayIconEntry,
    owner_pid: u32,
    uid: u32,
    raw_guid: &str,
    tip: &str,
    pixels: &Option<(u32, u32, Arc<Vec<u8>>)>,
) -> bool {
    if owner_pid == 0
        || existing.owner_pid != owner_pid
        || !raw_guid.is_empty()
        || !existing.guid_str.is_empty()
    {
        return false;
    }
    if existing.u_id == uid {
        return tooltips_compatible_for_uid_dedup(
            &existing.tooltip,
            tip,
            &existing.icon_pixels,
            pixels,
        );
    }
    existing.exe_name != "explorer.exe"
        && !tip.is_empty()
        && existing.tooltip == tip
        && existing.icon_pixels.is_some()
        && existing.icon_pixels == *pixels
}

pub(crate) fn dedup_same_pid_twins(list: &mut Vec<TrayIconEntry>) {
    if list.len() < 2 {
        return;
    }
    let mut i = 0usize;
    while i < list.len() {
        let mut j = i + 1;
        while j < list.len() {
            let is_dup = {
                let a = &list[i];
                let b = &list[j];
                same_pid_entry_is_duplicate(
                    a,
                    b.owner_pid,
                    b.u_id,
                    &b.guid_str,
                    &b.tooltip,
                    &b.icon_pixels,
                )
            };
            if is_dup {
                let dropped = list.remove(j);
                let kept = &mut list[i];
                let take_dropped_identity = (dropped.callback_msg != 0 && kept.callback_msg == 0)
                    || (dropped.callback_msg != 0
                        && kept.callback_msg != 0
                        && dropped.owner_hwnd != kept.owner_hwnd);
                if take_dropped_identity {
                    kept.owner_hwnd = dropped.owner_hwnd;
                    kept.u_id = dropped.u_id;
                    kept.key = dropped.key;
                    kept.callback_msg = dropped.callback_msg;
                    kept.version = dropped.version;
                    kept.show_standard_tip = dropped.show_standard_tip;
                }
                if kept.tooltip.is_empty() && !dropped.tooltip.is_empty() {
                    kept.tooltip = dropped.tooltip;
                }
                if kept.icon_pixels.is_none() && dropped.icon_pixels.is_some() {
                    kept.icon_pixels = dropped.icon_pixels;
                    kept.icon_rev = kept.icon_rev.wrapping_add(1).max(1);
                }
                if kept.hicon == 0 && dropped.hicon != 0 {
                    kept.hicon = dropped.hicon;
                    kept.hicon_owner = dropped.hicon_owner;
                }
                if kept.exe_name.is_empty() && !dropped.exe_name.is_empty() {
                    kept.exe_name = dropped.exe_name;
                }
                if kept.exe_path.is_empty() && !dropped.exe_path.is_empty() {
                    kept.exe_path = dropped.exe_path;
                }
            } else {
                j += 1;
            }
        }
        i += 1;
    }
}

pub(crate) fn apply_notify_icon_state_transition(
    list: &mut Vec<TrayIconEntry>,
    input: NotifyIconWireInput,
    resolve_exe: impl Fn(isize) -> (String, String),
) -> bool {
    let owner = input.owner_hwnd;
    let uid = input.u_id;
    let explicit_guid = (input.u_flags & NIF_GUID) != 0 && !input.raw_guid.is_empty();
    let key = format!("{owner}:{uid}");

    let find_pos = |list: &[TrayIconEntry]| -> Option<usize> {
        list.iter().position(|e| {
            (!input.raw_guid.is_empty() && e.guid_str == input.raw_guid)
                || (owner != 0 && e.key == key)
        })
    };

    match input.dw_message {
        NIM_DELETE => {
            if let Some(pos) = find_pos(list) {
                let _ = list.remove(pos);
                true
            } else {
                false
            }
        }
        NIM_SETVERSION => {
            if input.u_timeout_or_version > 4 {
                return false;
            }
            if let Some(pos) = find_pos(list) {
                list[pos].version = input.u_timeout_or_version;
                return true;
            }
            if owner != 0 {
                let mut matches = list.iter().enumerate().filter(|(_, e)| e.owner_hwnd == owner);
                if let (Some((only_pos, _)), None) = (matches.next(), matches.next()) {
                    list[only_pos].version = input.u_timeout_or_version;
                    return true;
                }
            }
            false
        }
        NIM_ADD | NIM_MODIFY => {
            let exact_pos = find_pos(list);
            let same_pid_dup = if exact_pos.is_none() {
                list.iter().position(|e| {
                    same_pid_entry_is_duplicate(
                        e,
                        input.owner_pid,
                        uid,
                        &input.raw_guid,
                        &input.tip,
                        &input.extracted_pixels,
                    )
                })
            } else {
                None
            };
            if let Some(pos) = exact_pos.or(same_pid_dup) {
                let matched_via_same_pid = exact_pos.is_none();
                let allow_owner_switch = !matched_via_same_pid
                    || input.u_callback_message != 0
                    || list[pos].callback_msg == 0;
                let owner_or_uid_changed = {
                    let entry = &list[pos];
                    owner != 0 && allow_owner_switch && (entry.owner_hwnd != owner || entry.u_id != uid)
                };
                let resolved_owner_exe = if owner_or_uid_changed || (owner != 0 && list[pos].exe_path.is_empty()) {
                    Some(resolve_exe(owner))
                } else {
                    None
                };

                let entry = &mut list[pos];
                let old_key = entry.key.clone();
                if input.owner_pid != 0 {
                    entry.owner_pid = input.owner_pid;
                }
                if owner != 0 && allow_owner_switch && (entry.owner_hwnd != owner || entry.u_id != uid) {
                    entry.owner_hwnd = owner;
                    entry.u_id = uid;
                    entry.key = key.clone();
                }
                if explicit_guid || (entry.guid_str.is_empty() && !input.raw_guid.is_empty()) {
                    entry.guid_str = input.raw_guid.clone();
                    if entry.stable_id.is_empty() || entry.stable_id == old_key {
                        entry.stable_id = input.raw_guid.clone();
                    }
                }
                if ((input.u_flags & NIF_MESSAGE) != 0 && input.u_callback_message != 0)
                    || (entry.callback_msg == 0 && input.u_callback_message != 0)
                {
                    entry.callback_msg = input.u_callback_message;
                }
                if (input.u_flags & NIF_TIP) != 0 && !input.tip.is_empty() {
                    entry.tooltip = input.tip;
                }
                if (input.u_flags & NIF_SHOWTIP) != 0 {
                    entry.show_standard_tip = true;
                }
                if let Some((en, ep)) = resolved_owner_exe {
                    if !en.is_empty() && (owner_or_uid_changed || entry.exe_name.is_empty()) {
                        entry.exe_name = en;
                    }
                    if !ep.is_empty() && (owner_or_uid_changed || entry.exe_path.is_empty()) {
                        entry.exe_path = ep;
                    }
                    if entry.guid_str.is_empty() && !entry.exe_name.is_empty() && entry.stable_id == old_key {
                        entry.stable_id = format!("{}:{uid}", entry.exe_name);
                    }
                }
                if let Some(new_owner) = input.copied_owner {
                    entry.hicon = new_owner.0;
                    entry.hicon_owner = Some(new_owner);
                }
                if input.extracted_pixels.is_some() {
                    entry.icon_pixels = input.extracted_pixels;
                    entry.icon_rev = entry.icon_rev.wrapping_add(1).max(1);
                } else if input.copied_icon != 0 {
                    entry.icon_rev = entry.icon_rev.wrapping_add(1).max(1);
                }
                if let Some(h) = input.hidden_update {
                    entry.hidden = h;
                }
                let changed = if input.dw_message == NIM_ADD {
                    true
                } else {
                    entry.callback_msg != 0
                };
                dedup_same_pid_twins(list);
                changed
            } else {
                if owner == 0 {
                    return false;
                }
                let (exe_name, exe_path) = resolve_exe(owner);
                if is_hidden_win11_shell_tray_guid(&input.raw_guid, &exe_path, &input.tip) {
                    return false;
                }
                let has_callback =
                    (input.u_flags & NIF_MESSAGE) != 0 && input.u_callback_message != 0;
                if input.dw_message == NIM_MODIFY && !has_callback {
                    return false;
                }
                if input.dw_message == NIM_ADD
                    || input.copied_icon != 0
                    || input.extracted_pixels.is_some()
                    || !input.tip.is_empty()
                    || input.u_callback_message != 0
                {
                    let guid_str = if explicit_guid {
                        input.raw_guid
                    } else {
                        String::new()
                    };
                    let stable_id = if !guid_str.is_empty() {
                        guid_str.clone()
                    } else if !exe_name.is_empty() {
                        format!("{exe_name}:{uid}")
                    } else {
                        key.clone()
                    };
                    list.push(TrayIconEntry {
                        key,
                        stable_id,
                        owner_hwnd: owner,
                        owner_pid: input.owner_pid,
                        u_id: uid,
                        callback_msg: if (input.u_flags & NIF_MESSAGE) != 0 {
                            input.u_callback_message
                        } else {
                            0
                        },
                        hicon: input.copied_icon,
                        hicon_owner: input.copied_owner,
                        icon_pixels: input.extracted_pixels,
                        icon_rev: 1,
                        tooltip: input.tip,
                        exe_name,
                        exe_path,
                        guid_str,
                        hidden: input.hidden_update.unwrap_or(false),
                        version: 0,
                        show_standard_tip: (input.u_flags & NIF_SHOWTIP) != 0,
                    });
                    dedup_same_pid_twins(list);
                }
                input.dw_message == NIM_ADD
            }
        }
        _ => false,
    }
}

unsafe fn handle_notify_icon(
    icons: &Arc<Mutex<Vec<TrayIconEntry>>>,
    hdr: &ShellTrayDataHeader,
) -> bool {
    let nid = &hdr.nid;
    let owner = nid.hwnd as i32 as isize;
    let mut owner_pid = 0u32;
    if owner != 0 {
        GetWindowThreadProcessId(HWND(owner as *mut _), Some(&mut owner_pid));
    }
    let uid = nid.u_id;
    let raw_guid = format_guid_bytes(&nid.guid_item);

    let (tip, hidden_update, copied_owner, copied_icon, extracted_pixels) =
        if matches!(hdr.dw_message, NIM_ADD | NIM_MODIFY) {
            let tip_len = nid.sz_tip.iter().position(|&c| c == 0).unwrap_or(nid.sz_tip.len());
            let tip = String::from_utf16_lossy(&nid.sz_tip[..tip_len]);
            let hidden_update =
                parse_notify_icon_hidden(nid.u_flags, nid.dw_state, nid.dw_state_mask);
            let raw_icon_h = HICON(nid.h_icon as i32 as isize as *mut _);
            let copied_owner = if (nid.u_flags & NIF_ICON) != 0 && nid.h_icon != 0 {
                windows::Win32::UI::WindowsAndMessaging::CopyIcon(raw_icon_h)
                    .ok()
                    .filter(|h| !h.0.is_null())
                    .map(|h| Arc::new(OwnedHicon(h.0 as isize)))
            } else {
                None
            };
            let copied_icon = copied_owner.as_ref().map(|o| o.0).unwrap_or(0);
            let extracted_pixels = if (nid.u_flags & NIF_ICON) != 0 && nid.h_icon != 0 {
                let try_h = if copied_icon != 0 {
                    HICON(copied_icon as *mut _)
                } else {
                    raw_icon_h
                };
                extract_hicon_premul_bgra(try_h)
                    .or_else(|| {
                        if copied_icon != 0 && try_h != raw_icon_h {
                            extract_hicon_premul_bgra(raw_icon_h)
                        } else {
                            None
                        }
                    })
                    .map(|(w, h, px)| (w, h, Arc::new(px)))
            } else {
                None
            };
            (tip, hidden_update, copied_owner, copied_icon, extracted_pixels)
        } else {
            (String::new(), None, None, 0, None)
        };

    let Ok(mut list) = icons.lock() else {
        return false;
    };
    apply_notify_icon_state_transition(
        &mut list,
        NotifyIconWireInput {
            dw_message: hdr.dw_message,
            owner_hwnd: owner,
            owner_pid,
            u_id: uid,
            u_flags: nid.u_flags,
            u_callback_message: nid.u_callback_message,
            raw_guid,
            tip,
            hidden_update,
            u_timeout_or_version: nid.u_timeout_or_version,
            copied_icon,
            copied_owner,
            extracted_pixels,
        },
        resolve_exe_info_for_hwnd,
    )
}

// ---------- GPU DirectComposition DPI-Aware Tray Overflow Popup with Drag/Drop & Right-Click ----------

const OVERFLOW_ANIM_TIMER: usize = 1;
const OVERFLOW_MENU_TIMER: usize = 2;
const OVERFLOW_CLICK_CLOSE_TIMER: usize = 3;
const OVERFLOW_RECLAIM_FOCUS_TIMER: usize = 4;
const OVERFLOW_OUTSIDE_CLICK_TIMER: usize = 5;
const TRAY_DRAG_THRESHOLD_DIP: f32 = 8.0;
const OVERFLOW_GRID_X: f32 = 14.0;
const OVERFLOW_GRID_Y: f32 = 12.0;
const OVERFLOW_TILE_SIZE: f32 = 40.0;
const OVERFLOW_COLS: usize = 5;
const OVERFLOW_ROWS_VIS: usize = 5;

fn overflow_grid_span(cells: usize, pitch: f32) -> f32 {
    OVERFLOW_TILE_SIZE + cells.saturating_sub(1) as f32 * pitch
}

fn overflow_cell_rect(index: usize, cols: usize, cw: f32, ch: f32) -> HitRect {
    HitRect::new(
        OVERFLOW_GRID_X + (index % cols) as f32 * cw,
        OVERFLOW_GRID_Y + (index / cols) as f32 * ch,
        OVERFLOW_TILE_SIZE,
        OVERFLOW_TILE_SIZE,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncomingDragZone {
    InsidePanel,
    BridgeOrChevron,
    Outside,
}

pub(crate) fn classify_incoming_drag_zone(
    screen_pt: POINT,
    pop_rc: RECT,
    chev_rc: RECT,
    bar_edge_y: i32,
    edge: BarEdge,
    scale: f32,
) -> IncomingDragZone {
    let sc = scale.max(1.0);
    let chev_right_limit = chev_rc.right + (2.0 * sc).round() as i32;
    let in_taskbar_band = match edge {
        BarEdge::Bottom => screen_pt.y >= bar_edge_y,
        BarEdge::Top => screen_pt.y <= bar_edge_y,
    };
    if in_taskbar_band && screen_pt.x > chev_right_limit {
        return IncomingDragZone::Outside;
    }

    let pad = (14.0 * sc).round() as i32;
    let gap_pad = (4.0 * sc).round() as i32;
    let (in_top, in_bot) = match edge {
        BarEdge::Bottom => (pop_rc.top - pad, (pop_rc.bottom + gap_pad).min(bar_edge_y - 1)),
        BarEdge::Top => ((pop_rc.top - gap_pad).max(bar_edge_y + 1), pop_rc.bottom + pad),
    };
    if screen_pt.x >= pop_rc.left - pad
        && screen_pt.x <= pop_rc.right + pad
        && screen_pt.y >= in_top
        && screen_pt.y <= in_bot
    {
        return IncomingDragZone::InsidePanel;
    }

    let chev_pad = (12.0 * sc).round() as i32;
    if screen_pt.x >= chev_rc.left - chev_pad
        && screen_pt.x <= chev_right_limit
        && screen_pt.y >= chev_rc.top - chev_pad
        && screen_pt.y <= chev_rc.bottom + chev_pad
    {
        return IncomingDragZone::BridgeOrChevron;
    }

    let corridor_pad = (12.0 * sc).round() as i32;
    let corr_left = pop_rc.left.min(chev_rc.left) - corridor_pad;
    let corr_right = pop_rc.right.max(chev_rc.right) + corridor_pad;
    let (corr_top, corr_bot) = if screen_pt.x <= chev_right_limit {
        match edge {
            BarEdge::Bottom => (pop_rc.bottom - pad, chev_rc.bottom + chev_pad),
            BarEdge::Top => (chev_rc.top - chev_pad, pop_rc.top + pad),
        }
    } else {
        match edge {
            BarEdge::Bottom => (pop_rc.bottom - pad, bar_edge_y - 1),
            BarEdge::Top => (bar_edge_y + 1, pop_rc.top + pad),
        }
    };
    if screen_pt.x >= corr_left
        && screen_pt.x <= corr_right
        && screen_pt.y >= corr_top
        && screen_pt.y <= corr_bot
    {
        return IncomingDragZone::BridgeOrChevron;
    }
    IncomingDragZone::Outside
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_tray_overflow_grid(
    icon_count: usize,
    layout: TrayOverflowLayout,
    fixed_count: u8,
    scrollable: bool,
    max_w: f32,
    max_h: f32,
    cw: f32,
    ch: f32,
) -> (i32, i32, usize, usize) {
    let cw_eff = cw.max(1.0);
    let ch_eff = ch.max(1.0);
    let fitting_cells = |extent: f32, pad: f32, pitch: f32| {
        (((extent - pad * 2.0 - OVERFLOW_TILE_SIZE) / pitch).floor() as isize).max(0) as usize + 1
    };
    let max_fit_cols = fitting_cells(max_w, OVERFLOW_GRID_X, cw_eff);
    let max_fit_rows = fitting_cells(max_h, OVERFLOW_GRID_Y, ch_eff);
    let target = fixed_count.clamp(2, 10) as usize;

    let (cols, vis_rows) = match layout {
        TrayOverflowLayout::FixedColumns => {
            let cols = target.min(max_fit_cols).max(1);
            let total_rows = if icon_count == 0 {
                1
            } else {
                icon_count.div_ceil(cols)
            };
            let vis_rows = if scrollable {
                total_rows.min(OVERFLOW_ROWS_VIS).min(max_fit_rows)
            } else {
                total_rows.min(max_fit_rows)
            };
            (cols, vis_rows.max(1))
        }
        TrayOverflowLayout::FixedRows => {
            let rows_target = target.min(max_fit_rows).max(1);
            if icon_count == 0 {
                (OVERFLOW_COLS.min(max_fit_cols).max(1), 1)
            } else {
                let cols = icon_count.div_ceil(rows_target).clamp(1, max_fit_cols);
                let total_rows = icon_count.div_ceil(cols);
                let vis_rows = if scrollable {
                    total_rows.min(rows_target).min(max_fit_rows)
                } else {
                    total_rows.min(max_fit_rows)
                };
                (cols, vis_rows.max(1))
            }
        }
    };

    let grid_w = OVERFLOW_GRID_X * 2.0 + overflow_grid_span(cols, cw_eff);
    let w_log = if icon_count == 0 {
        (grid_w.max(200.0).ceil() as i32).min((max_w.floor() as i32).max(1))
    } else {
        (grid_w.ceil() as i32)
            .max(96)
            .min((max_w.floor() as i32).max(1))
    };
    let grid_h = OVERFLOW_GRID_Y * 2.0 + overflow_grid_span(vis_rows, ch_eff);
    let h_log = (grid_h.ceil() as i32).min((max_h.floor() as i32).max(1));
    (w_log, h_log, cols, vis_rows)
}

pub fn resolve_tray_bitmap_cached(
    dc: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    cache: &mut HashMap<(String, bool), (u64, Option<ID2D1Bitmap>)>,
    ic: &TrayIconEntry,
    dark: bool,
) -> Option<ID2D1Bitmap> {
    let key = (ic.key.clone(), dark);
    if let Some((rev, hit)) = cache.get(&key) {
        if *rev == ic.icon_rev {
            return hit.clone();
        }
    }
    let mut bmp = None;
    if let Some((w, h, ref px)) = ic.icon_pixels {
        bmp = bgra_to_d2d_bitmap(dc, w, h, px, Some(dark));
    }
    if bmp.is_none() && ic.hicon != 0 {
        if let Some((w, h, px)) = extract_hicon_premul_bgra(HICON(ic.hicon as *mut _)) {
            bmp = bgra_to_d2d_bitmap(dc, w, h, &px, Some(dark));
        }
    }
    if bmp.is_none() && (!ic.exe_path.is_empty() || ic.owner_hwnd != 0) {
        bmp = extract_d2d_icon(dc, &ic.exe_path, ic.owner_hwnd);
    }
    cache.insert(key, (ic.icon_rev, bmp.clone()));
    bmp
}

pub fn draw_tray_icon_or_fallback(
    dc: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    engine: &RenderEngine,
    cache: &mut HashMap<(String, bool), (u64, Option<ID2D1Bitmap>)>,
    ic: &TrayIconEntry,
    dark: bool,
    pal: &ThemePalette,
    dst: D2D_RECT_F,
) {
    draw_tray_icon_or_fallback_alpha(dc, engine, cache, ic, dark, pal, dst, 1.0);
}

pub fn draw_tray_icon_or_fallback_alpha(
    dc: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    engine: &RenderEngine,
    cache: &mut HashMap<(String, bool), (u64, Option<ID2D1Bitmap>)>,
    ic: &TrayIconEntry,
    dark: bool,
    pal: &ThemePalette,
    dst: D2D_RECT_F,
    opacity: f32,
) {
    let op = opacity.clamp(0.0, 1.0);
    if let Some(bmp) = resolve_tray_bitmap_cached(dc, cache, ic, dark) {
        draw_bitmap_alpha(dc, &bmp, dst, op);
        return;
    }
    let w = (dst.right - dst.left).max(12.0);
    let h = (dst.bottom - dst.top).max(12.0);
    fill_round_rect(
        dc,
        dst.left,
        dst.top,
        w,
        h,
        4.0,
        pal.pill_bg.with_alpha(pal.pill_bg.a * op),
    );
    stroke_round_rect(
        dc,
        dst.left + 0.5,
        dst.top + 0.5,
        w - 1.0,
        h - 1.0,
        4.0,
        1.0,
        pal.accent.with_alpha(0.55 * op),
    );
    let source = if !ic.tooltip.trim().is_empty() {
        ic.tooltip.trim()
    } else if !ic.exe_name.trim().is_empty() {
        ic.exe_name.trim()
    } else {
        "?"
    };
    let badge: String = source
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "\u{E74C}".to_string());
    let fmt = if badge.starts_with('\u{E74C}') {
        &engine.fonts.icon_xs
    } else {
        &engine.fonts.caption_bold
    };
    draw_text(
        dc,
        &badge,
        fmt,
        dst.left,
        dst.top,
        w,
        h,
        pal.accent.with_alpha(pal.accent.a * op),
    );
}

pub struct TrayOverflowPopup {
    pub hwnd: HWND,
    engine: Arc<RenderEngine>,
    surface: DCompSurface,
    surface_gen: u64,
    notify_hwnd: HWND,
    pub visible: bool,
    pub owner_bar_idx: Option<usize>,
    pub escape_focus_hwnd: HWND,
    pub last_deactivated_at: Option<Instant>,
    last_mat_sig: Option<(bool, BackdropMaterial)>,
    hit_items: Vec<(HitRect, TrayIconEntry)>,
    icon_bitmaps: HashMap<(String, bool), (u64, Option<ID2D1Bitmap>)>,
    hovered: Option<usize>,
    drag_id: Option<String>,
    drag_key: Option<String>,
    drag_start_scr: POINT,
    drag_active: bool,
    drag_cursor_log: (f32, f32),
    drag_grab_off: (f32, f32),
    drag_outside: bool,
    incoming_drag: bool,
    drag_lift: Spring,
    pop_spring: Spring,
    offset_x: Vec<Spring>,
    offset_y: Vec<Spring>,
    last_frame: Instant,
    anim_timer_running: bool,
    menu_guard_until: Option<Instant>,
    menu_owner_pid: u32,
    menu_owner_tid: u32,
    menu_owner_hwnd: isize,
    menu_pre_existing_popups: HashSet<isize>,
    menu_anchor_rc: RECT,
    menu_seen_popup: bool,
    menu_repositioned: bool,
    menu_absent_ticks: u8,
    menu_started_at: Option<Instant>,
    pub(crate) pending_click_close: bool,
    shown_at: Option<Instant>,
    show_focus_reclaims: u8,
    outside_prev_btn_down: bool,
    last_click: Option<(String, Instant)>,
    scroll_row: usize,
    last_icons: Vec<TrayIconEntry>,
    last_anchor_x: i32,
    last_anchor_y: i32,
    last_mon: Option<MonitorDesc>,
    placement_store: Option<Arc<Mutex<TrayPlacementState>>>,
    scale: f32,
    edge: BarEdge,
    dark: bool,
    opacity: f32,
    material: BackdropMaterial,
    lang: Lang,
    pal: ThemePalette,
    inner_gap: f32,
    layout_mode: TrayOverflowLayout,
    fixed_count: u8,
    scrollable: bool,
    pub pending_actions: Vec<OverflowAction>,
}

static OVERFLOW_ACTIVE_PTR: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

impl TrayOverflowPopup {
    pub fn new(engine: Arc<RenderEngine>, notify_hwnd: HWND) -> Option<Self> {
        unsafe {
            let cls = to_wide("BattenTrayOverflow");
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let wc = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(overflow_wndproc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let title = to_wide("TrayOverflow");
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                260,
                200,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;
            let surface = DCompSurface::new_popup(&engine, hwnd, 1, 1).ok()?;
            apply_window_material(hwnd, true, BackdropMaterial::Mica, true);
            let _ = ShowWindow(hwnd, SW_HIDE);
            Some(Self {
                hwnd,
                engine,
                surface,
                surface_gen: 0,
                notify_hwnd,
                visible: false,
                owner_bar_idx: None,
                escape_focus_hwnd: HWND::default(),
                last_deactivated_at: None,
                last_mat_sig: None,
                hit_items: Vec::new(),
                icon_bitmaps: HashMap::new(),
                hovered: None,
                drag_id: None,
                drag_key: None,
                drag_start_scr: POINT::default(),
                drag_active: false,
                drag_cursor_log: (0.0, 0.0),
                drag_grab_off: (0.0, 0.0),
                drag_outside: false,
                incoming_drag: false,
                drag_lift: Spring::new(0.0, 0.14, 0.12),
                pop_spring: Spring::pop(1.0),
                offset_x: Vec::new(),
                offset_y: Vec::new(),
                last_frame: Instant::now(),
                anim_timer_running: false,
                menu_guard_until: None,
                menu_owner_pid: 0,
                menu_owner_tid: 0,
                menu_owner_hwnd: 0,
                menu_pre_existing_popups: HashSet::new(),
                menu_anchor_rc: RECT::default(),
                menu_seen_popup: false,
                menu_repositioned: false,
                menu_absent_ticks: 0,
                menu_started_at: None,
                pending_click_close: false,
                shown_at: None,
                show_focus_reclaims: 0,
                outside_prev_btn_down: false,
                last_click: None,
                scroll_row: 0,
                last_icons: Vec::new(),
                last_anchor_x: 0,
                last_anchor_y: 0,
                last_mon: None,
                placement_store: None,
                scale: 1.0,
                edge: BarEdge::Bottom,
                dark: true,
                opacity: 0.78,
                material: BackdropMaterial::Mica,
                lang: Lang::ZhCn,
                pal: ThemePalette::for_mode(true, 0.78, BackdropMaterial::Mica),
                inner_gap: 6.0,
                layout_mode: TrayOverflowLayout::FixedColumns,
                fixed_count: 5,
                scrollable: false,
                pending_actions: Vec::new(),
            })
        }
    }

    pub fn bind_ptr(&mut self) {
        OVERFLOW_ACTIVE_PTR.store(self as *mut Self as isize, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn set_placement_store(&mut self, store: Arc<Mutex<TrayPlacementState>>) {
        self.placement_store = Some(store);
    }

    pub fn was_just_deactivated(&self, window: Duration) -> bool {
        self.last_deactivated_at
            .map(|t| t.elapsed() <= window)
            .unwrap_or(false)
    }

    pub fn clear_deactivated(&mut self) {
        self.last_deactivated_at = None;
    }

    fn apply_pop_transform(&self) {
        let s = self.pop_spring.value.clamp(0.88, 1.03);
        let prog = ((1.0 - s) / 0.07).clamp(0.0, 1.0);
        let dir = match self.edge {
            BarEdge::Top => -1.0,
            BarEdge::Bottom => 1.0,
        };
        let dy = prog * 12.0 * self.scale * dir;
        self.surface.set_visual_transform(s, 0.0, dy, 1.0);
    }

    fn sync_springs(&mut self) {
        let n = self.last_icons.len();
        while self.offset_x.len() < n {
            self.offset_x.push(Spring::new(0.0, 0.16, 0.08));
        }
        self.offset_x.truncate(n);
        while self.offset_y.len() < n {
            self.offset_y.push(Spring::new(0.0, 0.16, 0.08));
        }
        self.offset_y.truncate(n);
    }

    fn ensure_anim_timer(&mut self) {
        if !self.anim_timer_running {
            self.last_frame = Instant::now();
            let hz = self.last_mon.as_ref().map(|m| m.refresh_hz).unwrap_or(60);
            let interval = crate::native::frame_interval_ms(hz);
            unsafe {
                let _ = SetTimer(self.hwnd, OVERFLOW_ANIM_TIMER, interval, None);
            }
            self.anim_timer_running = true;
        }
    }

    fn stop_anim_timer(&mut self) {
        if self.anim_timer_running {
            unsafe {
                let _ = KillTimer(self.hwnd, OVERFLOW_ANIM_TIMER);
            }
            self.anim_timer_running = false;
        }
    }

    fn clear_menu_guard(&mut self) {
        self.menu_guard_until = None;
        self.menu_owner_pid = 0;
        self.menu_owner_tid = 0;
        self.menu_owner_hwnd = 0;
        self.menu_pre_existing_popups.clear();
        self.menu_seen_popup = false;
        self.menu_repositioned = false;
        self.menu_absent_ticks = 0;
        self.menu_started_at = None;
        unsafe {
            let _ = KillTimer(self.hwnd, OVERFLOW_MENU_TIMER);
        }
    }

    #[inline]
    fn cell_w(&self) -> f32 {
        40.0 + self.inner_gap.clamp(0.0, 24.0)
    }

    #[inline]
    fn cell_h(&self) -> f32 {
        38.0 + self.inner_gap.clamp(0.0, 24.0)
    }

    fn grid_dims(&self) -> (i32, i32, usize, usize) {
        let cw = self.cell_w();
        let ch = self.cell_h();
        let (max_w, max_h) = self
            .last_mon
            .as_ref()
            .map(|m| {
                let wa = m.work_area();
                let sc = m.scale().max(1.0);
                let wa_w = ((wa.right - wa.left) as f32 / sc).max(1.0);
                let wa_h = ((wa.bottom - wa.top) as f32 / sc).max(1.0);
                let mx = (wa_w / 6.0).clamp(0.0, 8.0) * 2.0;
                let my = (wa_h / 6.0).clamp(0.0, 8.0) * 2.0;
                ((wa_w - mx).max(1.0), (wa_h - my).max(1.0))
            })
            .unwrap_or((1920.0, 1080.0));
        compute_tray_overflow_grid(
            self.last_icons.len(),
            self.layout_mode,
            self.fixed_count,
            self.scrollable,
            max_w,
            max_h,
            cw,
            ch,
        )
    }

    pub fn refresh_theme_if_visible(&mut self, cfg: &Config) {
        let layout_changed = self.layout_mode != cfg.tray_overflow_layout
            || self.fixed_count != cfg.tray_overflow_fixed_count.clamp(2, 10)
            || self.scrollable != cfg.tray_overflow_scrollable
            || (self.inner_gap - cfg.tray_inner_gap.clamp(0.0, 24.0)).abs() > 0.1;
        self.dark = cfg.is_dark();
        self.opacity = cfg.glass_opacity;
        self.material = cfg.material;
        self.lang = Lang::resolve(cfg.language);
        self.pal = ThemePalette::from_config(cfg);
        self.inner_gap = cfg.tray_inner_gap.clamp(0.0, 24.0);
        self.layout_mode = cfg.tray_overflow_layout;
        self.fixed_count = cfg.tray_overflow_fixed_count.clamp(2, 10);
        self.scrollable = cfg.tray_overflow_scrollable;
        if self.visible {
            apply_window_material(self.hwnd, self.dark, self.material, true);
            self.last_mat_sig = Some((self.dark, self.material));
            self.redraw(layout_changed);
        }
    }

    fn screen_rect_for_hit(&self, r: HitRect) -> RECT {
        let mut wr = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut wr);
        }
        let sc = self.scale.max(1.0);
        RECT {
            left: wr.left + (r.x * sc).round() as i32,
            top: wr.top + (r.y * sc).round() as i32,
            right: wr.left + ((r.x + r.w) * sc).round() as i32,
            bottom: wr.top + ((r.y + r.h) * sc).round() as i32,
        }
    }

    fn hovered_icon_key(&self) -> Option<&str> {
        self.hovered
            .and_then(|index| self.hit_items.get(index))
            .map(|(_, icon)| icon.key.as_str())
    }

    fn emit_hover_changed(&mut self) {
        let hovered = self.hovered
            .and_then(|index| self.hit_items.get(index))
            .map(|(rect, icon)| (icon.clone(), self.screen_rect_for_hit(*rect)));
        self.emit_action(OverflowAction::HoverChanged(hovered));
    }

    fn hit_screen_rect(&self, x_log: f32, y_log: f32) -> Option<(TrayIconEntry, RECT)> {
        let (r, ic) = self.hit_items.iter().find(|(r, _)| r.contains(x_log, y_log))?;
        let rc = self.screen_rect_for_hit(*r);
        if let Some(store) = &self.placement_store {
            if let Ok(mut p) = store.lock() {
                p.icon_rects.insert(ic.key.clone(), rc);
                if !ic.guid_str.is_empty() {
                    p.icon_rects.insert(ic.guid_str.clone(), rc);
                }
            }
        }
        Some((ic.clone(), rc))
    }

    pub fn update_icons_if_visible(
        &mut self,
        icons: &[TrayIconEntry],
        all_live_keys: &HashSet<&str>,
        inner_gap: f32,
    ) {
        if self.drag_active {
            if let Some(dk) = self.drag_key.clone() {
                let incoming_map: HashMap<&str, &TrayIconEntry> =
                    icons.iter().map(|ic| (ic.key.as_str(), ic)).collect();
                let mut placed: HashSet<String> = HashSet::with_capacity(icons.len() + 1);
                let mut merged = Vec::with_capacity(icons.len() + 1);
                for old in &self.last_icons {
                    if let Some(&fresh) = incoming_map.get(old.key.as_str()) {
                        merged.push(fresh.clone());
                        placed.insert(old.key.clone());
                    } else if self.incoming_drag
                        && old.key == dk
                        && all_live_keys.contains(dk.as_str())
                    {
                        merged.push(old.clone());
                        placed.insert(old.key.clone());
                    }
                }
                for ic in icons {
                    if placed.insert(ic.key.clone()) {
                        merged.push(ic.clone());
                    }
                }
                self.last_icons = merged;
            } else {
                self.last_icons = icons.to_vec();
            }
        } else {
            self.last_icons = icons.to_vec();
        }
        let icon_keys: HashSet<&str> = self.last_icons.iter().map(|ic| ic.key.as_str()).collect();
        self.icon_bitmaps
            .retain(|(k, _), _| icon_keys.contains(k.as_str()));
        if let Some(ref dkey) = self.drag_key {
            let drag_still_present = all_live_keys.contains(dkey.as_str())
                && self.last_icons.iter().any(|ic| &ic.key == dkey);
            if !drag_still_present {
                self.drag_id = None;
                self.drag_key = None;
                self.drag_active = false;
                self.drag_outside = false;
                self.incoming_drag = false;
                self.drag_lift.snap(0.0);
                self.drag_lift.set_target(0.0);
                unsafe {
                    if windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == self.hwnd {
                        let _ = ReleaseCapture();
                    }
                }
                self.emit_action(OverflowAction::DragPromoteCancel);
                self.emit_action(OverflowAction::DragOutsideState(false));
            }
        }
        if self.visible && !self.drag_active {
            let previous_hover = self.hovered_icon_key().map(str::to_owned);
            let prev_len = self.hit_items.len();
            let gap_changed = (self.inner_gap - inner_gap).abs() > 0.1;
            self.inner_gap = inner_gap.clamp(0.0, 24.0);
            self.sync_springs();
            self.redraw_positioned(gap_changed || prev_len != self.last_icons.len(), false);
            let current_hover = self.hovered_icon_key();
            if current_hover != previous_hover.as_deref() {
                if current_hover.is_none() {
                    self.hovered = None;
                }
                self.emit_hover_changed();
            }
        }
    }

    pub fn render_and_show(
        &mut self,
        icons: &[TrayIconEntry],
        anchor_x: i32,
        anchor_y: i32,
        mon: &MonitorDesc,
        cfg: &Config,
    ) {
        clear_pending_tray_click_layer();
        self.clear_menu_guard();
        self.stop_anim_timer();
        self.incoming_drag = false;
        self.last_icons = icons.to_vec();
        self.last_anchor_x = anchor_x;
        self.last_anchor_y = anchor_y;
        self.last_mon = Some(mon.clone());
        self.scale = mon.scale();
        self.edge = cfg.bar_edge;
        self.dark = cfg.is_dark();
        self.opacity = cfg.glass_opacity;
        self.material = cfg.material;
        self.lang = Lang::resolve(cfg.language);
        self.pal = ThemePalette::from_config(cfg);
        self.inner_gap = cfg.tray_inner_gap.clamp(0.0, 24.0);
        self.layout_mode = cfg.tray_overflow_layout;
        self.fixed_count = cfg.tray_overflow_fixed_count.clamp(2, 10);
        self.scrollable = cfg.tray_overflow_scrollable;
        self.scroll_row = 0;
        if self.hovered.take().is_some() {
            self.emit_action(OverflowAction::HoverChanged(None));
        }
        self.drag_id = None;
        self.drag_key = None;
        self.drag_active = false;
        self.drag_outside = false;
        self.last_deactivated_at = None;
        self.pending_click_close = false;
        self.shown_at = None;
        self.show_focus_reclaims = 0;
        self.last_click = None;
        unsafe {
            let _ = KillTimer(self.hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
            let _ = KillTimer(self.hwnd, OVERFLOW_RECLAIM_FOCUS_TIMER);
            let _ = KillTimer(self.hwnd, OVERFLOW_OUTSIDE_CLICK_TIMER);
        }
        self.drag_lift.snap(0.0);
        self.pop_spring.snap(if cfg.animations_enabled { 0.93 } else { 1.0 });
        self.pop_spring.set_target(1.0);
        self.offset_x.clear();
        self.offset_y.clear();
        self.sync_springs();
        self.apply_pop_transform();
        if !self.redraw_positioned(true, true) && !self.visible {
            return;
        }
        self.visible = true;
        self.shown_at = Some(Instant::now());
        self.show_focus_reclaims = 0;
        self.outside_prev_btn_down = unsafe { any_mouse_button_down_tray() };
        unsafe {
            let _ = SetTimer(self.hwnd, OVERFLOW_OUTSIDE_CLICK_TIMER, 30, None);
        }
        if cfg.animations_enabled {
            self.ensure_anim_timer();
        }
        self.emit_action(OverflowAction::VisibilityChanged);
    }

    /// Auto-opens overflow popup without activating it when dragging a taskbar tray icon onto `^`,
    /// letting the user continue moving seamlessly into any grid cell inside the overflow panel.
    pub fn open_for_incoming_drag(
        &mut self,
        existing_overflow: &[TrayIconEntry],
        incoming: TrayIconEntry,
        anchor_x: i32,
        anchor_y: i32,
        mon: &MonitorDesc,
        cfg: &Config,
    ) {
        self.clear_menu_guard();
        self.stop_anim_timer();
        self.last_icons = existing_overflow
            .iter()
            .filter(|e| e.key != incoming.key)
            .cloned()
            .collect();
        self.drag_id = Some(incoming.stable_id.clone());
        self.drag_key = Some(incoming.key.clone());
        self.last_icons.push(incoming);
        self.last_anchor_x = anchor_x;
        self.last_anchor_y = anchor_y;
        self.last_mon = Some(mon.clone());
        self.scale = mon.scale();
        self.edge = cfg.bar_edge;
        self.dark = cfg.is_dark();
        self.opacity = cfg.glass_opacity;
        self.material = cfg.material;
        self.lang = Lang::resolve(cfg.language);
        self.pal = ThemePalette::from_config(cfg);
        self.inner_gap = cfg.tray_inner_gap.clamp(0.0, 24.0);
        self.layout_mode = cfg.tray_overflow_layout;
        self.fixed_count = cfg.tray_overflow_fixed_count.clamp(2, 10);
        self.scrollable = cfg.tray_overflow_scrollable;
        self.scroll_row = 0;
        if self.hovered.take().is_some() {
            self.emit_action(OverflowAction::HoverChanged(None));
        }
        self.incoming_drag = true;
        self.drag_active = true;
        self.drag_outside = true;
        self.last_deactivated_at = None;
        self.pop_spring.snap(1.0);
        self.surface.set_visual_transform(1.0, 0.0, 0.0, 1.0);
        self.drag_lift.snap(0.0);
        self.drag_lift.set_target(1.0);
        self.offset_x.clear();
        self.offset_y.clear();
        self.sync_springs();
        let (w_log, h_log, _cols, _vis_rows) = self.grid_dims();
        self.drag_cursor_log = (w_log as f32 * 0.5, (h_log as f32 - 36.0).max(20.0));
        if !self.redraw_positioned(true, false) && !self.visible {
            self.incoming_drag = false;
            self.drag_id = None;
            self.drag_key = None;
            self.drag_active = false;
            self.drag_outside = false;
            return;
        }
        self.visible = true;
        self.ensure_anim_timer();
        self.emit_action(OverflowAction::VisibilityChanged);
    }

    pub fn is_point_in_or_near(&self, screen_x: i32, screen_y: i32, pad_dip: f32) -> bool {
        if !self.visible {
            return false;
        }
        let mut wr = RECT::default();
        unsafe {
            if GetWindowRect(self.hwnd, &mut wr).is_err() {
                return false;
            }
        }
        let pad = (pad_dip * self.scale.max(1.0)).round() as i32;
        screen_x >= wr.left - pad
            && screen_x <= wr.right + pad
            && screen_y >= wr.top - pad
            && screen_y <= wr.bottom + pad
    }

    /// Updates continuous incoming drag position & 2D grid reordering from taskbar cursor capture.
    pub fn update_incoming_drag(
        &mut self,
        screen_x: i32,
        screen_y: i32,
        chev_rc: RECT,
    ) -> IncomingDragZone {
        if !self.visible || !self.incoming_drag {
            return IncomingDragZone::Outside;
        }
        let mut wr = RECT::default();
        unsafe {
            if GetWindowRect(self.hwnd, &mut wr).is_err() {
                return IncomingDragZone::Outside;
            }
        }
        let sc = self.scale.max(1.0);
        let zone = classify_incoming_drag_zone(
            POINT { x: screen_x, y: screen_y },
            wr,
            chev_rc,
            self.last_anchor_y,
            self.edge,
            sc,
        );
        match zone {
            IncomingDragZone::Outside => return IncomingDragZone::Outside,
            IncomingDragZone::BridgeOrChevron => {
                if !self.drag_outside {
                    self.drag_outside = true;
                    self.redraw(false);
                }
                return IncomingDragZone::BridgeOrChevron;
            }
            IncomingDragZone::InsidePanel => {}
        }

        self.drag_outside = false;
        let lx = (screen_x - wr.left) as f32 / sc;
        let ly = (screen_y - wr.top) as f32 / sc;
        let (w_log, h_log, cols, vis_rows) = self.grid_dims();

        self.drag_cursor_log = (
            lx.clamp(14.0, (w_log as f32 - 14.0).max(14.0)),
            ly.clamp(18.0, (h_log as f32 - 20.0).max(18.0)),
        );

        let cw = self.cell_w();
        let ch = self.cell_h();
        if let Some(drag_key) = self.drag_key.clone() {
            let base = self.scroll_row * cols;
            let vis_count = self.last_icons.len().saturating_sub(base).min(cols * vis_rows);
            if vis_count > 0 {
                let col = (((self.drag_cursor_log.0 - OVERFLOW_GRID_X) / cw).floor() as isize)
                    .clamp(0, cols.saturating_sub(1) as isize) as usize;
                let max_r = (vis_count - 1) / cols;
                let row = (((self.drag_cursor_log.1 - OVERFLOW_GRID_Y) / ch).floor() as isize)
                    .clamp(0, max_r as isize) as usize;
                let to_vis = (row * cols + col).min(vis_count - 1);
                let ti = base + to_vis;
                if let Some(gi) = self.last_icons.iter().position(|ic| ic.key == drag_key) {
                    if gi != ti && ti < self.last_icons.len() && gi >= base {
                        self.sync_springs();
                        let g_vis = gi - base;
                        let gx = OVERFLOW_GRID_X + (g_vis % cols) as f32 * cw;
                        let gy = OVERFLOW_GRID_Y + (g_vis / cols) as f32 * ch;
                        let tx = OVERFLOW_GRID_X + (to_vis % cols) as f32 * cw;
                        let ty = OVERFLOW_GRID_Y + (to_vis / cols) as f32 * ch;
                        self.last_icons.swap(gi, ti);
                        self.offset_x.swap(gi, ti);
                        self.offset_y.swap(gi, ti);
                        self.offset_x[gi].value += tx - gx;
                        self.offset_x[gi].target = 0.0;
                        self.offset_y[gi].value += ty - gy;
                        self.offset_y[gi].target = 0.0;
                        self.ensure_anim_timer();
                    }
                }
            }
        }
        self.redraw(false);
        IncomingDragZone::InsidePanel
    }

    pub fn finish_incoming_drag(&mut self, commit: bool) -> Option<Vec<(String, String)>> {
        if !self.incoming_drag {
            return None;
        }
        self.incoming_drag = false;
        self.drag_active = false;
        self.drag_outside = false;
        self.drag_lift.set_target(0.0);
        let id = self.drag_id.take();
        let dkey = self.drag_key.take();
        let _ = id;
        if !commit {
            if let Some(ref k) = dkey {
                self.last_icons.retain(|e| &e.key != k);
            }
            self.hide();
            return None;
        }
        self.sync_springs();
        let (_w_log, _h_log, cols, vis_rows) = self.grid_dims();
        let cw = self.cell_w();
        let ch = self.cell_h();
        if let Some(ref k) = dkey {
            let base = self.scroll_row * cols;
            if let Some(gi) = self.last_icons.iter().position(|ic| &ic.key == k) {
                if gi >= base && gi < base + cols * vis_rows && gi < self.offset_x.len() {
                    let vis = gi - base;
                    let target_cx = OVERFLOW_GRID_X + (vis % cols) as f32 * cw + 20.0;
                    let target_cy = OVERFLOW_GRID_Y + (vis / cols) as f32 * ch + 20.0;
                    self.offset_x[gi].value += self.drag_cursor_log.0 - target_cx;
                    self.offset_x[gi].target = 0.0;
                    self.offset_y[gi].value += self.drag_cursor_log.1 - target_cy;
                    self.offset_y[gi].target = 0.0;
                }
            }
        }
        self.ensure_anim_timer();
        self.redraw(false);
        crate::native::force_activate_window(self.hwnd);
        Some(
            self.last_icons
                .iter()
                .map(|i| (i.key.clone(), i.stable_id.clone()))
                .collect(),
        )
    }

    fn redraw(&mut self, reposition: bool) {
        let _ = self.redraw_positioned(reposition, true);
    }

    fn redraw_positioned(&mut self, reposition: bool, activate: bool) -> bool {
        self.redraw_positioned_inner(reposition, activate, true)
    }

    fn redraw_positioned_inner(&mut self, reposition: bool, activate: bool, allow_recover_retry: bool) -> bool {
        self.sync_springs();
        let (w_log, h_log, cols, vis_rows) = self.grid_dims();
        let total_rows = ((self.last_icons.len() + cols - 1) / cols).max(1);
        let max_scroll = total_rows.saturating_sub(vis_rows);
        self.scroll_row = self.scroll_row.min(max_scroll);

        let sc = self.scale;
        let w_px = (w_log as f32 * sc).round() as i32;
        let h_px = (h_log as f32 * sc).round() as i32;

        let _ = self.surface.resize(w_px, h_px);
        if self.surface.device_generation != self.surface_gen {
            self.surface_gen = self.surface.device_generation;
            self.icon_bitmaps.clear();
        }

        let pal = self.pal;
        let s = strings(self.lang);
        let engine = &self.engine;
        self.hit_items.clear();

        self.surface.begin_draw(sc);
        let dc = &self.surface.dc;
        draw_flyout_surface(dc, w_log as f32, h_log as f32, pal.flyout_tint, &pal, self.material);

        let cw = self.cell_w();
        let ch = self.cell_h();
        let mut floating_icon: Option<TrayIconEntry> = None;

        if self.last_icons.is_empty() {
            draw_text(
                dc,
                s.tray_empty,
                &engine.fonts.body_center,
                14.0,
                18.0,
                (w_log - 28) as f32,
                32.0,
                pal.text_secondary,
            );
        } else {
            let start = self.scroll_row * cols;
            for (idx, ic) in self
                .last_icons
                .iter()
                .skip(start)
                .take(cols * vis_rows)
                .enumerate()
            {
                let base_rect = overflow_cell_rect(idx, cols, cw, ch);
                let ix = base_rect.x;
                let iy = base_rect.y;
                let global_idx = start + idx;
                let is_dragged = self.drag_active
                    && self.drag_key.as_deref() == Some(ic.key.as_str());
                let is_pre_drag = !self.drag_active
                    && self.drag_key.as_deref() == Some(ic.key.as_str());
                let is_hov = !self.drag_active && self.hovered == Some(self.hit_items.len());

                if is_dragged {
                    // Single-owner invariant: show translucent drop-slot preview with ghosted original icon when inside panel,
                    // or faint recess only when dragged outside.
                    if !self.drag_outside {
                        let slot_fill = if self.dark {
                            Rgba::new(255, 255, 255, 0.08)
                        } else {
                            Rgba::new(0, 0, 0, 0.05)
                        };
                        fill_round_rect(dc, ix, iy, 40.0, 40.0, 8.0, slot_fill);
                        stroke_round_rect(
                            dc,
                            ix + 0.5,
                            iy + 0.5,
                            39.0,
                            39.0,
                            8.0,
                            1.0,
                            pal.accent.with_alpha(0.32),
                        );
                        let dst = D2D_RECT_F {
                            left: ix + 10.0,
                            top: iy + 10.0,
                            right: ix + 30.0,
                            bottom: iy + 30.0,
                        };
                        draw_tray_icon_or_fallback_alpha(
                            dc,
                            engine,
                            &mut self.icon_bitmaps,
                            ic,
                            self.dark,
                            &pal,
                            dst,
                            0.42,
                        );
                        floating_icon = Some(ic.clone());
                    } else {
                        fill_round_rect(
                            dc,
                            ix + 2.0,
                            iy + 2.0,
                            36.0,
                            36.0,
                            8.0,
                            pal.card_bg.with_alpha(0.32),
                        );
                    }
                } else {
                    let ox = self.offset_x.get(global_idx).map(|sp| sp.value).unwrap_or(0.0);
                    let oy = self.offset_y.get(global_idx).map(|sp| sp.value).unwrap_or(0.0);
                    let dx = ix + ox;
                    let dy = iy + oy;
                    let feedback = if is_pre_drag {
                        Some(pal.card_active)
                    } else if is_hov {
                        Some(pal.card_hover)
                    } else {
                        None
                    };
                    if let Some(color) = feedback {
                        fill_round_rect(dc, dx, dy, base_rect.w, base_rect.h, 8.0, color);
                    }
                    let dst = D2D_RECT_F {
                        left: dx + 10.0,
                        top: dy + 10.0,
                        right: dx + 30.0,
                        bottom: dy + 30.0,
                    };
                    draw_tray_icon_or_fallback(
                        dc,
                        engine,
                        &mut self.icon_bitmaps,
                        ic,
                        self.dark,
                        &pal,
                        dst,
                    );
                }
                self.hit_items.push((base_rect, ic.clone()));
            }
        }

        // Scrollbar indicator when overflow icons exceed visible rows
        if total_rows > vis_rows {
            let track_h = overflow_grid_span(vis_rows, ch)
                .min((h_log as f32 - OVERFLOW_GRID_Y * 2.0).max(0.0));
            if track_h >= 6.0 {
                let min_thumb_h = track_h.min(18.0);
                let thumb_h = (track_h * (vis_rows as f32 / total_rows as f32)).clamp(min_thumb_h, track_h);
                let frac = if max_scroll > 0 {
                    self.scroll_row as f32 / max_scroll as f32
                } else {
                    0.0
                };
                let ty = OVERFLOW_GRID_Y + frac * (track_h - thumb_h);
                fill_round_rect(dc, w_log as f32 - 6.0, ty, 3.0, thumb_h, 1.5, pal.text_secondary.with_alpha(0.55));
            }
        }

        // Only render floating icon inside the overflow popup when the cursor is inside it (`!self.drag_outside`).
        if let Some(ic) = floating_icon.filter(|_| !self.drag_outside) {
            let lift = self.drag_lift.value.clamp(0.0, 1.3);
            let scale = 1.0 + 0.16 * lift;
            let max_icon = ((w_log as f32 - 8.0).min(h_log as f32 - 8.0)).clamp(12.0, 28.0);
            let icon_sz = (20.0 * scale).min(max_icon);
            let bx = 10.0f32.min((w_log as f32) * 0.5);
            let by = 10.0f32.min((h_log as f32) * 0.5);
            let cx = self.drag_cursor_log.0.clamp(bx, ((w_log as f32) - bx).max(bx));
            let cy = self.drag_cursor_log.1.clamp(by, ((h_log as f32) - by).max(by));
            let dst = D2D_RECT_F {
                left: cx - icon_sz * 0.5,
                top: cy - icon_sz * 0.5,
                right: cx + icon_sz * 0.5,
                bottom: cy + icon_sz * 0.5,
            };
            draw_tray_icon_or_fallback(
                dc,
                engine,
                &mut self.icon_bitmaps,
                &ic,
                self.dark,
                &pal,
                dst,
            );
        }

        let present_ok = self.surface.end_and_present().is_ok();
        if self.surface.device_generation != self.surface_gen {
            self.surface_gen = self.surface.device_generation;
            self.icon_bitmaps.clear();
        }
        let need_redraw = !present_ok || self.surface.needs_recover_redraw;
        if need_redraw && allow_recover_retry {
            self.surface.needs_recover_redraw = false;
            return self.redraw_positioned_inner(reposition, activate, false);
        }
        self.surface.needs_recover_redraw = false;
        if need_redraw && !self.visible {
            return false;
        }
        let mat_sig = (self.dark, self.material);
        if self.last_mat_sig != Some(mat_sig) {
            apply_window_material(self.hwnd, self.dark, self.material, true);
            self.last_mat_sig = Some(mat_sig);
        }

        if reposition {
            let mon_bounds = self.last_mon.as_ref().map(|m| m.work_area()).unwrap_or(RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            });
            let pad = (8.0 * sc).round() as i32;
            let px = (self.last_anchor_x - w_px / 2)
                .clamp(mon_bounds.left + pad, (mon_bounds.right - w_px - pad).max(mon_bounds.left + pad));
            let py = match self.edge {
                BarEdge::Top => (self.last_anchor_y + pad).clamp(
                    mon_bounds.top + pad,
                    (mon_bounds.bottom - h_px - pad).max(mon_bounds.top + pad),
                ),
                BarEdge::Bottom => (self.last_anchor_y - h_px - pad).clamp(
                    mon_bounds.top + pad,
                    (mon_bounds.bottom - h_px - pad).max(mon_bounds.top + pad),
                ),
            };
            let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    px,
                    py,
                    w_px,
                    h_px,
                    SWP_SHOWWINDOW | if activate { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOACTIVATE },
                );
            }
            if activate && unsafe { GetForegroundWindow() != self.hwnd } {
                crate::native::force_activate_window(self.hwnd);
            }
        }
        if self.visible || reposition {
            if let Some(store) = &self.placement_store {
                if let Ok(mut p) = store.lock() {
                    let mut wr = RECT::default();
                    if unsafe { GetWindowRect(self.hwnd, &mut wr).is_ok() } {
                        let sc_eff = sc.max(1.0);
                        for (r, ic) in &self.hit_items {
                            let rc = RECT {
                                left: wr.left + (r.x * sc_eff).round() as i32,
                                top: wr.top + (r.y * sc_eff).round() as i32,
                                right: wr.left + ((r.x + r.w) * sc_eff).round() as i32,
                                bottom: wr.top + ((r.y + r.h) * sc_eff).round() as i32,
                            };
                            p.icon_rects.insert(ic.key.clone(), rc);
                            if !ic.guid_str.is_empty() {
                                p.icon_rects.insert(ic.guid_str.clone(), rc);
                            }
                        }
                    }
                }
            }
        }
        !need_redraw
    }

    fn record_icon_placement(&self, entry: &TrayIconEntry, rc: RECT) {
        if let Some(store) = &self.placement_store {
            if let Ok(mut p) = store.lock() {
                p.icon_rects.insert(entry.key.clone(), rc);
                if !entry.guid_str.is_empty() {
                    p.icon_rects.insert(entry.guid_str.clone(), rc);
                }
            }
        }
    }

    pub fn hide(&mut self) {
        let was_outside = self.drag_outside;
        self.clear_menu_guard();
        self.stop_anim_timer();
        self.pending_click_close = false;
        self.shown_at = None;
        self.show_focus_reclaims = 0;
        self.last_click = None;
        unsafe {
            let _ = KillTimer(self.hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
            let _ = KillTimer(self.hwnd, OVERFLOW_RECLAIM_FOCUS_TIMER);
            let _ = KillTimer(self.hwnd, OVERFLOW_OUTSIDE_CLICK_TIMER);
        }
        if self.hovered.take().is_some() {
            self.emit_action(OverflowAction::HoverChanged(None));
        }
        self.incoming_drag = false;
        self.drag_id = None;
        self.drag_key = None;
        self.drag_active = false;
        self.drag_outside = false;
        self.drag_lift.snap(0.0);
        if was_outside {
            self.emit_action(OverflowAction::DragPromoteCancel);
            self.emit_action(OverflowAction::DragOutsideState(false));
        }
        if self.visible {
            self.visible = false;
            self.owner_bar_idx = None;
            let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
            unsafe {
                if GetCapture() == self.hwnd {
                    let _ = ReleaseCapture();
                }
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            drop(_guard);
            self.emit_action(OverflowAction::VisibilityChanged);
        }
        self.surface.shrink_for_hide();
    }

    pub fn cancel_stuck_drag_if_any(&mut self) {
        if self.incoming_drag
            || (self.drag_key.is_none()
                && self.drag_id.is_none()
                && !self.drag_active
                && !self.drag_outside)
        {
            return;
        }
        let was_out = self.drag_outside;
        self.drag_id = None;
        self.drag_key = None;
        self.drag_active = false;
        self.drag_outside = false;
        self.drag_lift.snap(0.0);
        unsafe {
            if GetCapture() == self.hwnd {
                let _ = ReleaseCapture();
            }
        }
        if was_out {
            self.emit_action(OverflowAction::DragPromoteCancel);
            self.emit_action(OverflowAction::DragOutsideState(false));
        }
        if self.visible {
            self.redraw(false);
        }
    }

    pub fn owner_monitor_bounds_and_scale(&self) -> (RECT, f32) {
        let bounds = self
            .last_mon
            .as_ref()
            .map(|m| m.bounds)
            .unwrap_or(RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            });
        (bounds, self.scale.max(1.0))
    }

    pub fn is_active_incoming_drag_for(&self, drag_key: &str) -> bool {
        self.visible
            && self.incoming_drag
            && self.drag_key.as_deref() == Some(drag_key)
            && self.last_icons.iter().any(|ic| ic.key == drag_key)
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<TrayIconEntry> {
        self.hit_items.iter().find(|(r, _)| r.contains(x, y)).map(|(_, e)| e.clone())
    }

    fn emit_action(&mut self, act: OverflowAction) {
        self.pending_actions.push(act);
        if !self.notify_hwnd.0.is_null() {
            unsafe {
                let _ = PostMessageW(self.notify_hwnd, WM_APP_OVERFLOW_ACTION, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for TrayOverflowPopup {
    fn drop(&mut self) {
        self.clear_menu_guard();
        self.stop_anim_timer();
        unsafe {
            let _ = KillTimer(self.hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
            let _ = KillTimer(self.hwnd, OVERFLOW_RECLAIM_FOCUS_TIMER);
            let _ = KillTimer(self.hwnd, OVERFLOW_OUTSIDE_CLICK_TIMER);
        }
        let _guard = enter_wndproc_lock(&OVERFLOW_LOCK);
        OVERFLOW_ACTIVE_PTR.store(0, std::sync::atomic::Ordering::SeqCst);
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe fn owner_pid_for_hwnd(owner_hwnd: isize) -> u32 {
    if owner_hwnd == 0 {
        return 0;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(HWND(owner_hwnd as *mut _), Some(&mut pid));
    pid
}

pub fn snapshot_tray_owner_popups(owner_hwnd: isize) -> HashSet<isize> {
    let pid = unsafe { owner_pid_for_hwnd(owner_hwnd) };
    if pid == 0 {
        return HashSet::new();
    }
    unsafe { snapshot_process_popups(HWND::default(), pid) }
}

unsafe fn find_matching_owner_hover_popup(
    owner_hwnd: isize,
    pre_existing: &HashSet<isize>,
    cursor_check: Option<POINT>,
    anchor_check: Option<POINT>,
) -> Option<HWND> {
    let pid = owner_pid_for_hwnd(owner_hwnd);
    if pid == 0 {
        return None;
    }
    struct HoverCtx<'a> {
        pid: u32,
        pre_existing: &'a HashSet<isize>,
        cursor_check: Option<POINT>,
        anchor_check: Option<POINT>,
        found: Option<HWND>,
    }
    unsafe extern "system" fn cb(w: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut HoverCtx<'_>);
        if w.0.is_null()
            || ctx.pre_existing.contains(&(w.0 as isize))
            || !IsWindowVisible(w).as_bool()
        {
            return BOOL(1);
        }
        let mut wpid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut wpid));
        if wpid != ctx.pid {
            return BOOL(1);
        }
        let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
        let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
        if (style & WS_POPUP.0) == 0 || (ex & WS_EX_APPWINDOW.0) != 0 {
            return BOOL(1);
        }
        let mut cls = [0u16; 64];
        let clen = GetClassNameW(w, &mut cls);
        let cname = String::from_utf16_lossy(&cls[..clen as usize]);
        if matches!(
            cname.as_str(),
            "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Progman"
                | "WorkerW"
                | "BattenTooltip"
                | "BattenTrayOverflow"
                | "FluentBarOverlay"
                | "BattenBackdrop"
        ) {
            return BOOL(1);
        }
        let mut rc = RECT::default();
        if GetWindowRect(w, &mut rc).is_err() || rc.right <= rc.left || rc.bottom <= rc.top {
            return BOOL(1);
        }
        if let Some(pt) = ctx.anchor_check {
            if !point_near_tray_rect(pt, rc, 96) || crate::native::is_window_cloaked_native(w) {
                return BOOL(1);
            }
        }
        if let Some(pt) = ctx.cursor_check {
            if point_near_tray_rect(pt, rc, 8) {
                ctx.found = Some(w);
                return BOOL(0);
            }
            return BOOL(1);
        }
        ctx.found = Some(w);
        BOOL(0)
    }
    let mut ctx = HoverCtx {
        pid,
        pre_existing,
        cursor_check,
        anchor_check,
        found: None,
    };
    let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut HoverCtx<'_> as isize));
    ctx.found
}

pub fn find_new_tray_owner_popup(owner_hwnd: isize, pre_existing: &HashSet<isize>) -> Option<HWND> {
    unsafe { find_matching_owner_hover_popup(owner_hwnd, pre_existing, None, None) }
}

pub fn cursor_inside_tray_owner_popup(
    owner_hwnd: isize,
    pre_existing: &HashSet<isize>,
    pt: POINT,
) -> bool {
    unsafe { find_matching_owner_hover_popup(owner_hwnd, pre_existing, Some(pt), None).is_some() }
}

fn point_near_tray_rect(point: POINT, rect: RECT, margin: i32) -> bool {
    point.x >= rect.left.saturating_sub(margin)
        && point.x < rect.right.saturating_add(margin)
        && point.y >= rect.top.saturating_sub(margin)
        && point.y < rect.bottom.saturating_add(margin)
}

struct PendingTrayClickLayer {
    entry: TrayIconEntry,
    owner_hwnd: isize,
    pid: u32,
    tid: u32,
    exe_dir_lower: String,
    anchor: POINT,
    pre_existing: HashSet<isize>,
    pre_existing_visible_windows: HashSet<isize>,
    is_right_click: bool,
    was_double_click: bool,
    escalated_dblclk: bool,
    foreground_nudged: bool,
    requested_at: Instant,
}

struct ActiveTrayPopupLayer {
    hwnd: HWND,
    pid: u32,
    tid: u32,
    restore_non_topmost: bool,
}

#[derive(Default)]
struct TrayPopupLayers {
    click: Option<PendingTrayClickLayer>,
    active: Vec<ActiveTrayPopupLayer>,
}

thread_local! {
    static TRAY_POPUP_LAYERS: std::cell::RefCell<TrayPopupLayers> =
        std::cell::RefCell::new(TrayPopupLayers::default());
}

fn app_install_dir_lower(exe_path: &str) -> String {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Some(parent) = std::path::Path::new(trimmed).parent() else {
        return String::new();
    };
    let dir_l = parent.to_string_lossy().to_ascii_lowercase();
    if dir_l.ends_with("\\windows")
        || dir_l.contains("\\windows\\system32")
        || dir_l.contains("\\windows\\syswow64")
    {
        return String::new();
    }
    dir_l
}

unsafe fn process_exe_dir_matches(pid: u32, exe_dir_lower: &str) -> bool {
    if pid == 0 || exe_dir_lower.is_empty() {
        return false;
    }
    let Ok(proc_handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return false;
    };
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(
        proc_handle,
        PROCESS_NAME_WIN32,
        windows::core::PWSTR(buf.as_mut_ptr()),
        &mut len,
    )
    .is_ok();
    let _ = windows::Win32::Foundation::CloseHandle(proc_handle);
    if !ok || len == 0 {
        return false;
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    app_install_dir_lower(&full) == exe_dir_lower
}

pub(crate) fn is_activatable_tray_window_geometry(
    ex_style: u32,
    width: i32,
    height: i32,
    class_name: &str,
) -> bool {
    if width < 60 || height < 40 {
        return false;
    }
    if (ex_style & WS_EX_NOACTIVATE.0) != 0 {
        return false;
    }
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 && (ex_style & WS_EX_APPWINDOW.0) == 0 {
        return false;
    }
    if matches!(
        class_name,
        "#32768"
            | "tooltips_class32"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Progman"
            | "WorkerW"
    ) || class_name.starts_with("Batten") || class_name.starts_with("FluentBar")
    {
        return false;
    }
    true
}

unsafe fn is_activatable_tray_app_window(w: HWND) -> bool {
    if w.0.is_null()
        || !IsWindowVisible(w).as_bool()
        || IsIconic(w).as_bool()
        || crate::native::is_window_cloaked_native(w)
    {
        return false;
    }
    let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
    let mut rc = RECT::default();
    if GetWindowRect(w, &mut rc).is_err() {
        return false;
    }
    let mut cls = [0u16; 64];
    let clen = GetClassNameW(w, &mut cls);
    let cname = if clen > 0 {
        String::from_utf16_lossy(&cls[..clen as usize])
    } else {
        String::new()
    };
    is_activatable_tray_window_geometry(ex, rc.right - rc.left, rc.bottom - rc.top, &cname)
}

unsafe fn snapshot_process_visible_top_windows(owner_pid: u32, exe_dir_lower: &str) -> HashSet<isize> {
    let set = HashSet::new();
    if owner_pid == 0 {
        return set;
    }
    struct WinSnapCtx<'a> {
        owner_pid: u32,
        own_pid: u32,
        exe_dir_lower: &'a str,
        set: HashSet<isize>,
    }
    unsafe extern "system" fn cb(w: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut WinSnapCtx<'_>);
        if w.0.is_null() {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if (pid == ctx.owner_pid
            || (pid != 0 && pid != ctx.own_pid && process_exe_dir_matches(pid, ctx.exe_dir_lower)))
            && is_activatable_tray_app_window(w)
        {
            ctx.set.insert(w.0 as isize);
        }
        BOOL(1)
    }
    let mut ctx = WinSnapCtx {
        owner_pid,
        own_pid: std::process::id(),
        exe_dir_lower,
        set,
    };
    let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut WinSnapCtx<'_> as isize));
    ctx.set
}

unsafe fn find_newly_shown_process_window(
    owner_pid: u32,
    exe_dir_lower: &str,
    pre_existing: &HashSet<isize>,
) -> Option<HWND> {
    if owner_pid == 0 {
        return None;
    }
    struct NewWinCtx<'a> {
        owner_pid: u32,
        own_pid: u32,
        exe_dir_lower: &'a str,
        pre_existing: &'a HashSet<isize>,
        exact_found: Option<HWND>,
        sibling_found: Option<HWND>,
    }
    unsafe extern "system" fn cb(w: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut NewWinCtx<'_>);
        if w.0.is_null() || ctx.pre_existing.contains(&(w.0 as isize)) {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        let is_exact = pid == ctx.owner_pid;
        let is_sibling = !is_exact
            && pid != 0
            && pid != ctx.own_pid
            && ctx.sibling_found.is_none()
            && process_exe_dir_matches(pid, ctx.exe_dir_lower);
        if !is_exact && !is_sibling {
            return BOOL(1);
        }
        if !is_activatable_tray_app_window(w) {
            return BOOL(1);
        }
        if is_exact {
            ctx.exact_found = Some(w);
            return BOOL(0);
        }
        ctx.sibling_found = Some(w);
        BOOL(1)
    }
    let mut ctx = NewWinCtx {
        owner_pid,
        own_pid: std::process::id(),
        exe_dir_lower,
        pre_existing,
        exact_found: None,
        sibling_found: None,
    };
    let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut NewWinCtx<'_> as isize));
    ctx.exact_found.or(ctx.sibling_found)
}

pub(crate) fn clear_pending_tray_click_layer() {
    TRAY_POPUP_LAYERS.with(|layers| {
        if let Ok(mut layers) = layers.try_borrow_mut() {
            layers.click = None;
        }
    });
}

fn begin_tray_click_layer(entry: &TrayIconEntry, anchor: POINT, msg: u32) {
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(HWND(entry.owner_hwnd as *mut _), Some(&mut pid)) };
    if pid == 0 || pid == std::process::id() {
        return;
    }
    let exe_dir_lower = app_install_dir_lower(&entry.exe_path);
    let pre_existing = snapshot_tray_owner_popups(entry.owner_hwnd);
    let pre_existing_visible_windows =
        unsafe { snapshot_process_visible_top_windows(pid, &exe_dir_lower) };
    TRAY_POPUP_LAYERS.with(|layers| {
        layers.borrow_mut().click = Some(PendingTrayClickLayer {
            entry: entry.clone(),
            owner_hwnd: entry.owner_hwnd,
            pid,
            tid,
            exe_dir_lower,
            anchor,
            pre_existing,
            pre_existing_visible_windows,
            is_right_click: msg == WM_RBUTTONUP,
            was_double_click: msg == WM_LBUTTONDBLCLK,
            escalated_dblclk: false,
            foreground_nudged: false,
            requested_at: Instant::now(),
        });
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn should_escalate_tray_single_click_to_dblclk(
    version: u32,
    is_right_click: bool,
    was_double_click: bool,
    already_escalated: bool,
    had_pre_existing_visible_window: bool,
    has_visible_window_now: bool,
    has_popup_now: bool,
    fg_is_target_pid: bool,
    fg_is_null_or_bar_or_prev: bool,
) -> bool {
    version == 0
        && !is_right_click
        && !was_double_click
        && !already_escalated
        && !had_pre_existing_visible_window
        && !has_visible_window_now
        && !has_popup_now
        && !fg_is_target_pid
        && fg_is_null_or_bar_or_prev
}

pub(crate) fn is_tray_popup_layer(hwnd: HWND) -> bool {
    TRAY_POPUP_LAYERS.with(|layers| {
        layers.try_borrow().is_ok_and(|layers| layers.active.iter().any(|p| p.hwnd == hwnd))
    })
}

const TRAY_POPUP_Z_FLAGS: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(
    SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0 | SWP_ASYNCWINDOWPOS.0,
);

unsafe fn is_topmost(hwnd: HWND) -> bool {
    GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0
}

unsafe fn tray_popup_is_covered(hwnd: HWND, is_bar_layer: &impl Fn(HWND) -> bool) -> bool {
    let mut popup_rect = RECT::default();
    if GetWindowRect(hwnd, &mut popup_rect).is_err() {
        return false;
    }
    let mut preceding = hwnd;
    for _ in 0..128 {
        preceding = GetWindow(preceding, GW_HWNDPREV).unwrap_or_default();
        if preceding.0.is_null() {
            break;
        }
        if is_bar_layer(preceding) && IsWindowVisible(preceding).as_bool() {
            let mut rect = RECT::default();
            let mut intersection = RECT::default();
            if GetWindowRect(preceding, &mut rect).is_ok()
                && windows::Win32::Graphics::Gdi::IntersectRect(&mut intersection, &popup_rect, &rect)
                    .as_bool()
            {
                return true;
            }
        }
    }
    false
}

pub(crate) fn should_nudge_tray_click_foreground(
    is_right_click: bool,
    fg_is_null: bool,
    fg_is_bar_layer: bool,
    fg_matches_prev_external: bool,
) -> bool {
    if fg_is_null || fg_is_bar_layer {
        true
    } else {
        !is_right_click && fg_matches_prev_external
    }
}

fn prepare_tray_click_before_overflow_hide(overflow_hwnd: HWND) -> bool {
    let mut escalate: Option<(TrayIconEntry, POINT)> = None;
    TRAY_POPUP_LAYERS.with(|layers| {
        let Ok(mut layers) = layers.try_borrow_mut() else {
            return;
        };
        let Some(click) = layers.click.as_mut() else {
            return;
        };
        if click.is_right_click || click.pid == 0 {
            return;
        }
        unsafe {
            let _ = AllowSetForegroundWindow(click.pid);
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let new_win = find_newly_shown_process_window(
                click.pid,
                &click.exe_dir_lower,
                &click.pre_existing_visible_windows,
            );
            if let Some(target) = new_win {
                if !click.foreground_nudged {
                    let _ = SetForegroundWindow(target);
                    click.foreground_nudged = true;
                }
                return;
            }
            let popup_now = find_external_tray_popup(
                HWND::default(),
                click.pid,
                click.tid,
                click.owner_hwnd,
                &click.pre_existing,
            )
            .or_else(|| {
                find_matching_owner_hover_popup(
                    click.owner_hwnd,
                    &click.pre_existing,
                    None,
                    Some(click.anchor),
                )
            });
            let fg = GetForegroundWindow();
            let mut fg_pid = 0u32;
            if !fg.0.is_null() {
                GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            }
            let fg_is_target =
                fg_pid == click.pid || process_exe_dir_matches(fg_pid, &click.exe_dir_lower);
            let fg_allows = fg.0.is_null()
                || fg == overflow_hwnd
                || is_tray_popup_layer(fg)
                || fg_pid == std::process::id();
            if should_escalate_tray_single_click_to_dblclk(
                click.entry.version,
                click.is_right_click,
                click.was_double_click,
                click.escalated_dblclk,
                !click.pre_existing_visible_windows.is_empty(),
                false,
                popup_now.is_some(),
                fg_is_target,
                fg_allows,
            ) {
                click.escalated_dblclk = true;
                click.requested_at = Instant::now();
                click.foreground_nudged = false;
                escalate = Some((click.entry.clone(), click.anchor));
            }
        }
    });
    if let Some((entry, anchor)) = escalate {
        forward_tray_mouse_inner(&entry, WM_LBUTTONDBLCLK, anchor, false);
        true
    } else {
        false
    }
}

pub(crate) fn sync_tray_popup_layers(
    enabled: bool,
    hover: Option<(isize, POINT, &HashSet<isize>)>,
    prev_external_fg: Option<HWND>,
    overflow_open_idle: bool,
    is_bar_layer: impl Fn(HWND) -> bool,
) {
    TRAY_POPUP_LAYERS.with(|layers| {
        let mut layers = layers.borrow_mut();
        layers.active.retain(|popup| unsafe {
            let mut pid = 0;
            let tid = GetWindowThreadProcessId(popup.hwnd, Some(&mut pid));
            if pid != popup.pid || tid != popup.tid {
                return false;
            }
            if enabled
                && IsWindowVisible(popup.hwnd).as_bool()
                && !crate::native::is_window_cloaked_native(popup.hwnd)
            {
                if tray_popup_is_covered(popup.hwnd, &is_bar_layer) {
                    let _ = SetWindowPos(popup.hwnd, HWND_TOPMOST, 0, 0, 0, 0, TRAY_POPUP_Z_FLAGS);
                }
                return true;
            }
            if popup.restore_non_topmost {
                let owner = GetWindow(popup.hwnd, GW_OWNER).unwrap_or_default();
                // A newly topmost owner requires its popup to stay topmost too.
                if owner.0.is_null() || !is_topmost(owner) {
                    let _ = SetWindowPos(popup.hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, TRAY_POPUP_Z_FLAGS);
                }
            }
            false
        });

        if !enabled {
            layers.click = None;
            return;
        }
        if layers
            .click
            .as_ref()
            .is_some_and(|click| click.requested_at.elapsed() >= Duration::from_millis(2500))
        {
            layers.click = None;
        }
        let click_hwnd = layers.click.as_ref().and_then(|click| unsafe {
            find_external_tray_popup(
                HWND::default(),
                click.pid,
                click.tid,
                click.owner_hwnd,
                &click.pre_existing,
            )
            .or_else(|| {
                find_matching_owner_hover_popup(
                    click.owner_hwnd,
                    &click.pre_existing,
                    None,
                    Some(click.anchor),
                )
            })
        });
        let hover_hwnd = hover.and_then(|(owner_hwnd, anchor, before)| unsafe {
            find_matching_owner_hover_popup(owner_hwnd, before, None, Some(anchor))
        });

        for hwnd in [click_hwnd, hover_hwnd].into_iter().flatten() {
            unsafe {
                let mut pid = 0;
                let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == 0
                    || pid == std::process::id()
                    || crate::native::is_window_cloaked_native(hwnd)
                {
                    continue;
                }
                if layers.active.iter().any(|p| p.hwnd == hwnd) {
                    continue;
                }
                let was_topmost = is_topmost(hwnd);
                if tray_popup_is_covered(hwnd, &is_bar_layer) {
                    if SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, TRAY_POPUP_Z_FLAGS).is_ok() {
                        layers.active.push(ActiveTrayPopupLayer {
                            hwnd,
                            pid,
                            tid,
                            restore_non_topmost: !was_topmost,
                        });
                    }
                } else if was_topmost {
                    layers.active.push(ActiveTrayPopupLayer {
                        hwnd,
                        pid,
                        tid,
                        restore_non_topmost: false,
                    });
                }
            }
        }

        let mut exposed_escalate: Option<(TrayIconEntry, POINT)> = None;
        let has_popup_now = click_hwnd.is_some();
        if !overflow_open_idle {
            if let Some(click) = layers.click.as_mut() {
                if !click.foreground_nudged {
                    unsafe {
                        let fg = GetForegroundWindow();
                        let mut fg_pid = 0u32;
                        if !fg.0.is_null() {
                            GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                        }
                        let fg_matches_prev_external =
                            !fg.0.is_null() && prev_external_fg.is_some_and(|p| p == fg);
                        let fg_is_target =
                            fg_pid == click.pid || process_exe_dir_matches(fg_pid, &click.exe_dir_lower);
                        if fg_is_target {
                            click.foreground_nudged = true;
                        } else if let Some(target) = find_newly_shown_process_window(
                            click.pid,
                            &click.exe_dir_lower,
                            &click.pre_existing_visible_windows,
                        ) {
                            if should_nudge_tray_click_foreground(
                                click.is_right_click,
                                fg.0.is_null(),
                                is_bar_layer(fg),
                                fg_matches_prev_external,
                            ) {
                                if !click.is_right_click {
                                    let _ = crate::native::force_activate_window(target);
                                } else {
                                    let _ = AllowSetForegroundWindow(click.pid);
                                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                                    let _ = SetForegroundWindow(target);
                                }
                                click.foreground_nudged = true;
                            }
                        } else if click.requested_at.elapsed() >= Duration::from_millis(450) {
                            let fg_allows = fg.0.is_null() || is_bar_layer(fg) || fg_matches_prev_external;
                            if should_escalate_tray_single_click_to_dblclk(
                                click.entry.version,
                                click.is_right_click,
                                click.was_double_click,
                                click.escalated_dblclk,
                                !click.pre_existing_visible_windows.is_empty(),
                                false,
                                has_popup_now,
                                false,
                                fg_allows,
                            ) {
                                click.escalated_dblclk = true;
                                click.requested_at = Instant::now();
                                exposed_escalate = Some((click.entry.clone(), click.anchor));
                            }
                        }
                    }
                }
            }
        }
        drop(layers);
        if let Some((entry, anchor)) = exposed_escalate {
            forward_tray_mouse_inner(&entry, WM_LBUTTONDBLCLK, anchor, false);
        }
    });
}

pub(crate) fn normalize_tooltip_text(raw: &str) -> String {
    raw.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim_end()
        .to_string()
}

pub(crate) fn compute_tooltip_card_size(
    text_w: f32,
    text_h: f32,
    max_card_w: f32,
    max_card_h: f32,
) -> (f32, f32) {
    let cw = (text_w + 24.0).clamp(36.0, max_card_w.max(36.0));
    let ch = (text_h + 18.0).clamp(30.0, max_card_h.max(30.0));
    (cw, ch)
}

pub(crate) fn compute_tooltip_window_pos(
    anchor_rc: RECT,
    card_w_px: i32,
    card_h_px: i32,
    shadow_pad_px: i32,
    prefer_above: bool,
    mon_bounds: RECT,
    gap_px: i32,
) -> (i32, i32) {
    let margin = 8;
    let cx = (anchor_rc.left + anchor_rc.right) / 2;
    let min_x = mon_bounds.left + margin;
    let max_x = (mon_bounds.right - card_w_px - margin).max(min_x);
    let card_x = (cx - card_w_px / 2).clamp(min_x, max_x);

    let above_y = anchor_rc.top - gap_px - card_h_px;
    let below_y = anchor_rc.bottom + gap_px;
    let min_y = mon_bounds.top + margin;
    let max_y = (mon_bounds.bottom - card_h_px - margin).max(min_y);
    let fits_above = above_y >= min_y;
    let fits_below = below_y <= max_y;
    let raw_y = if prefer_above {
        if fits_above || !fits_below {
            above_y
        } else {
            below_y
        }
    } else if fits_below || !fits_above {
        below_y
    } else {
        above_y
    };
    let card_y = raw_y.clamp(min_y, max_y);
    (card_x - shadow_pad_px, card_y - shadow_pad_px)
}

pub struct TrayTooltipPopup {
    pub hwnd: HWND,
    overflow_hwnd: HWND,
    engine: Arc<RenderEngine>,
    surface: DCompSurface,
    surface_gen: u64,
    pub visible: bool,
    last_key: Option<(String, i32, i32, i32, i32, bool, bool, u32)>,
}

impl TrayTooltipPopup {
    pub fn new(engine: Arc<RenderEngine>, overflow_hwnd: HWND) -> Option<Self> {
        unsafe extern "system" fn tooltip_wndproc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_NCHITTEST {
                return LRESULT(HTTRANSPARENT as isize);
            }
            if msg == WM_ERASEBKGND {
                return LRESULT(1);
            }
            if msg == WM_PAINT {
                let _ = ValidateRect(hwnd, None);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        unsafe {
            let cls = to_wide("BattenTooltip");
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(tooltip_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let title = to_wide("TrayTooltip");
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT,
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                220,
                64,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;
            let excl_peek: BOOL = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_EXCLUDED_FROM_PEEK,
                &excl_peek as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
            let surface = DCompSurface::new_popup(&engine, hwnd, 1, 1).ok()?;
            let _ = ShowWindow(hwnd, SW_HIDE);
            Some(Self {
                hwnd,
                overflow_hwnd,
                engine,
                surface,
                surface_gen: 0,
                visible: false,
                last_key: None,
            })
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_or_update(
        &mut self,
        raw_text: &str,
        anchor_rc: RECT,
        mon_bounds: RECT,
        scale: f32,
        prefer_above: bool,
        pal: &ThemePalette,
        dark: bool,
    ) {
        let norm = normalize_tooltip_text(raw_text);
        if norm.is_empty() {
            self.hide();
            return;
        }
        let sc = scale.max(1.0);
        let dpi_q = (sc * 100.0).round() as u32;
        let cache_key = (
            norm.clone(),
            anchor_rc.left,
            anchor_rc.top,
            anchor_rc.right,
            anchor_rc.bottom,
            prefer_above,
            dark,
            dpi_q,
        );
        if self.visible
            && self.last_key.as_ref() == Some(&cache_key)
            && self.surface.device_generation == self.surface_gen
        {
            return;
        }

        let mon_w_log = (mon_bounds.right - mon_bounds.left) as f32 / sc;
        let mon_h_log = (mon_bounds.bottom - mon_bounds.top) as f32 / sc;
        let max_card_w = (mon_w_log - 32.0).clamp(160.0, 360.0);
        let max_card_h = (mon_h_log - 48.0).clamp(80.0, 380.0);
        let max_text_w = (max_card_w - 24.0).max(80.0);
        let max_text_h = (max_card_h - 18.0).max(32.0);
        let Some((tw, th, layout)) = self.engine.measure_text_layout_bounds(
            &norm,
            &self.engine.fonts.tooltip_wrap,
            max_text_w,
            max_text_h,
        ) else {
            return;
        };
        let (card_w, card_h) = compute_tooltip_card_size(tw, th, max_card_w, max_card_h);
        let shadow_pad = 10.0f32;
        let win_w_px = ((card_w + shadow_pad * 2.0) * sc).ceil() as i32;
        let win_h_px = ((card_h + shadow_pad * 2.0) * sc).ceil() as i32;
        let card_w_px = (card_w * sc).round() as i32;
        let card_h_px = (card_h * sc).round() as i32;
        let shadow_pad_px = (shadow_pad * sc).round() as i32;
        let gap_px = (8.0 * sc).round() as i32;

        if self.surface.resize(win_w_px, win_h_px).is_err() {
            return;
        }
        self.surface.begin_draw(sc);
        {
            let dc = &self.surface.dc;
            draw_soft_shadow(
                dc,
                shadow_pad,
                shadow_pad,
                card_w,
                card_h,
                8.0,
                if dark { 0.42 } else { 0.18 },
            );
            fill_round_rect(dc, shadow_pad, shadow_pad, card_w, card_h, 8.0, pal.tooltip_bg);
            stroke_round_rect(
                dc,
                shadow_pad + 0.5,
                shadow_pad + 0.5,
                card_w - 1.0,
                card_h - 1.0,
                8.0,
                1.0,
                pal.border,
            );
            draw_text_layout(
                dc,
                &layout,
                shadow_pad + 12.0,
                shadow_pad + 9.0,
                pal.text_primary,
            );
        }
        if self.surface.end_and_present().is_err() {
            self.surface_gen = 0;
            self.last_key = None;
            return;
        }
        self.surface_gen = self.surface.device_generation;
        self.last_key = Some(cache_key);

        let (wx, wy) = compute_tooltip_window_pos(
            anchor_rc,
            card_w_px,
            card_h_px,
            shadow_pad_px,
            prefer_above,
            mon_bounds,
            gap_px,
        );
        unsafe {
            let insert_after = find_lowest_protected_topmost_above_except(
                self.hwnd,
                mon_bounds,
                self.overflow_hwnd,
            )
            .unwrap_or(HWND_TOPMOST);
            let _ = SetWindowPos(
                self.hwnd,
                insert_after,
                wx,
                wy,
                win_w_px,
                win_h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        self.visible = true;
    }

    pub fn hide(&mut self) {
        self.last_key = None;
        if self.visible {
            self.visible = false;
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.surface.shrink_for_hide();
    }
}

impl Drop for TrayTooltipPopup {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe fn is_candidate_tray_popup(w: HWND, pop_hwnd: HWND, owner_pid: u32) -> bool {
    if w.0.is_null() || w == pop_hwnd || !IsWindowVisible(w).as_bool() {
        return false;
    }
    if owner_pid != 0 {
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid != owner_pid {
            return false;
        }
    }
    let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
    let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
    if (style & WS_POPUP.0) == 0 || (ex & WS_EX_APPWINDOW.0) != 0 {
        return false;
    }
    let mut cls = [0u16; 64];
    let clen = GetClassNameW(w, &mut cls);
    let cname = String::from_utf16_lossy(&cls[..clen as usize]);
    if cname.eq_ignore_ascii_case("tooltips_class32")
        || cname.eq_ignore_ascii_case("Shell_TrayWnd")
        || cname.eq_ignore_ascii_case("Shell_SecondaryTrayWnd")
        || cname.eq_ignore_ascii_case("Progman")
        || cname.eq_ignore_ascii_case("WorkerW")
    {
        return false;
    }
    let mut rc = RECT::default();
    GetWindowRect(w, &mut rc).is_ok() && rc.right > rc.left && rc.bottom > rc.top
}

unsafe fn snapshot_process_popups(pop_hwnd: HWND, owner_pid: u32) -> HashSet<isize> {
    let set = HashSet::new();
    if owner_pid == 0 {
        return set;
    }
    struct SnapCtx {
        pop_hwnd: HWND,
        owner_pid: u32,
        set: HashSet<isize>,
    }
    unsafe extern "system" fn cb(w: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut SnapCtx);
        if is_candidate_tray_popup(w, ctx.pop_hwnd, ctx.owner_pid) {
            ctx.set.insert(w.0 as isize);
        } else if !w.0.is_null() && w != ctx.pop_hwnd && IsWindowVisible(w).as_bool() {
            let mut cls = [0u16; 16];
            let clen = GetClassNameW(w, &mut cls);
            if clen > 0 && String::from_utf16_lossy(&cls[..clen as usize]) == "#32768" {
                let mut mpid = 0u32;
                GetWindowThreadProcessId(w, Some(&mut mpid));
                let owner = GetWindow(w, GW_OWNER).unwrap_or_default();
                let mut opid = 0u32;
                if !owner.0.is_null() {
                    GetWindowThreadProcessId(owner, Some(&mut opid));
                }
                if mpid == ctx.owner_pid || opid == ctx.owner_pid {
                    ctx.set.insert(w.0 as isize);
                }
            }
        }
        BOOL(1)
    }
    let mut ctx = SnapCtx {
        pop_hwnd,
        owner_pid,
        set,
    };
    let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut SnapCtx as isize));
    ctx.set
}

unsafe fn is_owner_classic_menu(owner_tid: u32, owner_hwnd: isize) -> bool {
    if owner_tid == 0 || owner_hwnd == 0 {
        return false;
    }
    let mut gti = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if GetGUIThreadInfo(owner_tid, &mut gti).is_ok() {
        let in_menu = (gti.flags.0 & (GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0)) != 0;
        return in_menu && gti.hwndMenuOwner.0 as isize == owner_hwnd;
    }
    false
}

unsafe fn find_external_tray_popup(
    pop_hwnd: HWND,
    owner_pid: u32,
    owner_tid: u32,
    owner_hwnd: isize,
    pre_existing: &HashSet<isize>,
) -> Option<HWND> {
    if owner_pid == 0 {
        return None;
    }
    let has_owner_identity = owner_tid != 0 || owner_hwnd != 0;
    let matches_owner = |w: HWND, tid: u32, allow_classic_menu: bool| -> bool {
        if !has_owner_identity {
            return true;
        }
        let owner = GetWindow(w, GW_OWNER).unwrap_or_default().0 as isize;
        if owner_hwnd != 0 {
            if owner == owner_hwnd {
                return true;
            }
            if allow_classic_menu && owner == 0 && owner_tid != 0 && tid == owner_tid {
                return is_owner_classic_menu(owner_tid, owner_hwnd);
            }
            return false;
        }
        owner_tid != 0 && tid == owner_tid
    };

    let fg = GetForegroundWindow();
    if !fg.0.is_null() && fg != pop_hwnd && !pre_existing.contains(&(fg.0 as isize)) {
        let mut fcls = [0u16; 16];
        let flen = GetClassNameW(fg, &mut fcls);
        let fg_is_classic_menu = flen > 0 && String::from_utf16_lossy(&fcls[..flen as usize]) == "#32768";
        if fg_is_classic_menu || is_candidate_tray_popup(fg, pop_hwnd, owner_pid) {
            let mut fg_pid = 0u32;
            let fg_tid = GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            if fg_pid == owner_pid {
                return Some(fg);
            }
            let _ = fg_tid;
        }
    }

    let mut cur = POINT::default();
    if GetCursorPos(&mut cur).is_ok() {
        let ptw = WindowFromPoint(cur);
        if !ptw.0.is_null() && ptw != pop_hwnd && IsWindowVisible(ptw).as_bool() {
            let mut pcls = [0u16; 16];
            let plen = GetClassNameW(ptw, &mut pcls);
            let pt_is_classic = plen > 0 && String::from_utf16_lossy(&pcls[..plen as usize]) == "#32768";
            let mut pt_pid = 0u32;
            GetWindowThreadProcessId(ptw, Some(&mut pt_pid));
            if pt_is_classic || pt_pid == owner_pid {
                return Some(ptw);
            }
        }
    }

    struct ProbeCtx<'a> {
        pop_hwnd: HWND,
        owner_pid: u32,
        owner_tid: u32,
        owner_hwnd: isize,
        pre_existing: &'a HashSet<isize>,
        preferred: Option<HWND>,
        menu_fallback: Option<HWND>,
    }
    unsafe extern "system" fn cb(w: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut ProbeCtx<'_>);
        if ctx.pre_existing.contains(&(w.0 as isize)) || w.0.is_null() || w == ctx.pop_hwnd || !IsWindowVisible(w).as_bool() {
            return BOOL(1);
        }
        let mut cls = [0u16; 16];
        let clen = GetClassNameW(w, &mut cls);
        if clen > 0 && String::from_utf16_lossy(&cls[..clen as usize]) == "#32768" {
            let mut mpid = 0u32;
            let mtid = GetWindowThreadProcessId(w, Some(&mut mpid));
            let owner = GetWindow(w, GW_OWNER).unwrap_or_default();
            let mut opid = 0u32;
            if !owner.0.is_null() {
                GetWindowThreadProcessId(owner, Some(&mut opid));
            }
            if mpid == ctx.owner_pid || opid == ctx.owner_pid || (ctx.owner_tid != 0 && mtid == ctx.owner_tid) {
                let owner_raw = owner.0 as isize;
                let exact_owner = if ctx.owner_hwnd != 0 {
                    owner_raw == ctx.owner_hwnd
                        || (owner_raw == 0
                            && ctx.owner_tid != 0
                            && mtid == ctx.owner_tid
                            && is_owner_classic_menu(ctx.owner_tid, ctx.owner_hwnd))
                } else {
                    ctx.owner_tid != 0 && mtid == ctx.owner_tid
                };
                if exact_owner {
                    ctx.preferred = Some(w);
                    return BOOL(0);
                }
                if ctx.menu_fallback.is_none() {
                    ctx.menu_fallback = Some(w);
                }
            } else if ctx.menu_fallback.is_none() {
                ctx.menu_fallback = Some(w);
            }
            return BOOL(1);
        }
        if is_candidate_tray_popup(w, ctx.pop_hwnd, ctx.owner_pid) {
            let tid = GetWindowThreadProcessId(w, None);
            let owner_raw = GetWindow(w, GW_OWNER).unwrap_or_default().0 as isize;
            let exact_owner = if ctx.owner_hwnd != 0 {
                owner_raw == ctx.owner_hwnd
            } else {
                ctx.owner_tid != 0 && tid == ctx.owner_tid
            };
            if exact_owner {
                ctx.preferred = Some(w);
                return BOOL(0);
            }
            if ctx.menu_fallback.is_none() {
                ctx.menu_fallback = Some(w);
            }
        }
        BOOL(1)
    }
    let mut ctx = ProbeCtx {
        pop_hwnd,
        owner_pid,
        owner_tid,
        owner_hwnd,
        pre_existing,
        preferred: None,
        menu_fallback: None,
    };
    let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut ProbeCtx<'_> as isize));
    let _ = matches_owner;
    ctx.preferred.or(ctx.menu_fallback)
}

thread_local! {
    static OVERFLOW_LOCK: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

unsafe extern "system" fn overflow_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    if msg == WM_ERASEBKGND {
        return windows::Win32::Foundation::LRESULT(1);
    }
    if msg == WM_PAINT {
        let _ = ValidateRect(hwnd, None);
        return windows::Win32::Foundation::LRESULT(0);
    }
    let Some(_guard) = try_enter_wndproc_lock(&OVERFLOW_LOCK) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    let raw = OVERFLOW_ACTIVE_PTR.load(std::sync::atomic::Ordering::Relaxed);
    if raw != 0 {
        let pop = &mut *(raw as *mut TrayOverflowPopup);
        let sc = pop.scale.max(1.0);
        match msg {
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                    if !pop.visible {
                        return windows::Win32::Foundation::LRESULT(0);
                    }
                    if pop.drag_key.is_none()
                        && pop.drag_id.is_none()
                        && pop.menu_guard_until.is_none()
                    {
                        if should_ignore_overflow_deactivate_bounce(
                            pop.visible,
                            pop.shown_at.map(|t| t.elapsed()),
                            pop.show_focus_reclaims,
                            pop.pending_click_close,
                            any_mouse_button_down_tray(),
                            any_nav_switch_key_down_tray(),
                        ) {
                            pop.show_focus_reclaims = pop.show_focus_reclaims.saturating_add(1);
                            let _ = SetTimer(hwnd, OVERFLOW_RECLAIM_FOCUS_TIMER, 25, None);
                            return windows::Win32::Foundation::LRESULT(0);
                        }
                        if lparam.0 == 0
                            && !pop.escape_focus_hwnd.0.is_null()
                            && IsWindow(pop.escape_focus_hwnd).as_bool()
                            && IsWindowVisible(pop.escape_focus_hwnd).as_bool()
                        {
                            let mut pt = POINT::default();
                            let mut rc = RECT::default();
                            if GetCursorPos(&mut pt).is_ok()
                                && GetWindowRect(pop.escape_focus_hwnd, &mut rc).is_ok()
                                && pt.x >= rc.left
                                && pt.x < rc.right
                                && pt.y >= rc.top
                                && pt.y < rc.bottom
                            {
                                let _ = SetForegroundWindow(pop.escape_focus_hwnd);
                            }
                        }
                        pop.last_deactivated_at = Some(Instant::now());
                        pop.hide();
                    }
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            WM_KEYDOWN => {
                if wparam.0 == VK_ESCAPE.0 as usize {
                    pop.clear_menu_guard();
                    if !pop.escape_focus_hwnd.0.is_null()
                        && IsWindow(pop.escape_focus_hwnd).as_bool()
                        && IsWindowVisible(pop.escape_focus_hwnd).as_bool()
                    {
                        let _ = SetForegroundWindow(pop.escape_focus_hwnd);
                    }
                    pop.hide();
                    return windows::Win32::Foundation::LRESULT(0);
                }
            }
            WM_TIMER => {
                if wparam.0 == OVERFLOW_ANIM_TIMER {
                    if pop.drag_active && !pop.incoming_drag && !crate::native::is_primary_mouse_button_down() {
                        let drag_id = pop.drag_id.take();
                        let drag_key = pop.drag_key.take();
                        let was_outside = pop.drag_outside;
                        pop.drag_active = false;
                        pop.drag_outside = false;
                        pop.drag_lift.set_target(0.0);
                        if GetCapture() == hwnd {
                            let _ = ReleaseCapture();
                        }
                        pop.emit_action(OverflowAction::DragPromoteCancel);
                        pop.emit_action(OverflowAction::DragOutsideState(false));
                        if was_outside {
                            if let (Some(id), Some(dkey)) = (drag_id, drag_key) {
                                let mut cur = POINT::default();
                                let _ = GetCursorPos(&mut cur);
                                let src_bar = pop.owner_bar_idx;
                                pop.emit_action(OverflowAction::PromoteAt {
                                    id,
                                    key: dkey,
                                    screen_x: cur.x,
                                    screen_y: cur.y,
                                    source_bar_idx: src_bar,
                                });
                            }
                            pop.hide();
                            return windows::Win32::Foundation::LRESULT(0);
                        } else {
                            pop.redraw(false);
                        }
                    }
                    let now = Instant::now();
                    let dt = (now - pop.last_frame).as_secs_f32().clamp(0.002, 0.033);
                    pop.last_frame = now;
                    let mut moving = pop.drag_lift.step(dt);
                    let pop_moving = pop.pop_spring.step(dt);
                    if pop_moving {
                        pop.apply_pop_transform();
                        moving = true;
                    }
                    let mut grid_moving = pop.drag_lift.value > 0.01 && pop.drag_active;
                    for sp in &mut pop.offset_x {
                        sp.set_target(0.0);
                        if sp.step(dt) {
                            moving = true;
                            grid_moving = true;
                        }
                        if sp.value.abs() < 0.05 && sp.velocity.abs() < 0.2 {
                            sp.snap(0.0);
                        }
                    }
                    for sp in &mut pop.offset_y {
                        sp.set_target(0.0);
                        if sp.step(dt) {
                            moving = true;
                            grid_moving = true;
                        }
                        if sp.value.abs() < 0.05 && sp.velocity.abs() < 0.2 {
                            sp.snap(0.0);
                        }
                    }
                    if pop.visible {
                        if grid_moving || pop.drag_active {
                            pop.redraw(false);
                        } else if pop_moving {
                            let _ = pop.surface.commit_transform();
                        }
                    }
                    if !moving && !pop.drag_active {
                        pop.stop_anim_timer();
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                } else if wparam.0 == OVERFLOW_MENU_TIMER {
                    let menu_hwnd_opt = find_external_tray_popup(
                        hwnd,
                        pop.menu_owner_pid,
                        pop.menu_owner_tid,
                        pop.menu_owner_hwnd,
                        &pop.menu_pre_existing_popups,
                    );
                    if let Some(menu_hwnd) = menu_hwnd_opt {
                        pop.menu_seen_popup = true;
                        if !pop.menu_repositioned {
                            let mut mr = RECT::default();
                            if GetWindowRect(menu_hwnd, &mut mr).is_ok() {
                                let ar = pop.menu_anchor_rc;
                                let dx = if mr.right < ar.left {
                                    ar.left - mr.right
                                } else if mr.left > ar.right {
                                    mr.left - ar.right
                                } else {
                                    0
                                };
                                let dy = if mr.bottom < ar.top {
                                    ar.top - mr.bottom
                                } else if mr.top > ar.bottom {
                                    mr.top - ar.bottom
                                } else {
                                    0
                                };
                                if dx > 140 || dy > 140 {
                                    let hmon = MonitorFromRect(&ar, MONITOR_DEFAULTTONEAREST);
                                    let mut mi = MONITORINFO {
                                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                                        ..Default::default()
                                    };
                                    let _ = GetMonitorInfoW(hmon, &mut mi);
                                    let work = mi.rcWork;
                                    let mw = (mr.right - mr.left).max(1);
                                    let mh = (mr.bottom - mr.top).max(1);
                                    let mut nx = if ar.right + mw + 4 <= work.right {
                                        ar.right + 4
                                    } else {
                                        ar.left - mw - 4
                                    };
                                    let mut ny = match pop.edge {
                                        BarEdge::Top => {
                                            if ar.top + mh <= work.bottom {
                                                ar.top
                                            } else {
                                                ar.bottom - mh
                                            }
                                        }
                                        BarEdge::Bottom => {
                                            if ar.bottom - mh >= work.top {
                                                ar.bottom - mh
                                            } else {
                                                ar.top
                                            }
                                        }
                                    };
                                    nx = nx.clamp(work.left + 4, (work.right - mw - 4).max(work.left + 4));
                                    ny = ny.clamp(work.top + 4, (work.bottom - mh - 4).max(work.top + 4));
                                    let _ = SetWindowPos(
                                        menu_hwnd,
                                        None,
                                        nx,
                                        ny,
                                        0,
                                        0,
                                        SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS,
                                    );
                                }
                            }
                            pop.menu_repositioned = true;
                        }
                    }

                    let mut cur = POINT::default();
                    let _ = GetCursorPos(&mut cur);
                    let pt_win = WindowFromPoint(cur);
                    let fg_win = GetForegroundWindow();
                    let mut fg_pid = 0u32;
                    if !fg_win.0.is_null() {
                        GetWindowThreadProcessId(fg_win, Some(&mut fg_pid));
                    }
                    let fg_is_owner = pop.menu_owner_pid != 0 && fg_win != hwnd && fg_pid == pop.menu_owner_pid;
                    let gui_menu_open = is_owner_classic_menu(pop.menu_owner_tid, pop.menu_owner_hwnd);
                    let menu_open = menu_hwnd_opt.is_some() || fg_is_owner || gui_menu_open;
                    let now = Instant::now();
                    if menu_open {
                        pop.menu_seen_popup = true;
                        pop.menu_absent_ticks = 0;
                        // Slide-extend menu guard while the user interacts with or hovers on the menu.
                        pop.menu_guard_until = Some(now + Duration::from_secs(10));
                    } else {
                        pop.menu_absent_ticks = pop.menu_absent_ticks.saturating_add(1);
                    }

                    let closed_after_seen = pop.menu_seen_popup && !menu_open && pop.menu_absent_ticks >= 4;
                    let cursor_over_other_window = !pt_win.0.is_null() && pt_win != hwnd;
                    let no_menu_timeout = !pop.menu_seen_popup
                        && pop
                            .menu_started_at
                            .map(|t| {
                                let el = now.duration_since(t);
                                el >= if cursor_over_other_window {
                                    Duration::from_millis(8000)
                                } else {
                                    Duration::from_millis(3000)
                                }
                            })
                            .unwrap_or(true);
                    let expired = !menu_open
                        && pop.menu_guard_until.map(|u| now >= u).unwrap_or(true);
                    if closed_after_seen || no_menu_timeout || expired {
                        pop.clear_menu_guard();
                        let mut pop_rc = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut pop_rc);
                        let over_self = WindowFromPoint(cur) == hwnd && PtInRect(&pop_rc, cur).as_bool();
                        if !over_self {
                            pop.hide();
                        }
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                } else if wparam.0 == OVERFLOW_CLICK_CLOSE_TIMER {
                    let _ = KillTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
                    if pop.pending_click_close {
                        if prepare_tray_click_before_overflow_hide(hwnd) {
                            let _ = SetTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER, 240, None);
                        } else {
                            pop.pending_click_close = false;
                            pop.hide();
                        }
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                } else if wparam.0 == OVERFLOW_RECLAIM_FOCUS_TIMER {
                    let _ = KillTimer(hwnd, OVERFLOW_RECLAIM_FOCUS_TIMER);
                    if pop.visible
                        && !pop.pending_click_close
                        && pop.menu_guard_until.is_none()
                        && !any_mouse_button_down_tray()
                        && !any_nav_switch_key_down_tray()
                        && GetForegroundWindow() != hwnd
                    {
                        let _ = SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                        let _ = SetForegroundWindow(hwnd);
                        if GetForegroundWindow() != hwnd && pop.show_focus_reclaims <= 1 {
                            let _ = crate::native::force_activate_window(hwnd);
                        }
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                } else if wparam.0 == OVERFLOW_OUTSIDE_CLICK_TIMER {
                    let down = any_mouse_button_down_tray();
                    let pressed_edge = down && !pop.outside_prev_btn_down;
                    pop.outside_prev_btn_down = down;
                    if pop.visible
                        && !pop.drag_active
                        && !pop.pending_click_close
                        && pop.menu_guard_until.is_none()
                        && GetForegroundWindow() != hwnd
                        && pressed_edge
                    {
                        let mut pt = POINT::default();
                        let mut rc = RECT::default();
                        if GetCursorPos(&mut pt).is_ok()
                            && GetWindowRect(hwnd, &mut rc).is_ok()
                            && !PtInRect(&rc, pt).as_bool()
                        {
                            pop.last_deactivated_at = Some(Instant::now());
                            pop.hide();
                        }
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                }
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                if pop.drag_key.is_some() || pop.drag_id.is_some() || pop.drag_active || pop.drag_outside {
                    pop.drag_id = None;
                    pop.drag_key = None;
                    pop.drag_active = false;
                    let was_out = pop.drag_outside;
                    pop.drag_outside = false;
                    pop.drag_lift.set_target(0.0);
                    if was_out {
                        pop.emit_action(OverflowAction::DragPromoteCancel);
                        pop.emit_action(OverflowAction::DragOutsideState(false));
                    }
                    pop.ensure_anim_timer();
                    pop.redraw(false);
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                if pop.pending_click_close {
                    pop.pending_click_close = false;
                    let _ = KillTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
                }
                if pop.hovered.take().is_some() {
                    pop.emit_action(OverflowAction::HoverChanged(None));
                }
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                if let Some((rect, ic)) = pop.hit_items.iter().find(|(r, _)| r.contains(x, y)).cloned() {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    pop.drag_id = Some(ic.stable_id);
                    pop.drag_key = Some(ic.key);
                    pop.drag_start_scr = pt;
                    pop.drag_active = false;
                    pop.drag_outside = false;
                    pop.drag_grab_off = (x - (rect.x + rect.w * 0.5), y - (rect.y + rect.h * 0.5));
                    pop.drag_cursor_log = (x - pop.drag_grab_off.0, y - pop.drag_grab_off.1);
                    pop.drag_lift.snap(0.0);
                    pop.last_frame = Instant::now();
                    let _ = SetCapture(hwnd);
                    pop.redraw(false);
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                if let Some(drag_key) = pop.drag_key.clone() {
                    let _ = &pop.drag_id;
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let dist_dip = ((pt.x - pop.drag_start_scr.x) as f32 / sc)
                        .hypot((pt.y - pop.drag_start_scr.y) as f32 / sc);
                    if !pop.drag_active && dist_dip >= TRAY_DRAG_THRESHOLD_DIP {
                        pop.drag_active = true;
                        pop.drag_lift.set_target(1.0);
                        pop.ensure_anim_timer();
                    }
                    if pop.drag_active {
                        pop.drag_cursor_log = (x - pop.drag_grab_off.0, y - pop.drag_grab_off.1);
                        let (w_log, h_log, cols, vis_rows) = pop.grid_dims();
                        let outside = x < 4.0
                            || y < 4.0
                            || x > (w_log as f32 - 4.0)
                            || y > (h_log as f32 - 4.0);
                        let prev_outside = pop.drag_outside;
                        if outside != prev_outside {
                            pop.drag_outside = outside;
                            pop.emit_action(OverflowAction::DragOutsideState(outside));
                            if !outside {
                                pop.emit_action(OverflowAction::DragPromoteCancel);
                            }
                        }
                        if outside {
                            if let Some(entry) = pop.last_icons.iter().find(|ic| ic.key == drag_key).cloned() {
                                pop.emit_action(OverflowAction::DragPromoteMove {
                                    id: entry.stable_id,
                                    key: entry.key,
                                    hicon: entry.hicon,
                                    screen_x: pt.x,
                                    screen_y: pt.y,
                                    source_bar_idx: pop.owner_bar_idx,
                                });
                            }
                        } else if !pop.last_icons.is_empty() {
                            let cw = pop.cell_w();
                            let ch = pop.cell_h();
                            let base = pop.scroll_row * cols;
                            let vis_count = pop.last_icons.len().saturating_sub(base).min(cols * vis_rows);
                            if vis_count > 0 {
                                let col = (((x - OVERFLOW_GRID_X) / cw).floor() as isize)
                                    .clamp(0, cols.saturating_sub(1) as isize) as usize;
                                let max_r = (vis_count - 1) / cols;
                                let row = (((y - OVERFLOW_GRID_Y) / ch).floor() as isize)
                                    .clamp(0, max_r as isize) as usize;
                                let to_vis = (row * cols + col).min(vis_count - 1);
                                let ti = base + to_vis;
                                if let Some(gi) = pop.last_icons.iter().position(|ic| ic.key == drag_key) {
                                    if gi != ti && ti < pop.last_icons.len() && gi >= base {
                                        pop.sync_springs();
                                        let g_vis = gi - base;
                                        let gx = OVERFLOW_GRID_X + (g_vis % cols) as f32 * cw;
                                        let gy = OVERFLOW_GRID_Y + (g_vis / cols) as f32 * ch;
                                        let tx = OVERFLOW_GRID_X + (to_vis % cols) as f32 * cw;
                                        let ty = OVERFLOW_GRID_Y + (to_vis / cols) as f32 * ch;

                                        pop.last_icons.swap(gi, ti);
                                        pop.offset_x.swap(gi, ti);
                                        pop.offset_y.swap(gi, ti);
                                        pop.offset_x[gi].value += tx - gx;
                                        pop.offset_x[gi].target = 0.0;
                                        pop.offset_y[gi].value += ty - gy;
                                        pop.offset_y[gi].target = 0.0;

                                        let items: Vec<(String, String)> = pop
                                            .last_icons
                                            .iter()
                                            .map(|i| (i.key.clone(), i.stable_id.clone()))
                                            .collect();
                                        pop.emit_action(OverflowAction::ReorderOverflow(items));
                                        pop.ensure_anim_timer();
                                    }
                                }
                            }
                        }
                        pop.redraw(false);
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                }

                if !pop.drag_active {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                let nh = pop.hit_items.iter().position(|(r, _)| r.contains(x, y));
                if nh != pop.hovered {
                    pop.hovered = nh;
                    pop.emit_hover_changed();
                    pop.redraw(false);
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            WM_MOUSELEAVE => {
                if !pop.drag_active && pop.hovered.take().is_some() {
                    pop.emit_action(OverflowAction::HoverChanged(None));
                    pop.redraw(false);
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            WM_LBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                let _ = ReleaseCapture();

                let drag_id = pop.drag_id.take();
                let drag_key = pop.drag_key.take();
                let was_active = pop.drag_active;
                let was_outside = pop.drag_outside;
                pop.drag_active = false;
                pop.drag_outside = false;
                pop.drag_lift.set_target(0.0);
                if was_active || was_outside {
                    pop.emit_action(OverflowAction::DragPromoteCancel);
                    pop.emit_action(OverflowAction::DragOutsideState(false));
                }

                if let (Some(id), Some(dkey)) = (drag_id, drag_key) {
                    if was_active && was_outside {
                        let mut cur = POINT::default();
                        let _ = GetCursorPos(&mut cur);
                        let src_bar = pop.owner_bar_idx;
                        pop.emit_action(OverflowAction::PromoteAt {
                            id,
                            key: dkey,
                            screen_x: cur.x,
                            screen_y: cur.y,
                            source_bar_idx: src_bar,
                        });
                        pop.hide();
                        return windows::Win32::Foundation::LRESULT(0);
                    }
                    if was_active {
                        pop.sync_springs();
                        let cw = pop.cell_w();
                        let ch = pop.cell_h();
                        let (_, _, cols, vis_rows) = pop.grid_dims();
                        let base = pop.scroll_row * cols;
                        if let Some(gi) = pop.last_icons.iter().position(|ic| ic.key == dkey) {
                            if gi >= base && gi < base + cols * vis_rows && gi < pop.offset_x.len() {
                                let vis = gi - base;
                                let target_cx = OVERFLOW_GRID_X + (vis % cols) as f32 * cw + 20.0;
                                let target_cy = OVERFLOW_GRID_Y + (vis / cols) as f32 * ch + 20.0;
                                pop.offset_x[gi].value += pop.drag_cursor_log.0 - target_cx;
                                pop.offset_x[gi].target = 0.0;
                                pop.offset_y[gi].value += pop.drag_cursor_log.1 - target_cy;
                                pop.offset_y[gi].target = 0.0;
                            }
                        }
                        pop.ensure_anim_timer();
                        pop.redraw(false);
                        return windows::Win32::Foundation::LRESULT(0);
                    }
                    let resolved = pop
                        .hit_screen_rect(x, y)
                        .filter(|(entry, _)| entry.key == dkey)
                        .or_else(|| {
                            pop.hit_items
                                .iter()
                                .find(|(_, ic)| ic.key == dkey)
                                .map(|(r, ic)| {
                                    let rc = pop.screen_rect_for_hit(*r);
                                    pop.record_icon_placement(ic, rc);
                                    (ic.clone(), rc)
                                })
                        });
                    if let Some((entry, rc)) = resolved {
                        if pop.last_icons.iter().any(|ic| ic.key == dkey) {
                            let forward_pt = POINT {
                                x: (rc.left + rc.right) / 2,
                                y: (rc.top + rc.bottom) / 2,
                            };
                            let now = Instant::now();
                            let sys_dbl = GetDoubleClickTime().clamp(250, 1000);
                            let is_dbl = pop
                                .last_click
                                .as_ref()
                                .is_some_and(|(k, at)| {
                                    k == &entry.key
                                        && now.duration_since(*at)
                                            <= Duration::from_millis(sys_dbl as u64)
                                });
                            let forward_msg = if is_dbl {
                                pop.last_click = None;
                                WM_LBUTTONDBLCLK
                            } else {
                                pop.last_click = Some((entry.key.clone(), now));
                                WM_LBUTTONUP
                            };
                            pop.clear_menu_guard();
                            pop.record_icon_placement(&entry, rc);
                            forward_tray_mouse(&entry, forward_msg, forward_pt);
                            pop.pending_click_close = true;
                            let close_ms = overflow_click_close_delay_ms(is_dbl, sys_dbl);
                            let _ = SetTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER, close_ms, None);
                            return windows::Win32::Foundation::LRESULT(0);
                        }
                    }
                }
            }
            WM_LBUTTONDBLCLK => {
                if pop.pending_click_close {
                    pop.pending_click_close = false;
                    let _ = KillTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER);
                }
                pop.drag_id = None;
                pop.drag_key = None;
                pop.drag_active = false;
                pop.drag_outside = false;
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                if let Some((entry, rc)) = pop.hit_screen_rect(x, y) {
                    let forward_pt = POINT {
                        x: (rc.left + rc.right) / 2,
                        y: (rc.top + rc.bottom) / 2,
                    };
                    pop.last_click = None;
                    pop.clear_menu_guard();
                    pop.record_icon_placement(&entry, rc);
                    forward_tray_mouse(&entry, WM_LBUTTONDBLCLK, forward_pt);
                    pop.pending_click_close = true;
                    let close_ms = overflow_click_close_delay_ms(true, GetDoubleClickTime());
                    let _ = SetTimer(hwnd, OVERFLOW_CLICK_CLOSE_TIMER, close_ms, None);
                    return windows::Win32::Foundation::LRESULT(0);
                }
            }
            WM_RBUTTONUP => {
                if pop.hovered.take().is_some() {
                    pop.emit_action(OverflowAction::HoverChanged(None));
                }
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let shift = (GetKeyState(0x10) as u16 & 0x8000) != 0;
                if let Some((entry, rc)) = pop.hit_screen_rect(x, y) {
                    if shift {
                        pop.emit_action(OverflowAction::RequestPinMenu {
                            id: entry.stable_id.clone(),
                            anchor: pt,
                        });
                    } else {
                        let mut owner_pid = 0u32;
                        let mut owner_tid = 0u32;
                        if entry.owner_hwnd != 0 {
                            owner_tid = GetWindowThreadProcessId(
                                HWND(entry.owner_hwnd as *mut _),
                                Some(&mut owner_pid),
                            );
                        }
                        pop.menu_guard_until = Some(Instant::now() + Duration::from_secs(10));
                        pop.menu_owner_pid = owner_pid;
                        pop.menu_owner_tid = owner_tid;
                        pop.menu_owner_hwnd = entry.owner_hwnd;
                        pop.menu_pre_existing_popups = snapshot_process_popups(hwnd, owner_pid);
                        pop.menu_anchor_rc = rc;
                        pop.menu_seen_popup = false;
                        pop.menu_repositioned = false;
                        pop.menu_absent_ticks = 0;
                        pop.menu_started_at = Some(Instant::now());
                        let _ = SetTimer(hwnd, OVERFLOW_MENU_TIMER, 80, None);
                        let forward_pt = POINT {
                            x: (rc.left + rc.right) / 2,
                            y: (rc.top + rc.bottom) / 2,
                        };
                        pop.record_icon_placement(&entry, rc);
                        forward_tray_mouse(&entry, WM_RBUTTONUP, forward_pt);
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                }
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                let (_, _, cols, vis_rows) = pop.grid_dims();
                let max_scroll = pop.last_icons.len().div_ceil(cols).saturating_sub(vis_rows);
                let next_row = if delta < 0 {
                    (pop.scroll_row + 1).min(max_scroll)
                } else if delta > 0 {
                    pop.scroll_row.saturating_sub(1)
                } else {
                    pop.scroll_row
                };
                if next_row != pop.scroll_row {
                    let previous_hover = pop.hovered_icon_key().map(str::to_owned);
                    pop.scroll_row = next_row;
                    let mut window_rect = RECT::default();
                    pop.hovered = if !pop.drag_active
                        && pop.drag_key.is_none()
                        && pop.menu_guard_until.is_none()
                        && GetWindowRect(hwnd, &mut window_rect).is_ok()
                    {
                        let x = ((lparam.0 & 0xFFFF) as i16 as i32 - window_rect.left) as f32 / sc;
                        let y = (((lparam.0 >> 16) & 0xFFFF) as i16 as i32 - window_rect.top) as f32 / sc;
                        let count = pop.last_icons.len().saturating_sub(next_row * cols).min(cols * vis_rows);
                        let cw = pop.cell_w();
                        let ch = pop.cell_h();
                        (0..count).find(|&index| overflow_cell_rect(index, cols, cw, ch).contains(x, y))
                    } else {
                        None
                    };
                    pop.redraw(false);
                    if pop.hovered_icon_key() != previous_hover.as_deref() {
                        pop.emit_hover_changed();
                    }
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            _ => {}
        }
    }
    let _ = (WM_RBUTTONDOWN, WM_MOUSELEAVE);
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_tray(stable_id: &str, exe_name: &str) -> TrayIconEntry {
        TrayIconEntry {
            key: format!("100:{stable_id}"),
            stable_id: stable_id.to_string(),
            owner_hwnd: 100,
            owner_pid: 0,
            u_id: 1,
            callback_msg: 0x8001,
            hicon: 0,
            hicon_owner: None,
            icon_pixels: None,
            icon_rev: 1,
            tooltip: exe_name.to_string(),
            exe_name: exe_name.to_string(),
            exe_path: String::new(),
            guid_str: String::new(),
            hidden: false,
            version: 4,
            show_standard_tip: true,
        }
    }

    #[test]
    fn tray_wire_structs_and_lparam_match_windows_abi() {
        assert_eq!(std::mem::size_of::<WinNotifyIconIdentifier>(), 40);
        assert_eq!(std::mem::size_of::<AppBarDataV2>(), 40);
        assert_eq!(std::mem::size_of::<AppBarMsgDataV3>(), 64);
        let lp = make_lparam(3200, 2112);
        let x = (lp & 0xFFFF) as i16 as i32;
        let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
        assert_eq!((x, y), (3200, 2112));
    }

    #[test]
    fn partition_tray_icons_supports_bidirectional_promote_and_demote() {
        let all = vec![
            mk_tray("wechat.exe:1", "wechat.exe"),
            mk_tray("steam.exe:2", "steam.exe"),
            mk_tray("discord.exe:3", "discord.exe"),
        ];
        let mut native = NativePromotedMatch::default();
        native.exes.insert("wechat.exe".to_string());

        let mut pinned = Vec::new();
        let mut hidden = Vec::new();

        // Initial: wechat promoted via native, steam & discord in overflow
        let (prom0, over0) = partition_tray_icons(&all, &native, &pinned, &hidden, &[]);
        assert_eq!(prom0.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(), vec!["wechat.exe:1"]);
        assert_eq!(
            over0.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(),
            vec!["steam.exe:2", "discord.exe:3"]
        );

        // Promote steam.exe:2 (add to pinned_tray_apps, remove from hidden_tray_apps)
        hidden.retain(|id| id != "steam.exe:2");
        pinned.push("steam.exe:2".to_string());
        let (prom1, over1) = partition_tray_icons(&all, &native, &pinned, &hidden, &[]);
        assert_eq!(
            prom1.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(),
            vec!["wechat.exe:1", "steam.exe:2"]
        );
        assert_eq!(over1.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(), vec!["discord.exe:3"]);

        // Demote native-promoted wechat.exe:1 (add to hidden_tray_apps, remove from pinned_tray_apps)
        pinned.retain(|id| id != "wechat.exe:1");
        hidden.push("wechat.exe:1".to_string());
        let (prom2, over2) = partition_tray_icons(&all, &native, &pinned, &hidden, &[]);
        assert_eq!(prom2.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(), vec!["steam.exe:2"]);
        assert_eq!(
            over2.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(),
            vec!["wechat.exe:1", "discord.exe:3"]
        );

        // Re-promote wechat.exe:1 (remove from hidden_tray_apps, add to pinned_tray_apps)
        hidden.retain(|id| id != "wechat.exe:1");
        pinned.push("wechat.exe:1".to_string());
        let (prom3, over3) = partition_tray_icons(&all, &native, &pinned, &hidden, &[]);
        assert_eq!(
            prom3.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(),
            vec!["wechat.exe:1", "steam.exe:2"]
        );
        assert_eq!(over3.iter().map(|i| i.stable_id.as_str()).collect::<Vec<_>>(), vec!["discord.exe:3"]);
    }

    #[test]
    fn a_shared_record_preserves_unrelated_native_ranks() {
        let native_reg = NativeTrayRegistryState {
            records: [
                ("first.exe", true),
                ("second.exe", true),
                ("shared.exe", false),
                ("hidden-first.exe", false),
                ("hidden-second.exe", false),
            ].into_iter().enumerate().map(|(rank, (exe, promoted))| NativeTrayRecord {
                subkey: rank.to_string(),
                subkey_u64: Some(rank as u64),
                exe_name_lower: exe.into(),
                is_promoted: Some(promoted),
                order_idx: Some(rank),
                ..Default::default()
            }).collect(),
            ui_order_list: vec![0, 1, 2, 3, 4],
        };
        let mut shared_second = mk_tray("shared.exe:2", "shared.exe");
        shared_second.u_id = 2;
        let all = [
            mk_tray("second.exe:1", "second.exe"),
            mk_tray("hidden-second.exe:1", "hidden-second.exe"),
            mk_tray("shared.exe:1", "shared.exe"),
            shared_second,
            mk_tray("first.exe:1", "first.exe"),
            mk_tray("hidden-first.exe:1", "hidden-first.exe"),
        ];
        let stale_order = [
            "second.exe:1", "first.exe:1", "hidden-second.exe:1", "hidden-first.exe:1",
            "shared.exe:2", "shared.exe:1",
        ].map(str::to_owned);
        let (promoted, overflow) = partition_tray_icons_with_registry(
            &all, &native_reg, &[], &[], &stale_order,
        );
        assert_eq!(
            promoted.iter().map(|entry| entry.stable_id.as_str()).collect::<Vec<_>>(),
            ["first.exe:1", "second.exe:1"],
        );
        assert_eq!(
            overflow.iter().map(|entry| entry.stable_id.as_str()).collect::<Vec<_>>(),
            ["shared.exe:2", "shared.exe:1", "hidden-first.exe:1", "hidden-second.exe:1"],
        );
    }

    #[test]
    fn win11_legacy_speaker_guid_filtered_and_registry_state_precedence() {
        let mut hidden_speaker = mk_tray("7820ae73-23e3-4229-82c1-e41cb67d5b9c", "explorer.exe");
        hidden_speaker.guid_str = "7820ae73-23e3-4229-82c1-e41cb67d5b9c".to_string();
        assert!(is_hidden_win11_shell_tray_guid(&hidden_speaker.guid_str, "", ""));
        assert!(!is_hidden_win11_shell_tray_guid("7820ae78-23e3-4229-82c1-e41cb67d5b9c", "", "Safely Remove"));

        let qq = mk_tray("qq.exe:1", "qq.exe");
        let steam = mk_tray("steam.exe:2", "steam.exe");
        let wechat = mk_tray("wechat.exe:3", "wechat.exe");
        let reg = NativeTrayRegistryState {
            records: vec![
                NativeTrayRecord {
                    subkey: "300".into(),
                    subkey_u64: Some(300),
                    exe_path_lower: String::new(),
                    exe_name_lower: "wechat.exe".into(),
                    guid_norm: None,
                    uid: None,
                    is_promoted: Some(true),
                    order_idx: Some(0),
                },
                NativeTrayRecord {
                    subkey: "100".into(),
                    subkey_u64: Some(100),
                    exe_path_lower: String::new(),
                    exe_name_lower: "qq.exe".into(),
                    guid_norm: None,
                    uid: None,
                    is_promoted: Some(true),
                    order_idx: Some(1),
                },
                NativeTrayRecord {
                    subkey: "200".into(),
                    subkey_u64: Some(200),
                    exe_path_lower: String::new(),
                    exe_name_lower: "steam.exe".into(),
                    guid_norm: None,
                    uid: None,
                    is_promoted: Some(false),
                    order_idx: Some(2),
                },
            ],
            ui_order_list: vec![300, 100, 200],
        };
        let stale_user_order = vec!["qq.exe:1".to_string(), "wechat.exe:3".to_string()];
        let (prom, over) = partition_tray_icons_with_registry(
            &[hidden_speaker, steam, qq, wechat],
            &reg,
            &[],
            &[],
            &stale_user_order,
        );
        assert_eq!(prom.iter().map(|i| i.exe_name.as_str()).collect::<Vec<_>>(), vec!["wechat.exe", "qq.exe"]);
        assert_eq!(over.iter().map(|i| i.exe_name.as_str()).collect::<Vec<_>>(), vec!["steam.exe"]);
    }

    #[test]
    fn tray_tooltip_text_layout_pos_and_showtip_rules_work() {
        let clash_tip = "Clash Verge 2.5.10\r\n系统代理: on\r\nTUN: off\r\n订阅: 狗子云 🐾\n\n";
        let norm = normalize_tooltip_text(clash_tip);
        assert_eq!(
            norm,
            "Clash Verge 2.5.10\n系统代理: on\nTUN: off\n订阅: 狗子云 🐾"
        );
        assert_eq!(compute_tooltip_card_size(140.0, 72.0, 360.0, 380.0), (164.0, 90.0));
        assert_eq!(compute_tooltip_card_size(500.0, 500.0, 360.0, 380.0), (360.0, 380.0));

        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let anchor_bottom = RECT {
            left: 1860,
            top: 1040,
            right: 1888,
            bottom: 1072,
        };
        let (x_clamped, y_above) =
            compute_tooltip_window_pos(anchor_bottom, 200, 90, 10, true, mon, 8);
        assert_eq!(x_clamped, 1920 - 8 - 200 - 10);
        assert_eq!(y_above, 1040 - 8 - 90 - 10);

        let anchor_top = RECT {
            left: 400,
            top: 8,
            right: 428,
            bottom: 40,
        };
        let (x_top, y_flipped_below) =
            compute_tooltip_window_pos(anchor_top, 160, 90, 10, true, mon, 8);
        assert_eq!(x_top, 414 - 80 - 10);
        assert_eq!(y_flipped_below, 40 + 8 - 10);

        let mut ic = mk_tray("clash.exe:1", "clash.exe");
        ic.version = 0;
        ic.show_standard_tip = false;
        assert!(should_show_standard_tooltip(&ic));
        ic.version = 4;
        assert!(!should_show_standard_tooltip(&ic));
        ic.show_standard_tip = true;
        assert!(should_show_standard_tooltip(&ic));
    }

    #[test]
    fn tray_overflow_grid_supports_fixed_cols_rows_and_optional_scroll() {
        // 32 icons, FixedColumns=5: non-scrollable expands all 7 rows; scrollable caps to 5 rows.
        let (_, height_all, cols_all, rows_all) = compute_tray_overflow_grid(
            32,
            TrayOverflowLayout::FixedColumns,
            5,
            false,
            1920.0,
            1080.0,
            46.0,
            44.0,
        );
        assert_eq!(cols_all, 5);
        assert_eq!(rows_all, 7);
        assert_eq!(height_all, 328);

        let (_, height_scr, cols_scr, rows_scr) = compute_tray_overflow_grid(
            32,
            TrayOverflowLayout::FixedColumns,
            5,
            true,
            1920.0,
            1080.0,
            46.0,
            44.0,
        );
        assert_eq!(cols_scr, 5);
        assert_eq!(rows_scr, 5);
        assert_eq!(height_scr, 240);

        // FixedRows=4 with 18 icons => 5 columns x 4 rows.
        let (_, _, cols_fr, rows_fr) = compute_tray_overflow_grid(
            18,
            TrayOverflowLayout::FixedRows,
            4,
            false,
            1920.0,
            1080.0,
            46.0,
            44.0,
        );
        assert_eq!(cols_fr, 5);
        assert_eq!(rows_fr, 4);
    }

    #[test]
    fn tray_overflow_grid_fits_hit_rects_and_padding_without_a_footer() {
        let (width, height, cols, rows) = compute_tray_overflow_grid(
            4, TrayOverflowLayout::FixedColumns, 2, false, 108.0, 102.0, 40.0, 38.0,
        );
        assert_eq!((width, height, cols, rows), (108, 102, 2, 2));
        let last = overflow_cell_rect(3, cols, 40.0, 38.0);
        assert_eq!(last.x + last.w + OVERFLOW_GRID_X, width as f32);
        assert_eq!(last.y + last.h + OVERFLOW_GRID_Y, height as f32);

        let (_, height, _, rows) = compute_tray_overflow_grid(
            4, TrayOverflowLayout::FixedColumns, 2, false, 108.0, 101.0, 40.0, 38.0,
        );
        assert_eq!((height, rows), (64, 1));
    }

    #[test]
    fn classify_incoming_drag_zone_handles_chevron_corridor_and_panel() {
        let pop_rc = RECT {
            left: 1400,
            top: 760,
            right: 1740,
            bottom: 1020,
        };
        let chev_rc = RECT {
            left: 1560,
            top: 1040,
            right: 1584,
            bottom: 1072,
        };
        let bar_edge_y = 1032;
        // Inside panel grid
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1520, y: 900 },
                pop_rc,
                chev_rc,
                bar_edge_y,
                BarEdge::Bottom,
                1.0,
            ),
            IncomingDragZone::InsidePanel
        );
        // Hovering on `^` chevron button stays in BridgeOrChevron so panel remains open
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1572, y: 1056 },
                pop_rc,
                chev_rc,
                bar_edge_y,
                BarEdge::Bottom,
                1.0,
            ),
            IncomingDragZone::BridgeOrChevron
        );
        // Diagonal corridor between chevron and overflow panel bottom
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1540, y: 1028 },
                pop_rc,
                chev_rc,
                bar_edge_y,
                BarEdge::Bottom,
                1.0,
            ),
            IncomingDragZone::BridgeOrChevron
        );
        // Air gap right above outer tray icons still bridges into the panel
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1620, y: 1028 },
                pop_rc,
                chev_rc,
                bar_edge_y,
                BarEdge::Bottom,
                1.0,
            ),
            IncomingDragZone::BridgeOrChevron
        );
        // Returning back onto outer tray icons right next to `^` AND underneath `pop_rc` cancels overflow immediately
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1600, y: 1056 },
                pop_rc,
                chev_rc,
                bar_edge_y,
                BarEdge::Bottom,
                1.0,
            ),
            IncomingDragZone::Outside
        );
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1650, y: 1033 },
                pop_rc,
                chev_rc,
                bar_edge_y,
                BarEdge::Bottom,
                1.0,
            ),
            IncomingDragZone::Outside
        );

        // Equivalent check for Top-edge taskbar
        let top_pop_rc = RECT {
            left: 1400,
            top: 56,
            right: 1740,
            bottom: 316,
        };
        let top_chev_rc = RECT {
            left: 1560,
            top: 8,
            right: 1584,
            bottom: 40,
        };
        let top_edge_y = 48;
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1650, y: 24 },
                top_pop_rc,
                top_chev_rc,
                top_edge_y,
                BarEdge::Top,
                1.0,
            ),
            IncomingDragZone::Outside
        );
        assert_eq!(
            classify_incoming_drag_zone(
                POINT { x: 1650, y: 50 },
                top_pop_rc,
                top_chev_rc,
                top_edge_y,
                BarEdge::Top,
                1.0,
            ),
            IncomingDragZone::BridgeOrChevron
        );
    }

    #[test]
    fn native_tray_write_result_combine_preserves_failure_and_sync() {
        use NativeTrayWriteResult::*;
        assert_eq!(SkippedUnsupported.combine(SkippedUnsupported), SkippedUnsupported);
        assert_eq!(SkippedUnsupported.combine(Synced), Synced);
        assert_eq!(Synced.combine(SkippedUnsupported), Synced);
        assert_eq!(Synced.combine(WriteFailed), WriteFailed);
        assert_eq!(SkippedUnsupported.combine(WriteFailed), WriteFailed);
        assert!(!SkippedUnsupported.is_failure());
        assert!(!Synced.is_failure());
        assert!(WriteFailed.is_failure());
    }

    #[test]
    fn tray_click_messages_and_owner_fg_match_native_win32_rules() {
        assert_eq!(tray_click_messages(WM_LBUTTONUP, 0), vec![WM_LBUTTONDOWN, WM_LBUTTONUP]);
        assert_eq!(
            tray_click_messages(WM_LBUTTONUP, 3),
            vec![WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT as u32]
        );
        assert_eq!(
            tray_click_messages(WM_LBUTTONUP, 4),
            vec![WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT as u32]
        );
        // Double-click within system dblclk window must preserve WM_LBUTTONUP before NIN_SELECT
        assert_eq!(
            tray_click_messages(WM_LBUTTONDBLCLK, 0),
            vec![WM_LBUTTONDBLCLK, WM_LBUTTONUP]
        );
        assert_eq!(
            tray_click_messages(WM_LBUTTONDBLCLK, 3),
            vec![WM_LBUTTONDBLCLK, WM_LBUTTONUP, NIN_SELECT as u32]
        );
        assert_eq!(
            tray_click_messages(WM_LBUTTONDBLCLK, 4),
            vec![WM_LBUTTONDBLCLK, WM_LBUTTONUP, NIN_SELECT as u32]
        );
        assert_eq!(
            tray_click_messages(WM_RBUTTONUP, 4),
            vec![WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU]
        );
        // Left-click / dblclick never forces SetForegroundWindow(owner) before callback
        assert!(!should_set_foreground_tray_owner(WM_LBUTTONUP, false));
        assert!(!should_set_foreground_tray_owner(WM_LBUTTONUP, true));
        assert!(!should_set_foreground_tray_owner(WM_LBUTTONDBLCLK, false));
        // Right-click only activates hidden message-only/helper owner
        assert!(should_set_foreground_tray_owner(WM_RBUTTONUP, false));
        assert!(!should_set_foreground_tray_owner(WM_RBUTTONUP, true));
    }

    #[test]
    fn notify_icon_state_transition_prevents_zombie_modify_and_refreshes_guid_owner() {
        let mut list = Vec::new();
        let resolve = |h: isize| (format!("app_{h}.exe"), format!(r"C:\Apps\app_{h}.exe"));

        // 1. Unknown NIM_MODIFY without NIF_MESSAGE must return false and not insert a callback_msg=0 zombie
        let ok_zombie = apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_MODIFY,
                owner_hwnd: 1001,
                owner_pid: 10,
                u_id: 1,
                u_flags: NIF_ICON | NIF_TIP,
                u_callback_message: 0,
                raw_guid: String::new(),
                tip: "Argus".to_string(),
                hidden_update: None,
                u_timeout_or_version: 0,
                copied_icon: 123,
                copied_owner: None,
                extracted_pixels: None,
            },
            resolve,
        );
        assert!(!ok_zombie);
        assert!(list.is_empty());

        // 2. Unknown NIM_MODIFY with NIF_MESSAGE registers clickable entry AND returns false (ManagedShell parity)
        let ok_mod_cb = apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_MODIFY,
                owner_hwnd: 1002,
                owner_pid: 20,
                u_id: 1,
                u_flags: NIF_MESSAGE | NIF_TIP | NIF_GUID,
                u_callback_message: 0x8001,
                raw_guid: "{AAAA}".to_string(),
                tip: "App2".to_string(),
                hidden_update: None,
                u_timeout_or_version: 4,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
            },
            resolve,
        );
        assert!(!ok_mod_cb);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].callback_msg, 0x8001);

        // 3. Re-registering by GUID (e.g. without NIF_GUID on NIM_ADD) refreshes recreated owner_hwnd/u_id,
        // and NIM_ADD/NIM_MODIFY uTimeout (e.g. 4) MUST NOT overwrite version from 0 on legacy v0 icons!
        let ok_guid_refresh = apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_ADD,
                owner_hwnd: 2002,
                owner_pid: 20,
                u_id: 7,
                u_flags: NIF_MESSAGE | NIF_TIP,
                u_callback_message: 0x8002,
                raw_guid: "{AAAA}".to_string(),
                tip: "App2 v2".to_string(),
                hidden_update: None,
                u_timeout_or_version: 4,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
            },
            resolve,
        );
        assert!(ok_guid_refresh);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].owner_hwnd, 2002);
        assert_eq!(list[0].u_id, 7);
        assert_eq!(list[0].key, "2002:7");
        assert_eq!(list[0].callback_msg, 0x8002);
        assert_eq!(list[0].version, 0);

        // Fresh v0 legacy entry with balloon timeout=4 also stays version=0 until explicit NIM_SETVERSION
        assert!(apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_ADD,
                owner_hwnd: 3003,
                owner_pid: 30,
                u_id: 1,
                u_flags: NIF_MESSAGE | NIF_TIP,
                u_callback_message: 0x0922,
                raw_guid: String::new(),
                tip: "WeGame".to_string(),
                hidden_update: None,
                u_timeout_or_version: 4,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
            },
            resolve,
        ));
        assert_eq!(list[1].version, 0);
        let _ = list.pop();

        // 4. NIM_SETVERSION updates by single-owner fallback and rejects > 4
        assert!(!apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_SETVERSION,
                owner_hwnd: 2002,
                owner_pid: 20,
                u_id: 99,
                u_flags: 0,
                u_callback_message: 0,
                raw_guid: String::new(),
                tip: String::new(),
                hidden_update: None,
                u_timeout_or_version: 5,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
            },
            resolve,
        ));
        assert!(apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_SETVERSION,
                owner_hwnd: 2002,
                owner_pid: 20,
                u_id: 99,
                u_flags: 0,
                u_callback_message: 0,
                raw_guid: String::new(),
                tip: String::new(),
                hidden_update: None,
                u_timeout_or_version: 3,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
            },
            resolve,
        ));
        assert_eq!(list[0].version, 3);
    }

    #[test]
    fn tray_click_foreground_nudge_handles_overflow_close_revert_safely() {
        assert!(should_nudge_tray_click_foreground(false, true, false, false));
        assert!(should_nudge_tray_click_foreground(false, false, true, false));
        // When overflow hides and OS returns focus to prior Chrome window, left-click still nudges newly opened app
        assert!(should_nudge_tray_click_foreground(false, false, false, true));
        // Right-click menus must not yank focus back when prior external window holds foreground
        assert!(!should_nudge_tray_click_foreground(true, false, false, true));
        // If user actively switched to a 3rd window, do not steal focus away
        assert!(!should_nudge_tray_click_foreground(false, false, false, false));
    }

    #[test]
    fn native_tray_scan_flags_forwarding_and_overflow_delays_match_win11() {
        assert_eq!(parse_notify_icon_hidden(0, 1, 1), None);
        assert_eq!(parse_notify_icon_hidden(NIF_STATE, 1, 0), None);
        assert_eq!(parse_notify_icon_hidden(NIF_STATE, 1, 1), Some(true));
        assert_eq!(parse_notify_icon_hidden(NIF_STATE, 0, 1), Some(false));

        assert!(!should_forward_notify_to_explorer(NIM_DELETE, false, true));
        assert!(should_forward_notify_to_explorer(NIM_DELETE, false, false));
        assert!(should_forward_notify_to_explorer(NIM_ADD, false, true));
        assert!(should_forward_notify_to_explorer(NIM_MODIFY, false, true));
        assert!(should_forward_notify_to_explorer(NIM_DELETE, true, true));
        assert!(should_forward_notify_to_explorer(NIM_ADD, true, true));

        assert!(should_skip_explorer_harvest_class("Shell_TrayWnd"));
        assert!(should_skip_explorer_harvest_class("Progman"));
        assert!(should_skip_explorer_harvest_class("CabinetWClass"));
        assert!(!should_skip_explorer_harvest_class("SystemTray_Main"));
        assert!(!should_skip_explorer_harvest_class("BluetoothNotificationAreaIconWindowClass"));

        assert_eq!(overflow_click_close_delay_ms(true, 500), 220);
        assert_eq!(overflow_click_close_delay_ms(false, 200), 400);
        assert_eq!(overflow_click_close_delay_ms(false, 500), 500);
        assert_eq!(overflow_click_close_delay_ms(false, 900), 580);
    }

    #[test]
    fn v0_hidden_single_click_without_response_escalates_once_to_dblclk() {
        assert!(should_escalate_tray_single_click_to_dblclk(
            0, false, false, false, false, false, false, false, true
        ));
        // Only v0 hidden single-clicks without prior response escalate
        assert!(!should_escalate_tray_single_click_to_dblclk(
            3, false, false, false, false, false, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            4, false, false, false, false, false, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, true, false, false, false, false, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, true, false, false, false, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, false, true, false, false, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, false, false, true, false, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, false, false, false, true, false, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, false, false, false, false, true, false, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, false, false, false, false, false, true, true
        ));
        assert!(!should_escalate_tray_single_click_to_dblclk(
            0, false, false, false, false, false, false, false, false
        ));

        // Helper / 0x0 / toolwindows must not suppress WeGame v0 single-click -> dblclk escalation
        assert!(!is_activatable_tray_window_geometry(0, 0, 0, "WeGameHelper"));
        assert!(!is_activatable_tray_window_geometry(0, 1, 1, "Qt5QWindowIcon"));
        assert!(!is_activatable_tray_window_geometry(
            WS_EX_TOOLWINDOW.0,
            400,
            300,
            "Chrome_WidgetWin_1"
        ));
        assert!(!is_activatable_tray_window_geometry(
            WS_EX_NOACTIVATE.0,
            800,
            600,
            "TWINCONTROL"
        ));
        assert!(!is_activatable_tray_window_geometry(
            0,
            120,
            50,
            "tooltips_class32"
        ));
        assert!(is_activatable_tray_window_geometry(
            0,
            960,
            640,
            "Chrome_WidgetWin_1"
        ));
        assert!(is_activatable_tray_window_geometry(
            WS_EX_TOOLWINDOW.0 | WS_EX_APPWINDOW.0,
            960,
            640,
            "WeGame"
        ));
    }

    #[test]
    fn overflow_deactivate_bounce_guard_suppresses_spurious_startup_inactive_only() {
        assert!(should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(20)),
            0,
            false,
            false,
            false,
        ));
        assert!(should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(280)),
            1,
            false,
            false,
            false,
        ));

        // Any explicit user action, hidden popup, exhausted reclaims, or expired grace closes normally
        assert!(!should_ignore_overflow_deactivate_bounce(
            false,
            Some(Duration::from_millis(20)),
            0,
            false,
            false,
            false,
        ));
        assert!(!should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(20)),
            0,
            true,
            false,
            false,
        ));
        assert!(!should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(20)),
            0,
            false,
            true,
            false,
        ));
        assert!(!should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(20)),
            0,
            false,
            false,
            true,
        ));
        assert!(!should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(20)),
            2,
            false,
            false,
            false,
        ));
        assert!(!should_ignore_overflow_deactivate_bounce(
            true,
            Some(Duration::from_millis(281)),
            0,
            false,
            false,
            false,
        ));
        assert!(!should_ignore_overflow_deactivate_bounce(
            true,
            None,
            0,
            false,
            false,
            false,
        ));
    }

    #[test]
    fn same_pid_multi_hwnd_re_registration_deduplicates_without_breaking_multi_instance_or_sensors() {
        let mut list = Vec::new();
        let resolve = |_: isize| ("wallpaper64.exe".to_string(), r"E:\Apps\wallpaper64.exe".to_string());
        let px_wp = Some((2, 2, Arc::new(vec![1u8, 2, 3, 4])));

        // 10 different hwnds from the same PID & u_id=1000 collapse into 1 entry
        for i in 0..10isize {
            let hwnd = 9000 + i;
            assert!(apply_notify_icon_state_transition(
                &mut list,
                NotifyIconWireInput {
                    dw_message: NIM_ADD,
                    owner_hwnd: hwnd,
                    owner_pid: 27088,
                    u_id: 1000,
                    u_flags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
                    u_callback_message: 0x8001,
                    raw_guid: String::new(),
                    tip: "Wallpaper Engine".to_string(),
                    hidden_update: None,
                    u_timeout_or_version: 0,
                    copied_icon: 0,
                    copied_owner: None,
                    extracted_pixels: px_wp.clone(),
                },
                resolve,
            ));
        }
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].owner_hwnd, 9009);

        // Dummy sibling window with callback_msg == 0 MUST NOT hijack clickable owner_hwnd
        assert!(apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_ADD,
                owner_hwnd: 9999,
                owner_pid: 27088,
                u_id: 1000,
                u_flags: NIF_TIP,
                u_callback_message: 0,
                raw_guid: String::new(),
                tip: "Wallpaper Engine".to_string(),
                hidden_update: None,
                u_timeout_or_version: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: px_wp.clone(),
            },
            resolve,
        ));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].owner_hwnd, 9009);
        assert_eq!(list[0].callback_msg, 0x8001);

        // Stale older hwnd sending NIM_DELETE MUST NOT delete the active icon
        assert!(!apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_DELETE,
                owner_hwnd: 9000,
                owner_pid: 27088,
                u_id: 1000,
                u_flags: 0,
                u_callback_message: 0,
                raw_guid: String::new(),
                tip: String::new(),
                hidden_update: None,
                u_timeout_or_version: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: None,
            },
            resolve,
        ));
        assert_eq!(list.len(), 1);

        // Same PID, different u_id, identical non-empty tooltip & identical pixels -> still deduplicated
        assert!(apply_notify_icon_state_transition(
            &mut list,
            NotifyIconWireInput {
                dw_message: NIM_ADD,
                owner_hwnd: 9010,
                owner_pid: 27088,
                u_id: 1001,
                u_flags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
                u_callback_message: 0x8001,
                raw_guid: String::new(),
                tip: "Wallpaper Engine".to_string(),
                hidden_update: None,
                u_timeout_or_version: 0,
                copied_icon: 0,
                copied_owner: None,
                extracted_pixels: px_wp.clone(),
            },
            resolve,
        ));
        assert_eq!(list.len(), 1);

        // Multi-instance app (different PIDs with same exe_name and u_id=1) MUST stay separate
        let mut ahk_list = Vec::new();
        let resolve_ahk = |_: isize| ("autohotkey64.exe".to_string(), r"C:\AHK\AutoHotkey64.exe".to_string());
        for pid in [5001u32, 5002u32] {
            assert!(apply_notify_icon_state_transition(
                &mut ahk_list,
                NotifyIconWireInput {
                    dw_message: NIM_ADD,
                    owner_hwnd: pid as isize,
                    owner_pid: pid,
                    u_id: 1,
                    u_flags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
                    u_callback_message: 0x0404,
                    raw_guid: String::new(),
                    tip: "script.ahk".to_string(),
                    hidden_update: None,
                    u_timeout_or_version: 0,
                    copied_icon: 0,
                    copied_owner: None,
                    extracted_pixels: px_wp.clone(),
                },
                resolve_ahk,
            ));
        }
        assert_eq!(ahk_list.len(), 2);

        // Single PID with distinct sensor icons (different u_ids, different tooltips/pixels) MUST stay separate
        let mut fan_list = Vec::new();
        let resolve_fan = |_: isize| ("fancontrol.exe".to_string(), r"D:\FanControl\FanControl.exe".to_string());
        let px_cpu = Some((2, 2, Arc::new(vec![10u8, 20, 30, 40])));
        let px_gpu = Some((2, 2, Arc::new(vec![50u8, 60, 70, 80])));
        for (uid, tip, px) in [(1u32, "CPU 50C", px_cpu), (2u32, "GPU 45C", px_gpu)] {
            assert!(apply_notify_icon_state_transition(
                &mut fan_list,
                NotifyIconWireInput {
                    dw_message: NIM_ADD,
                    owner_hwnd: 60010,
                    owner_pid: 6001,
                    u_id: uid,
                    u_flags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
                    u_callback_message: 0x8001,
                    raw_guid: String::new(),
                    tip: tip.to_string(),
                    hidden_update: None,
                    u_timeout_or_version: 0,
                    copied_icon: 0,
                    copied_owner: None,
                    extracted_pixels: px,
                },
                resolve_fan,
            ));
        }
        assert_eq!(fan_list.len(), 2);
    }
}
