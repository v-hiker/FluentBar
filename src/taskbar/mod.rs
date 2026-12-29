pub mod app_overflow;
pub(crate) mod attention;
mod argus_popup;
pub mod ime;
pub mod jumplist;
pub mod monitor;
pub(crate) mod native_order;
pub mod plugins;
pub mod thumbnail;
pub mod tray;
pub mod win_anim;
pub mod window;

use std::collections::{HashMap, HashSet, VecDeque};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use windows::core::{GUID, Interface, PCWSTR};
use windows::Win32::Foundation::{BOOL, FILETIME, HWND, LPARAM, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, ID2D1DeviceContext};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{DeleteObject, MonitorFromWindow, HBITMAP, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, GetFileVersionInfoSizeW, GetFileVersionInfoW,
    VerQueryValueW,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW,
    TerminateProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY,
};
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, ExtractIconExW, FOLDERID_AppsFolder,
    IApplicationActivationManager, IShellItem, IShellItemImageFactory, IShellLinkW,
    SHCreateItemFromParsingName, SHCreateItemInKnownFolder, SHGetFileInfoW, ShellLink, AO_NONE,
    KF_FLAG_DEFAULT, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES,
    SIGDN_NORMALDISPLAY, SIIGBF_ICONONLY, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, DestroyIcon, EnumWindows, GetAncestor, GetClassLongPtrW,
    GetClassNameW, GetForegroundWindow, GetIconInfo, GetLayeredWindowAttributes, GetSystemMetrics, GetWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, PostMessageW, PrivateExtractIconsW, SendMessageTimeoutW, ShowWindow, GA_ROOTOWNER,
    GCLP_HICON, GCLP_HICONSM, GWL_EXSTYLE, GW_OWNER, HICON, ICONINFO, ICON_BIG, ICON_SMALL2, LWA_ALPHA,
    SC_CLOSE, SMTO_ABORTIFHUNG, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SW_RESTORE, WM_APP, WM_CLOSE, WM_GETICON, WM_LBUTTONUP, WM_SYSCOMMAND,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

use crate::config::{DockAnimPreset, WindowScope};
use crate::native::{
    detect_file_manager_override, is_file_explorer_shortcut_path, open_default_file_manager,
    shell_open, shell_open_deelevated, to_wide,
};
use crate::render::motion::Spring;
use crate::render::{
    bgra_to_d2d_bitmap, create_batten_app_hicon, extract_hicon_premul_bgra,
    extract_hicon_premul_bgra_with_limit, hbitmap_to_premul_bgra,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedApp {
    pub id: String,
    pub name: String,
    pub lnk_path: PathBuf,
    pub target_exe: String,
    pub app_user_model_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveWindow {
    pub hwnd: isize,
    pub pid: u32,
    pub process_image: String,
    pub process_creation_time: u64,
    pub title: String,
    pub exe_path: String,
    pub exe_name: String,
    pub app_user_model_id: Option<String>,
    pub monitor_handle: isize,
    pub is_active: bool,
    pub is_flashing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskbarEntry {
    pub key: String,
    pub label: String,
    pub pinned: Option<PinnedApp>,
    pub windows: Vec<LiveWindow>,
    pub icon_source: String,
    pub icon_hwnd: isize,
    pub any_active: bool,
    pub any_flashing: bool,
}

impl TaskbarEntry {
    pub fn is_running(&self) -> bool {
        !self.windows.is_empty()
    }
}

pub fn scan_pinned_apps(pinned_order: &[String]) -> Vec<PinnedApp> {
    let Some(ad) = std::env::var_os("APPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    let dir = ad
        .join("Microsoft")
        .join("Internet Explorer")
        .join("Quick Launch")
        .join("User Pinned")
        .join("TaskBar");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let fm_override = detect_file_manager_override();
    let mut list = Vec::new();
    for ent in entries.flatten() {
        let p = ent.path();
        if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("lnk")) != Some(true) {
            continue;
        }
        let mut name = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App")
            .to_string();
        let mut target_exe = resolve_lnk_target(&p).unwrap_or_default();
        target_exe = resolve_pin_exe_path(&name, &target_exe);
        let (lnk_args, mut lnk_aumid) = resolve_lnk_args_and_aumid(&p);
        let is_explorer_pin = lnk_aumid
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case("Microsoft.Windows.Explorer"))
            || is_file_explorer_shortcut_path(&p.to_string_lossy());
        let base_id = if is_explorer_pin {
            if lnk_aumid.is_none() {
                lnk_aumid = Some("Microsoft.Windows.Explorer".to_string());
            }
            if let Some(ov) = &fm_override {
                target_exe = ov.exe_path.clone();
                let pe_name = read_pe_version_string(&ov.exe_path, "ProductName")
                    .or_else(|| read_pe_version_string(&ov.exe_path, "FileDescription"))
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && s.chars().count() <= 32);
                name = pe_name.unwrap_or_else(|| ov.display_name.clone());
            }
            "file explorer".to_string()
        } else if !target_exe.is_empty() {
            exe_key(&target_exe)
        } else {
            name.to_lowercase()
        };
        let app_user_model_id =
            resolve_effective_browser_aumid(&base_id, lnk_aumid, lnk_args.as_deref(), None);
        let id = canonical_browser_group_suffix(
            &base_id,
            app_user_model_id.as_deref(),
            lnk_args.as_deref(),
        )
        .map(|s| format!("{base_id}::{s}"))
        .unwrap_or(base_id);
        list.push(PinnedApp {
            id,
            name,
            lnk_path: p,
            target_exe,
            app_user_model_id,
        });
    }

    if !pinned_order.is_empty() {
        let pos_map: HashMap<&str, usize> = pinned_order
            .iter()
            .enumerate()
            .map(|(i, s)| (s.as_str(), i))
            .collect();
        list.sort_by_key(|a| pos_map.get(a.id.as_str()).copied().unwrap_or(usize::MAX));
    } else {
        list.sort_by(|a, b| a.name.cmp(&b.name));
    }
    list
}

pub(crate) fn resolve_lnk_target(lnk: &Path) -> Option<String> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        let wide = to_wide(&lnk.to_string_lossy());
        persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        let mut buf = [0u16; 520];
        let mut fd = Default::default();
        if link.GetPath(&mut buf, &mut fd, SLGP_RAWPATH.0 as u32).is_ok() {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..len]);
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

pub(crate) fn resolve_lnk_args_and_aumid(lnk: &Path) -> (Option<String>, Option<String>) {
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else {
            return (None, None);
        };
        let Ok(persist) = link.cast::<IPersistFile>() else {
            return (None, None);
        };
        let wide = to_wide(&lnk.to_string_lossy());
        if persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).is_err() {
            return (None, None);
        }
        let mut abuf = [0u16; 520];
        let args = if link.GetArguments(&mut abuf).is_ok() {
            let len = abuf.iter().position(|&c| c == 0).unwrap_or(abuf.len());
            let s = String::from_utf16_lossy(&abuf[..len]).trim().to_string();
            if s.is_empty() { None } else { Some(s) }
        } else {
            None
        };
        let aumid = link.cast::<IPropertyStore>().ok().and_then(|store| {
            let fmtid_app = GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3);
            let pk = PROPERTYKEY { fmtid: fmtid_app, pid: 5 };
            let mut pv = store.GetValue(&pk).ok()?;
            let s = PropVariantToStringAlloc(&pv)
                .ok()
                .map(|pw| {
                    let txt = pw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pw.0 as *const _));
                    txt
                })
                .unwrap_or_default();
            let _ = PropVariantClear(&mut pv);
            let t = s.trim();
            if t.is_empty() { None } else { Some(t.to_string()) }
        });
        (args, aumid)
    }
}

fn query_process_command_line(pid: u32, creation_time: u64) -> Option<String> {
    if pid == 0 {
        return None;
    }
    static CMD_CACHE: OnceLock<Mutex<HashMap<(u32, u64), Option<String>>>> = OnceLock::new();
    let cache = CMD_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (pid, creation_time);
    if creation_time != 0 {
        if let Ok(g) = cache.lock() {
            if let Some(hit) = g.get(&key) {
                return hit.clone();
            }
        }
    }

    type NtQueryInfoProcFn = unsafe extern "system" fn(
        windows::Win32::Foundation::HANDLE,
        u32,
        *mut std::ffi::c_void,
        u32,
        *mut u32,
    ) -> i32;

    static NT_QUERY_FN: OnceLock<Option<usize>> = OnceLock::new();
    let fn_addr = *NT_QUERY_FN.get_or_init(|| unsafe {
        let dll = to_wide("ntdll.dll");
        let hmod = GetModuleHandleW(PCWSTR(dll.as_ptr())).ok()?;
        let p = GetProcAddress(hmod, windows::core::s!("NtQueryInformationProcess"))?;
        Some(p as usize)
    });
    let Some(addr) = fn_addr else {
        return None;
    };
    let nt_query: NtQueryInfoProcFn = unsafe { std::mem::transmute(addr) };

    #[repr(C)]
    struct UnicodeStringRaw {
        length: u16,
        maximum_length: u16,
        buffer: *const u16,
    }

    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;
    const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;

    let result = unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let mut buf = vec![0u8; 4096];
        let mut ret_len = 0u32;
        let mut status = nt_query(
            h,
            PROCESS_COMMAND_LINE_INFORMATION,
            buf.as_mut_ptr() as *mut _,
            buf.len() as u32,
            &mut ret_len,
        );
        if (status == STATUS_INFO_LENGTH_MISMATCH || status == STATUS_BUFFER_TOO_SMALL)
            && ret_len as usize > buf.len()
            && (ret_len as usize) <= 65536
        {
            buf.resize(ret_len as usize, 0);
            status = nt_query(
                h,
                PROCESS_COMMAND_LINE_INFORMATION,
                buf.as_mut_ptr() as *mut _,
                buf.len() as u32,
                &mut ret_len,
            );
        }
        let _ = windows::Win32::Foundation::CloseHandle(h);
        if status < 0 || buf.len() < std::mem::size_of::<UnicodeStringRaw>() {
            None
        } else {
            let us = &*(buf.as_ptr() as *const UnicodeStringRaw);
            let byte_len = us.length as usize;
            let start = buf.as_ptr() as usize;
            let end = start + buf.len();
            let ptr = us.buffer as usize;
            if byte_len == 0
                || byte_len % 2 != 0
                || ptr < start
                || ptr > end
                || end - ptr < byte_len
            {
                None
            } else {
                let slice = std::slice::from_raw_parts(us.buffer, byte_len / 2);
                let s = String::from_utf16_lossy(slice).trim().to_string();
                if s.is_empty() { None } else { Some(s) }
            }
        }
    };

    if creation_time != 0 {
        if let Ok(mut g) = cache.lock() {
            if g.len() >= 256 {
                g.clear();
            }
            g.insert(key, result.clone());
        }
    }
    result
}

fn extract_cli_flag_value(args: &str, flags: &[&str]) -> Option<String> {
    let lower = args.to_ascii_lowercase();
    let bytes = args.as_bytes();
    for flag in flags {
        let fl = flag.to_ascii_lowercase();
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find(&fl) {
            let idx = search_from + rel;
            let outer_quoted = idx > 0 && bytes[idx - 1] == b'"';
            let boundary_ok = idx == 0 || bytes[idx - 1].is_ascii_whitespace() || outer_quoted;
            let after_idx = idx + fl.len();
            if boundary_ok && after_idx < args.len() {
                let next_b = bytes[after_idx];
                if next_b == b'=' {
                    let rest = &args[after_idx + 1..];
                    let val = if let Some(after_q) = rest.strip_prefix('"') {
                        after_q.split('"').next().unwrap_or("")
                    } else if outer_quoted {
                        rest.split('"').next().unwrap_or("")
                    } else {
                        rest.split_whitespace().next().unwrap_or("")
                    };
                    let clean = val.trim();
                    if !clean.is_empty() {
                        return Some(clean.to_string());
                    }
                } else if next_b.is_ascii_whitespace() {
                    let rest = args[after_idx..].trim_start();
                    let val = if let Some(after_q) = rest.strip_prefix('"') {
                        after_q.split('"').next().unwrap_or("")
                    } else {
                        rest.split_whitespace().next().unwrap_or("")
                    };
                    let clean = val.trim();
                    if !clean.is_empty() && !clean.starts_with('-') {
                        return Some(clean.to_string());
                    }
                }
            }
            search_from = after_idx.min(lower.len());
        }
    }
    None
}

fn extract_profile_dir_raw(args: Option<&str>) -> Option<String> {
    extract_cli_flag_value(args?, &["--profile-directory"])
}

fn extract_user_data_dir_raw(base_exe: &str, args: Option<&str>) -> Option<String> {
    let a = args?;
    match base_exe {
        "firefox.exe" | "waterfox.exe" | "zen.exe" => {
            extract_cli_flag_value(a, &["--profile", "-profile"])
        }
        "chrome.exe"
        | "msedge.exe"
        | "brave.exe"
        | "vivaldi.exe"
        | "opera.exe"
        | "chromium.exe"
        | "arc.exe" => extract_cli_flag_value(a, &["--user-data-dir"]),
        _ => None,
    }
}

fn normalize_user_data_dir_path(raw: &str) -> String {
    let mut s = raw.trim().trim_matches('"').trim().to_string();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        s = stripped.to_string();
    }
    s = s.replace('/', "\\");
    let mut collapsed = String::with_capacity(s.len());
    let mut prev_slash = false;
    for ch in s.chars() {
        if ch == '\\' {
            if !prev_slash || collapsed.is_empty() {
                collapsed.push(ch);
            }
            prev_slash = true;
        } else {
            prev_slash = false;
            collapsed.push(ch);
        }
    }
    while collapsed.len() > 3 && collapsed.ends_with('\\') {
        collapsed.pop();
    }
    collapsed.to_ascii_lowercase()
}

fn is_default_browser_user_data_dir(base_exe: &str, norm_path: &str) -> bool {
    let Ok(local_app) = std::env::var("LOCALAPPDATA") else {
        return false;
    };
    let la = normalize_user_data_dir_path(&local_app);
    if la.is_empty() {
        return false;
    }
    let rel = match base_exe {
        "chrome.exe" => r"\google\chrome\user data",
        "msedge.exe" => r"\microsoft\edge\user data",
        "brave.exe" => r"\bravesoftware\brave-browser\user data",
        "vivaldi.exe" => r"\vivaldi\user data",
        "chromium.exe" => r"\chromium\user data",
        _ => return false,
    };
    norm_path == format!("{la}{rel}")
}

fn fnv1a64_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn extract_custom_user_data_tag(base_exe: &str, args: Option<&str>) -> Option<String> {
    let raw = extract_user_data_dir_raw(base_exe, args)?;
    let norm = normalize_user_data_dir_path(&raw);
    if norm.is_empty() || is_default_browser_user_data_dir(base_exe, &norm) {
        return None;
    }
    Some(fnv1a64_hex(&norm))
}

fn extract_profile_tag_from_args(args: Option<&str>) -> Option<String> {
    extract_profile_dir_raw(args).map(|clean| format!("profile={clean}"))
}

fn is_multi_profile_browser(base_exe: &str) -> bool {
    matches!(
        base_exe,
        "chrome.exe"
            | "msedge.exe"
            | "brave.exe"
            | "vivaldi.exe"
            | "opera.exe"
            | "firefox.exe"
            | "waterfox.exe"
            | "chromium.exe"
            | "arc.exe"
            | "zen.exe"
    )
}

fn is_bare_browser_aumid_root(s: &str) -> bool {
    matches!(
        s,
        "chrome"
            | "msedge"
            | "brave"
            | "chromium"
            | "vivaldi"
            | "opera"
            | "arc"
            | "zen"
            | "firefox"
            | "waterfox"
    )
}

fn normalize_profile_slug(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn resolve_effective_browser_aumid(
    base_exe: &str,
    raw_aumid: Option<String>,
    args_or_cmd: Option<&str>,
    proc_cmd: Option<&str>,
) -> Option<String> {
    if raw_aumid
        .as_deref()
        .is_some_and(|a| a.to_ascii_lowercase().contains("._crx_"))
    {
        return raw_aumid;
    }
    if is_multi_profile_browser(base_exe) {
        let udd = extract_custom_user_data_tag(base_exe, args_or_cmd)
            .or_else(|| extract_custom_user_data_tag(base_exe, proc_cmd));
        let prof = extract_profile_dir_raw(args_or_cmd)
            .or_else(|| extract_profile_dir_raw(proc_cmd));
        match (udd, prof) {
            (Some(u), Some(p)) => return Some(format!("userdata={u};profile={p}")),
            (Some(u), None) => return Some(format!("userdata={u}")),
            (None, Some(p)) => return Some(format!("profile={p}")),
            (None, None) => {}
        }
    }
    raw_aumid
}

fn canonical_browser_group_suffix(
    base_exe: &str,
    aumid: Option<&str>,
    args_or_cmd: Option<&str>,
) -> Option<String> {
    if let Some(a) = aumid.map(str::trim).filter(|s| !s.is_empty()) {
        let al = a.to_ascii_lowercase();
        if al.contains("._crx_") {
            return Some(format!("aumid::{al}"));
        }
    }
    if is_multi_profile_browser(base_exe) {
        let udd = extract_custom_user_data_tag(base_exe, args_or_cmd);
        let prof_slug = extract_profile_dir_raw(args_or_cmd)
            .map(|r| normalize_profile_slug(&r))
            .filter(|s| !s.is_empty());
        match (udd, prof_slug) {
            (Some(u), Some(p)) => return Some(format!("userdata::{u}::profile::{p}")),
            (Some(u), None) => return Some(format!("userdata::{u}")),
            (None, Some(p)) => return Some(format!("profile::{p}")),
            (None, None) => {}
        }
    }
    let a = aumid.map(str::trim).filter(|s| !s.is_empty())?;
    let al = a.to_ascii_lowercase();
    if let Some(rest) = al.strip_prefix("userdata=") {
        if let Some((u_raw, p_raw)) = rest.split_once(";profile=") {
            let u = u_raw.trim();
            let p_slug = normalize_profile_slug(p_raw);
            if !u.is_empty() && !p_slug.is_empty() {
                return Some(format!("userdata::{u}::profile::{p_slug}"));
            }
            if !u.is_empty() {
                return Some(format!("userdata::{u}"));
            }
        } else {
            let u = rest.trim();
            if !u.is_empty() {
                return Some(format!("userdata::{u}"));
            }
        }
    }
    if let Some(raw_prof) = al.strip_prefix("profile=") {
        let slug = normalize_profile_slug(raw_prof);
        if !slug.is_empty() {
            return Some(format!("profile::{slug}"));
        }
    }
    if let Some(pos) = al.find(".userdata.") {
        let prefix = &al[..pos];
        let tail = &al[pos + ".userdata.".len()..];
        let slug = normalize_profile_slug(tail);
        if !slug.is_empty() && is_bare_browser_aumid_root(prefix) {
            return Some(format!("profile::{slug}"));
        }
        return Some(format!("aumid::{al}"));
    }
    if is_multi_profile_browser(base_exe) {
        if let Some((prefix, last)) = al.rsplit_once('.') {
            let last_slug = normalize_profile_slug(last);
            if is_bare_browser_aumid_root(prefix)
                && (last_slug == "default"
                    || last_slug.starts_with("profile")
                    || last_slug.starts_with("guest"))
            {
                return Some(format!("profile::{last_slug}"));
            }
        } else if is_bare_browser_aumid_root(&al) {
            return Some("profile::default".to_string());
        }
        return Some(format!("aumid::{al}"));
    }
    if should_split_by_aumid(base_exe, a) {
        Some(format!("aumid::{al}"))
    } else {
        None
    }
}

fn base_exe_of_key(k: &str) -> &str {
    k.split("::").next().unwrap_or(k)
}

fn should_split_by_aumid(base_exe: &str, aumid: &str) -> bool {
    let al = aumid.to_ascii_lowercase();
    if is_multi_profile_browser(base_exe) {
        return true;
    }
    al.contains(".userdata.") || al.contains("._crx_")
}

pub fn exe_key(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_ascii_lowercase()
}

unsafe fn is_window_cloaked(hwnd: HWND) -> bool {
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

unsafe fn window_exe_path(hwnd: HWND) -> String {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return String::new();
    }
    let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return String::new();
    };
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(
        h,
        PROCESS_NAME_WIN32,
        windows::core::PWSTR(buf.as_mut_ptr()),
        &mut len,
    )
    .is_ok();
    let _ = windows::Win32::Foundation::CloseHandle(h);
    if !ok || len == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

/// Extracts a real app name when a generic runtime/host (`VSCodium`, `Electron`, etc.) hosts a distinct app like Windhawk.
pub fn clean_host_app_name(exe_stem: &str, window_title: &str) -> Option<String> {
    let stem = exe_stem.trim().to_ascii_lowercase();
    let is_generic_host = matches!(
        stem.as_str(),
        "vscodium" | "electron" | "applicationframehost" | "javaw" | "java" | "pythonw" | "nw" | "msedgewebview2"
    );
    if !is_generic_host {
        return None;
    }
    let t = window_title.trim();
    if t.is_empty() {
        return None;
    }
    if stem == "vscodium" && t.to_ascii_lowercase().contains("windhawk") {
        return Some("Windhawk".to_string());
    }
    for sep in [" — ", " - ", " – "] {
        if let Some((_, tail)) = t.rsplit_once(sep) {
            let clean = tail.trim();
            let cl = clean.to_ascii_lowercase();
            if !clean.is_empty()
                && !matches!(cl.as_str(), "vscodium" | "electron" | "applicationframehost")
                && clean.chars().count() <= 32
            {
                return Some(clean.to_string());
            }
        }
    }
    if t.chars().count() <= 32 {
        Some(t.to_string())
    } else {
        None
    }
}

pub(crate) fn read_pe_version_string(exe_path: &str, field: &str) -> Option<String> {
    if exe_path.is_empty() || !Path::new(exe_path).exists() {
        return None;
    }
    unsafe {
        let wide = to_wide(exe_path);
        let size = GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(PCWSTR(wide.as_ptr()), 0, size, buf.as_mut_ptr() as *mut _).is_err() {
            return None;
        }
        let mut trans_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut trans_len = 0u32;
        let trans_sub = to_wide("\\VarFileInfo\\Translation");
        let mut codepage = String::new();
        if VerQueryValueW(
            buf.as_ptr() as *const _,
            PCWSTR(trans_sub.as_ptr()),
            &mut trans_ptr,
            &mut trans_len,
        )
        .as_bool()
            && !trans_ptr.is_null()
            && trans_len >= 4
        {
            let words = std::slice::from_raw_parts(trans_ptr as *const u16, 2);
            codepage = format!("{:04x}{:04x}", words[0], words[1]);
        }

        let candidates: [&str; 4] = [
            if codepage.is_empty() { "040904B0" } else { codepage.as_str() },
            "080404B0",
            "040904B0",
            "040904E4",
        ];
        for cp in candidates {
            let sub = to_wide(&format!("\\StringFileInfo\\{cp}\\{field}"));
            let mut val_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let mut val_len = 0u32;
            if VerQueryValueW(
                buf.as_ptr() as *const _,
                PCWSTR(sub.as_ptr()),
                &mut val_ptr,
                &mut val_len,
            )
            .as_bool()
                && !val_ptr.is_null()
                && val_len > 1
            {
                let sl = std::slice::from_raw_parts(val_ptr as *const u16, val_len as usize);
                let end = sl.iter().position(|&c| c == 0).unwrap_or(sl.len());
                let text = String::from_utf16_lossy(&sl[..end]).trim().to_string();
                let tl = text.to_ascii_lowercase();
                if !text.is_empty()
                    && !matches!(
                        tl.as_str(),
                        "application" | "launcher" | "bootstrap" | "electron" | "TODO"
                    )
                {
                    return Some(text);
                }
            }
        }
    }
    None
}

#[derive(Debug, Default, Clone)]
pub(crate) struct WindowAppProps {
    pub relaunch_command: Option<String>,
    pub relaunch_icon: Option<String>,
    pub relaunch_display_name: Option<String>,
    pub aumid: Option<String>,
}

unsafe fn read_window_prop_strings(hwnd: isize) -> WindowAppProps {
    if hwnd == 0 {
        return WindowAppProps::default();
    }
    let Ok(store): windows::core::Result<IPropertyStore> =
        SHGetPropertyStoreForWindow(HWND(hwnd as *mut _))
    else {
        return WindowAppProps::default();
    };
    let read_pk = |pid: u32| -> Option<String> {
        let fmtid_app = GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3);
        let pk = PROPERTYKEY { fmtid: fmtid_app, pid };
        let Ok(mut pv) = store.GetValue(&pk) else {
            return None;
        };
        let s = PropVariantToStringAlloc(&pv)
            .ok()
            .map(|pw| {
                let txt = pw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(pw.0 as *const _));
                txt
            })
            .unwrap_or_default();
        let _ = PropVariantClear(&mut pv);
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    };
    const PID_RELAUNCH_COMMAND: u32 = 2;
    const PID_RELAUNCH_ICON_RESOURCE: u32 = 3;
    const PID_RELAUNCH_DISPLAY_NAME: u32 = 4;
    const PID_APP_USER_MODEL_ID: u32 = 5;
    WindowAppProps {
        relaunch_command: read_pk(PID_RELAUNCH_COMMAND),
        relaunch_icon: read_pk(PID_RELAUNCH_ICON_RESOURCE),
        relaunch_display_name: read_pk(PID_RELAUNCH_DISPLAY_NAME),
        aumid: read_pk(PID_APP_USER_MODEL_ID),
    }
}

unsafe fn read_window_prop_strings_cached(
    hwnd: isize,
    pid: u32,
    creation_time: u64,
) -> WindowAppProps {
    if hwnd == 0 {
        return WindowAppProps::default();
    }
    let cache = window_props_cache();
    let key = (hwnd, pid, creation_time);
    if pid != 0 && creation_time != 0 {
        if let Ok(g) = cache.lock() {
            if let Some(hit) = g.get(&key) {
                return hit.clone();
            }
        }
    }
    let props = read_window_prop_strings(hwnd);
    if pid != 0 && creation_time != 0 {
        if let Ok(mut g) = cache.lock() {
            if g.len() >= 512 {
                g.clear();
            }
            g.insert(key, props.clone());
        }
    }
    props
}

unsafe fn read_window_prop_strings_for_hwnd(hwnd: isize) -> WindowAppProps {
    if hwnd == 0 || !IsWindow(HWND(hwnd as *mut _)).as_bool() {
        return WindowAppProps::default();
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut pid));
    let creation_time = if pid != 0 {
        query_process_image_and_time(pid).and_then(|(_, ct)| ct).unwrap_or(0)
    } else {
        0
    };
    read_window_prop_strings_cached(hwnd, pid, creation_time)
}

unsafe fn read_window_relaunch_or_aumid_name_from_props(props: &WindowAppProps) -> Option<String> {
    if let Some(disp) = &props.relaunch_display_name {
        let resolved = jumplist::resolve_indirect_string(disp);
        let t = resolved.trim();
        if !t.is_empty() && !t.starts_with('@') {
            return Some(t.to_string());
        }
    }
    if let Some(aumid) = &props.aumid {
        let aw = to_wide(aumid);
        if let Ok(item) = SHCreateItemInKnownFolder::<_, IShellItem>(
            &FOLDERID_AppsFolder,
            KF_FLAG_DEFAULT,
            PCWSTR(aw.as_ptr()),
        ) {
            if let Ok(name_pw) = item.GetDisplayName(SIGDN_NORMALDISPLAY) {
                let name = name_pw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(name_pw.0 as *const _));
                if !name.trim().is_empty() {
                    return Some(name.trim().to_string());
                }
            }
        }
    }
    None
}

pub fn resolve_window_app_display_name(hwnd: isize, exe_path: &str, window_title: &str) -> String {
    let props = if hwnd != 0 {
        unsafe { read_window_prop_strings(hwnd) }
    } else {
        WindowAppProps::default()
    };
    resolve_window_app_display_name_with_props(hwnd, 0, 0, exe_path, window_title, &props)
}

pub(crate) fn resolve_window_app_display_name_with_props(
    hwnd: isize,
    pid: u32,
    creation_time: u64,
    exe_path: &str,
    window_title: &str,
    props: &WindowAppProps,
) -> String {
    let stem = Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("App")
        .to_string();

    if hwnd != 0 {
        let mut cls = [0u16; 64];
        let clen = unsafe { GetClassNameW(HWND(hwnd as *mut _), &mut cls) };
        let cname = String::from_utf16_lossy(&cls[..clen as usize]);
        if cname == "FluentBarSettingsV3" {
            return if window_title.trim().is_empty() { "Batten" } else { window_title }.to_owned();
        }
        let hcache = hwnd_name_cache();
        let ck = (hwnd, pid, creation_time, normalize_icon_path_key(exe_path));
        let prop_name = if let Ok(g) = hcache.lock() {
            g.get(&ck).cloned()
        } else {
            None
        };
        let prop_name = match prop_name {
            Some(cached_opt) => cached_opt,
            None => {
                let resolved = unsafe { read_window_relaunch_or_aumid_name_from_props(props) };
                if let Ok(mut g) = hcache.lock() {
                    if g.len() >= 512 {
                        g.clear();
                    }
                    g.insert(ck, resolved.clone());
                }
                resolved
            }
        };
        if let Some(name) = prop_name {
            return name;
        }
    }

    if let Some(host_name) = clean_host_app_name(&stem, window_title) {
        return host_name;
    }

    let sl = stem.to_ascii_lowercase();
    match sl.as_str() {
        "explorer" => return "文件资源管理器".to_string(),
        "weixin" | "wechat" => return "微信".to_string(),
        "qq" => return "QQ".to_string(),
        "hipsmain" => return "火绒安全".to_string(),
        "argus" | "argus-admin" => return "Argus".to_string(),
        "taskmgr" => return "任务管理器".to_string(),
        "windowsterminal" | "wt" => return "终端".to_string(),
        _ => {}
    }

    let cache = pe_name_cache();
    let key_l = normalize_icon_path_key(exe_path);
    if let Ok(g) = cache.lock() {
        if let Some(cached) = g.get(&key_l) {
            return cached.clone();
        }
    }
    let resolved = read_pe_version_string(exe_path, "FileDescription")
        .or_else(|| read_pe_version_string(exe_path, "ProductName"))
        .unwrap_or_else(|| stem.clone());
    if let Ok(mut g) = cache.lock() {
        g.insert(key_l, resolved.clone());
    }
    resolved
}

pub fn enumerate_live_windows(flashing_hwnds: &HashSet<isize>) -> Vec<LiveWindow> {
    struct Ctx<'a> {
        out: Vec<LiveWindow>,
        fg: isize,
        fg_root: isize,
        self_pid: u32,
        vleft: i32,
        vtop: i32,
        vright: i32,
        vbottom: i32,
        flashing: &'a HashSet<isize>,
        processes: HashMap<u32, Option<(String, Option<u64>)>>,
    }

    let fg = unsafe { GetForegroundWindow() };
    let self_pid = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
    let (vleft, vtop, vright, vbottom) = unsafe {
        let vl = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vt = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if vw > 0 && vh > 0 {
            (vl, vt, vl + vw, vt + vh)
        } else {
            (i32::MIN / 2, i32::MIN / 2, i32::MAX / 2, i32::MAX / 2)
        }
    };
    let mut ctx = Ctx {
        out: Vec::new(),
        fg: fg.0 as isize,
        fg_root: unsafe { GetAncestor(fg, GA_ROOTOWNER).0 as isize },
        self_pid,
        vleft,
        vtop,
        vright,
        vbottom,
        flashing: flashing_hwnds,
        processes: HashMap::new(),
    };

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx<'_>);
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut cls = [0u16; 64];
        let clen = GetClassNameW(hwnd, &mut cls);
        let cname = String::from_utf16_lossy(&cls[..clen as usize]);

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == ctx.self_pid && cname != "FluentBarSettingsV3" {
            return BOOL(1);
        }
        if is_window_cloaked(hwnd) {
            return BOOL(1);
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }
        const WS_EX_NOACTIVATE_U32: u32 = 0x0800_0000;
        if ((ex & WS_EX_NOACTIVATE_U32) != 0 || (ex & WS_EX_TRANSPARENT.0) != 0)
            && (ex & WS_EX_APPWINDOW.0) == 0
        {
            return BOOL(1);
        }
        let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
        if !owner.0.is_null() && (ex & WS_EX_APPWINDOW.0) == 0 {
            return BOOL(1);
        }

        if (ex & WS_EX_LAYERED.0) != 0 && (ex & WS_EX_APPWINDOW.0) == 0 {
            let mut alpha = 255u8;
            let mut flags = Default::default();
            if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)).is_ok()
                && (flags.0 & LWA_ALPHA.0) != 0
                && alpha == 0
            {
                return BOOL(1);
            }
        }
        if !IsIconic(hwnd).as_bool() {
            let mut wr = RECT::default();
            if GetWindowRect(hwnd, &mut wr).is_ok() {
                if (wr.right - wr.left) <= 2 || (wr.bottom - wr.top) <= 2 {
                    return BOOL(1);
                }
                if (ex & WS_EX_APPWINDOW.0) == 0
                    && (wr.right <= ctx.vleft
                        || wr.left >= ctx.vright
                        || wr.bottom <= ctx.vtop
                        || wr.top >= ctx.vbottom)
                {
                    return BOOL(1);
                }
            }
        }

        let mut tbuf = [0u16; 256];
        let tlen = GetWindowTextW(hwnd, &mut tbuf);
        if tlen == 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&tbuf[..tlen as usize]);

        if matches!(
            cname.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
                | "InputWindow"
                | "IPTip_Main_Window"
                | "MSCTFIME UI"
                | "Xaml_WindowedPopupClass"
                | "ApplicationFrameInputSinkWindow"
        ) || cname.contains("Voice")
            || cname.contains("Candidate")
            || cname.contains("Cicero")
        {
            return BOOL(1);
        }

        let Some((exe_path, creation_time)) = ctx.processes.entry(pid)
            .or_insert_with(|| query_process_image_and_time(pid)).as_ref().cloned()
        else {
            return BOOL(1);
        };
        let exe_file_lower = Path::new(&exe_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(
            exe_file_lower.as_str(),
            "textinputhost.exe" | "inputapp.exe" | "ctfmon.exe" | "chxime.exe"
        ) {
            return BOOL(1);
        }
        let h_raw = hwnd.0 as isize;
        let process_image = creation_time.map(|_| exe_path.to_ascii_lowercase()).unwrap_or_default();
        let process_creation_time = creation_time.unwrap_or(0);
        let props = read_window_prop_strings_cached(h_raw, pid, process_creation_time);
        let mut exe_name = resolve_window_app_display_name_with_props(
            h_raw,
            pid,
            process_creation_time,
            &exe_path,
            &title,
            &props,
        );
        if exe_name.is_empty() {
            exe_name = Path::new(&exe_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("App")
                .to_string();
        }
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize;
        let active = h_raw == ctx.fg
            || h_raw == ctx.fg_root
            || crate::native::is_window_foreground_or_owned(hwnd);
        let base_id = exe_key(&exe_path);
        let proc_cmd = if is_multi_profile_browser(&base_id) && pid != 0 {
            query_process_command_line(pid, process_creation_time)
        } else {
            None
        };
        let app_user_model_id = resolve_effective_browser_aumid(
            &base_id,
            props.aumid,
            props.relaunch_command.as_deref(),
            proc_cmd.as_deref(),
        );

        ctx.out.push(LiveWindow {
            hwnd: h_raw,
            pid,
            process_image,
            process_creation_time,
            title,
            exe_path,
            exe_name,
            app_user_model_id,
            monitor_handle: mon,
            is_active: active,
            is_flashing: ctx.flashing.contains(&h_raw),
        });
        BOOL(1)
    }

    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx<'_> as isize));
    }
    ctx.out
}

fn live_window_group_key(w: &LiveWindow) -> String {
    let base = exe_key(&w.exe_path);
    if base == "vscodium.exe"
        && (w.exe_name.eq_ignore_ascii_case("windhawk")
            || w.exe_path.to_ascii_lowercase().contains("\\windhawk\\"))
    {
        return "windhawk.exe".to_string();
    }
    if let Some(suffix) = canonical_browser_group_suffix(&base, w.app_user_model_id.as_deref(), None) {
        return format!("{base}::{suffix}");
    }
    if matches!(
        base.as_str(),
        "vscodium.exe" | "electron.exe" | "applicationframehost.exe"
    ) && !w.exe_name.is_empty()
        && !w.exe_name.eq_ignore_ascii_case("vscodium")
        && !w.exe_name.eq_ignore_ascii_case("electron")
    {
        format!("{base}::{}", w.exe_name.to_ascii_lowercase())
    } else {
        base
    }
}

fn is_explorer_namespace_pin(p: &PinnedApp) -> bool {
    p.app_user_model_id
        .as_deref()
        .is_some_and(|id| id.eq_ignore_ascii_case("Microsoft.Windows.Explorer"))
        || p.id == "file explorer"
        || is_file_explorer_shortcut_path(&p.lnk_path.to_string_lossy())
}

fn claim_matching_live_key_for_pin<'a, I>(
    p: &PinnedApp,
    base_pin_count: usize,
    available_keys: I,
) -> Option<String>
where
    I: IntoIterator<Item = &'a str>,
{
    let keys: Vec<&str> = available_keys.into_iter().collect();
    // The shell's File Explorer shortcut targets a namespace item (or a third-party file manager override).
    if is_explorer_namespace_pin(p) {
        if !p.target_exe.is_empty() {
            let ov_key = exe_key(&p.target_exe);
            if !ov_key.is_empty() && keys.contains(&ov_key.as_str()) {
                return Some(ov_key);
            }
        }
        if keys.contains(&"explorer.exe") {
            return Some("explorer.exe".to_string());
        }
    }
    let base = base_exe_of_key(&p.id);
    if p.id == base {
        let def_key = format!("{base}::profile::default");
        if keys.iter().any(|&k| k == def_key) {
            return Some(def_key);
        }
        if base_pin_count == 1 && !is_multi_profile_browser(base) {
            let prefix = format!("{base}::");
            let mut matching: Vec<&str> = keys.into_iter().filter(|k| k.starts_with(&prefix)).collect();
            matching.sort();
            if matching.len() == 1 {
                return Some(matching[0].to_string());
            }
        }
    } else if p.id == format!("{base}::profile::default") {
        if keys.iter().any(|&k| k == base) {
            return Some(base.to_string());
        }
    } else if let Some(slug) = p.id.strip_prefix(&format!("{base}::profile::")) {
        let aumid_prefix = format!("{base}::aumid::");
        let mut matching: Vec<&str> = keys
            .into_iter()
            .filter(|k| {
                k.strip_prefix(&aumid_prefix)
                    .filter(|tail| !tail.contains("._crx_"))
                    .map(normalize_profile_slug)
                    .is_some_and(|norm| norm.ends_with(slug))
            })
            .collect();
        matching.sort();
        if matching.len() == 1 {
            return Some(matching[0].to_string());
        }
    }
    None
}

/// Synchronizes persistent global order of unpinned running apps once per refresh across ALL monitors.
/// Exited apps are pruned; newly launched apps append at the end in deterministic order.
pub fn sync_running_order(pinned: &[PinnedApp], windows: &[LiveWindow], running_order: &mut Vec<String>) {
    let mut base_pin_counts: HashMap<&str, usize> = HashMap::new();
    for p in pinned {
        *base_pin_counts.entry(base_exe_of_key(&p.id)).or_insert(0) += 1;
    }
    let mut pinned_keys: HashSet<String> = pinned.iter().map(|p| p.id.clone()).collect();
    let mut live_keys = HashSet::new();
    let mut new_keys = Vec::new();
    for w in windows {
        let k = live_window_group_key(w);
        if live_keys.insert(k.clone()) {
            new_keys.push(k);
        }
    }
    for p in pinned {
        if !live_keys.contains(&p.id) {
            let avail: Vec<&str> = live_keys
                .iter()
                .map(|s| s.as_str())
                .filter(|k| !pinned_keys.contains(*k))
                .collect();
            if let Some(matched) = claim_matching_live_key_for_pin(
                p,
                base_pin_counts.get(base_exe_of_key(&p.id)).copied().unwrap_or(0),
                avail,
            ) {
                pinned_keys.insert(matched);
            }
        }
    }
    running_order.retain(|k| !pinned_keys.contains(k) && live_keys.contains(k));
    let mut append_list: Vec<String> = new_keys
        .into_iter()
        .filter(|k| !pinned_keys.contains(k) && !running_order.contains(k))
        .collect();
    if running_order.is_empty() {
        append_list.sort();
    }
    running_order.extend(append_list);
}

/// Builds stable-ordered taskbar entries for a single monitor without mutating `running_order`.
/// When `unified_order` is non-empty, pinned & running entries are unified so icons can be dragged anywhere.
pub fn build_taskbar_entries(
    pinned: &[PinnedApp],
    windows: &[LiveWindow],
    monitor_handle: isize,
    is_primary_monitor: bool,
    scope: WindowScope,
    running_order: &[String],
    unified_order: &[String],
) -> Vec<TaskbarEntry> {
    let mut grouped: HashMap<String, Vec<LiveWindow>> = HashMap::new();

    for w in windows {
        let visible_here = match scope {
            WindowScope::AllBars => true,
            WindowScope::MainAllSecondaryOwn => is_primary_monitor || w.monitor_handle == monitor_handle,
            WindowScope::OwnMonitor => w.monitor_handle == monitor_handle,
        };
        if !visible_here {
            continue;
        }
        let k = live_window_group_key(w);
        grouped.entry(k).or_default().push(w.clone());
    }

    let mut entries = Vec::new();
    let mut pinned_keys = HashSet::new();

    let mut base_pin_counts: HashMap<&str, usize> = HashMap::new();
    for p in pinned {
        *base_pin_counts.entry(base_exe_of_key(&p.id)).or_insert(0) += 1;
    }

    let mut exact_wins: Vec<Vec<LiveWindow>> = Vec::with_capacity(pinned.len());
    for p in pinned {
        pinned_keys.insert(p.id.clone());
        exact_wins.push(grouped.remove(&p.id).unwrap_or_default());
    }

    for (p, mut wins) in pinned.iter().zip(exact_wins) {
        if wins.is_empty() {
            if let Some(matched_key) = claim_matching_live_key_for_pin(
                p,
                base_pin_counts.get(base_exe_of_key(&p.id)).copied().unwrap_or(0),
                grouped.keys().map(|s| s.as_str()),
            ) {
                if let Some(w) = grouped.remove(&matched_key) {
                    wins = w;
                }
            }
        }
        let any_active = wins.iter().any(|w| w.is_active);
        let any_flashing = wins.iter().any(|w| w.is_flashing);
        let icon_hwnd = wins.first().map(|w| w.hwnd).unwrap_or(0);
        let icon_source = if is_explorer_namespace_pin(p)
            && !p.target_exe.is_empty()
            && Path::new(&p.target_exe).exists()
        {
            p.target_exe.clone()
        } else if !p.lnk_path.as_os_str().is_empty() {
            p.lnk_path.to_string_lossy().to_string()
        } else {
            p.target_exe.clone()
        };
        entries.push(TaskbarEntry {
            key: p.id.clone(),
            label: p.name.clone(),
            pinned: Some(p.clone()),
            windows: wins,
            icon_source,
            icon_hwnd,
            any_active,
            any_flashing,
        });
    }

    let mut push_unpinned = |k: String, wins: Vec<LiveWindow>| {
        let first = &wins[0];
        let any_active = wins.iter().any(|w| w.is_active);
        let any_flashing = wins.iter().any(|w| w.is_flashing);
        entries.push(TaskbarEntry {
            key: k,
            label: first.exe_name.clone(),
            pinned: None,
            icon_source: first.exe_path.clone(),
            icon_hwnd: first.hwnd,
            windows: wins,
            any_active,
            any_flashing,
        });
    };

    for k in running_order.iter() {
        if !pinned_keys.contains(k) {
            if let Some(wins) = grouped.remove(k) {
                push_unpinned(k.clone(), wins);
            }
        }
    }

    if !grouped.is_empty() {
        let mut leftovers: Vec<(String, Vec<LiveWindow>)> = grouped
            .into_iter()
            .filter(|(k, _)| !pinned_keys.contains(k))
            .collect();
        leftovers.sort_by(|a, b| a.0.cmp(&b.0));
        for (k, wins) in leftovers {
            push_unpinned(k, wins);
        }
    }

    if !unified_order.is_empty() {
        let pos_map: HashMap<&str, usize> = unified_order
            .iter()
            .enumerate()
            .map(|(i, s)| (s.as_str(), i))
            .collect();
        let mut with_idx: Vec<(usize, usize, TaskbarEntry)> = entries
            .into_iter()
            .enumerate()
            .map(|(orig, e)| {
                let rank = pos_map.get(e.key.as_str()).copied().unwrap_or(usize::MAX);
                (rank, orig, e)
            })
            .collect();
        with_idx.sort_by_key(|(rank, orig, _)| (*rank, *orig));
        entries = with_idx.into_iter().map(|(_, _, e)| e).collect();
    }

    entries
}

pub fn launch_pinned_entry(entry: &TaskbarEntry) {
    if let Some(p) = &entry.pinned {
        if is_explorer_namespace_pin(p) {
            let _ = open_default_file_manager();
            return;
        }
        let lnk_raw = resolve_lnk_target(&p.lnk_path).unwrap_or_default();
        let resolved_lnk = resolve_pin_exe_path(&p.name, &lnk_raw);
        let lnk_points_stale_host = !lnk_raw.is_empty()
            && !resolved_lnk.eq_ignore_ascii_case(&lnk_raw)
            && Path::new(&resolved_lnk).exists();
        let target = if lnk_points_stale_host {
            resolved_lnk
        } else if p.lnk_path.exists() {
            p.lnk_path.to_string_lossy().to_string()
        } else {
            p.target_exe.clone()
        };
        if !target.is_empty() {
            let _ = shell_open_deelevated(&target, None);
        }
    }
}

pub fn launch_new_instance(entry: &TaskbarEntry) {
    if entry.pinned.is_some() {
        launch_pinned_entry(entry);
        return;
    }
    if let Some(w) = entry.windows.first() {
        if !w.exe_path.is_empty() {
            let _ = shell_open_deelevated(&w.exe_path, None);
        }
    }
}

pub fn resolve_pin_exe_path(name: &str, exe_path: &str) -> String {
    let lower = exe_path.to_ascii_lowercase();
    let is_wh_ui = lower.contains("\\windhawk\\ui\\vscodium.exe")
        || (lower.ends_with("\\vscodium.exe") && name.eq_ignore_ascii_case("windhawk"));
    if is_wh_ui {
        if let Some(wh) = Path::new(exe_path)
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("windhawk.exe"))
        {
            if wh.exists() {
                return wh.to_string_lossy().to_string();
            }
        }
    }
    exe_path.to_string()
}

pub fn pin_app_to_taskbar(name: &str, exe_path: &str) -> bool {
    let resolved = resolve_pin_exe_path(name, exe_path);
    let exe_path = resolved.as_str();
    if exe_path.is_empty() {
        return false;
    }
    let Some(ad) = std::env::var_os("APPDATA").map(PathBuf::from) else {
        return false;
    };
    let dir = ad
        .join("Microsoft")
        .join("Internet Explorer")
        .join("Quick Launch")
        .join("User Pinned")
        .join("TaskBar");
    let _ = std::fs::create_dir_all(&dir);
    let raw_name = if !name.trim().is_empty() {
        name.trim().to_string()
    } else {
        Path::new(exe_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App")
            .to_string()
    };
    let safe: String = raw_name
        .chars()
        .map(|c| if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    let lnk_path = dir.join(format!("{safe}.lnk"));
    if lnk_path.exists() {
        return true;
    }
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else {
            return false;
        };
        let target_w = to_wide(exe_path);
        let _ = link.SetPath(PCWSTR(target_w.as_ptr()));
        if let Some(parent) = Path::new(exe_path).parent() {
            let wd = to_wide(&parent.to_string_lossy());
            let _ = link.SetWorkingDirectory(PCWSTR(wd.as_ptr()));
        }
        let Ok(persist) = link.cast::<IPersistFile>() else {
            return false;
        };
        let lnk_w = to_wide(&lnk_path.to_string_lossy());
        persist.Save(PCWSTR(lnk_w.as_ptr()), true).is_ok()
    }
}

pub fn unpin_app_from_taskbar(lnk_path: &Path) -> bool {
    let Some(ad) = std::env::var_os("APPDATA").map(PathBuf::from) else {
        return false;
    };
    let dir = ad
        .join("Microsoft")
        .join("Internet Explorer")
        .join("Quick Launch")
        .join("User Pinned")
        .join("TaskBar");
    if lnk_path.starts_with(&dir) && lnk_path.exists() {
        return std::fs::remove_file(lnk_path).is_ok();
    }
    false
}

fn query_process_image_and_time(pid: u32) -> Option<(String, Option<u64>)> {
    if pid == 0 {
        return None;
    }
    static PID_IMAGE_TIME_CACHE: OnceLock<
        Mutex<HashMap<u32, (std::time::Instant, Option<(String, Option<u64>)>)>>,
    > = OnceLock::new();
    let cache = PID_IMAGE_TIME_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let now = std::time::Instant::now();
    if let Ok(g) = cache.lock() {
        if let Some((ts, cached)) = g.get(&pid) {
            if now.duration_since(*ts) < std::time::Duration::from_secs(10) {
                return cached.clone();
            }
        }
    }
    let res = unsafe {
        let Some(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok() else {
            if let Ok(mut g) = cache.lock() {
                if g.len() >= 512 {
                    g.retain(|_, (ts, _)| now.duration_since(*ts) < std::time::Duration::from_secs(10));
                    if g.len() >= 512 {
                        g.clear();
                    }
                }
                g.insert(pid, (now, None));
            }
            return None;
        };
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let img_ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let mut ct = FILETIME::default();
        let mut et = FILETIME::default();
        let mut kt = FILETIME::default();
        let mut ut = FILETIME::default();
        let times_ok = GetProcessTimes(h, &mut ct, &mut et, &mut kt, &mut ut).is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(h);
        if !img_ok || len == 0 {
            None
        } else {
            let image = String::from_utf16_lossy(&buf[..len as usize]);
            let ctime = ((ct.dwHighDateTime as u64) << 32) | (ct.dwLowDateTime as u64);
            Some((image, times_ok.then_some(ctime)))
        }
    };
    if let Ok(mut g) = cache.lock() {
        if g.len() >= 512 {
            g.retain(|_, (ts, _)| now.duration_since(*ts) < std::time::Duration::from_secs(10));
            if g.len() >= 512 {
                g.clear();
            }
        }
        g.insert(pid, (now, res.clone()));
    }
    res
}

fn query_pid_identity(pid: u32) -> Option<(String, u64)> {
    let (image, creation_time) = query_process_image_and_time(pid)?;
    Some((image.to_ascii_lowercase(), creation_time?))
}

#[derive(Debug, Clone)]
pub struct EndTaskWindowIdentity {
    pub hwnd: isize,
    pub pid: u32,
    pub image: String,
    pub creation_time: u64,
}

#[derive(Debug, Clone)]
pub struct EndTaskTarget {
    pub label: String,
    pub windows: Vec<EndTaskWindowIdentity>,
}

pub fn capture_end_task_target(entry: &TaskbarEntry) -> EndTaskTarget {
    let self_pid = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
    let mut windows = Vec::new();
    let mut seen_pids = HashSet::new();
    for w in &entry.windows {
        if w.pid == 0 || w.process_image.is_empty() || w.process_creation_time == 0 {
            continue;
        }
        let h = HWND(w.hwnd as *mut _);
        if !unsafe { IsWindow(h).as_bool() } {
            continue;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
        }
        if pid != w.pid || pid == self_pid || seen_pids.contains(&pid) {
            continue;
        }
        let Some((image, creation_time)) = query_pid_identity(pid) else {
            continue;
        };
        if image != w.process_image || creation_time != w.process_creation_time {
            continue;
        }
        if image.ends_with("\\explorer.exe") || image == "explorer.exe" {
            continue;
        }
        seen_pids.insert(pid);
        windows.push(EndTaskWindowIdentity {
            hwnd: w.hwnd,
            pid,
            image,
            creation_time,
        });
    }
    let label = entry.label.trim().to_string();
    EndTaskTarget { label, windows }
}

fn collect_live_end_task_targets<'a>(target: &'a EndTaskTarget) -> Vec<&'a EndTaskWindowIdentity> {
    let mut confirmed: Vec<&EndTaskWindowIdentity> = Vec::new();
    for t in &target.windows {
        let h = HWND(t.hwnd as *mut _);
        if !unsafe { IsWindow(h).as_bool() } {
            continue;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
        }
        if pid != t.pid {
            continue;
        }
        let Some((image, ctime)) = query_pid_identity(pid) else {
            continue;
        };
        if image != t.image || ctime != t.creation_time {
            continue;
        }
        confirmed.push(t);
    }
    confirmed
}

pub fn count_live_end_task_targets(target: &EndTaskTarget) -> usize {
    collect_live_end_task_targets(target).len()
}

pub fn terminate_entry_processes(target: &EndTaskTarget) {
    let confirmed = collect_live_end_task_targets(target);
    if confirmed.is_empty() {
        return;
    }

    for t in confirmed {
        let h = HWND(t.hwnd as *mut _);
        unsafe {
            if !IsWindow(h).as_bool() {
                continue;
            }
            let mut cur_pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut cur_pid));
            if cur_pid != t.pid {
                continue;
            }
            if let Ok(proc_h) =
                OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, false, t.pid)
            {
                let mut buf = [0u16; 520];
                let mut len = buf.len() as u32;
                let img_ok = QueryFullProcessImageNameW(
                    proc_h,
                    PROCESS_NAME_WIN32,
                    windows::core::PWSTR(buf.as_mut_ptr()),
                    &mut len,
                )
                .is_ok();
                let mut ct = FILETIME::default();
                let mut et = FILETIME::default();
                let mut kt = FILETIME::default();
                let mut ut = FILETIME::default();
                let times_ok =
                    GetProcessTimes(proc_h, &mut ct, &mut et, &mut kt, &mut ut).is_ok();
                if img_ok && times_ok {
                    let cur_image =
                        String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
                    let cur_ctime = ((ct.dwHighDateTime as u64) << 32) | (ct.dwLowDateTime as u64);
                    if cur_image == t.image && cur_ctime == t.creation_time {
                        let _ = TerminateProcess(proc_h, 1);
                    }
                }
                let _ = windows::Win32::Foundation::CloseHandle(proc_h);
            }
        }
    }
}

pub fn focus_or_minimize_hwnd(hwnd: HWND, allow_minimize: bool) {
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        if IsIconic(hwnd).as_bool() {
            crate::native::force_activate_window(hwnd);
        } else if allow_minimize && GetForegroundWindow() == hwnd {
            let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_MINIMIZE);
        } else {
            crate::native::force_activate_window(hwnd);
        }
    }
}

pub fn close_hwnd(hwnd: isize) {
    unsafe {
        let h = HWND(hwnd as *mut _);
        if IsWindow(h).as_bool() {
            let mut res = 0usize;
            let sent = SendMessageTimeoutW(
                h,
                WM_SYSCOMMAND,
                WPARAM(SC_CLOSE as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                120,
                Some(&mut res),
            )
            .0 != 0;
            if !sent {
                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

pub fn is_hwnd_maximized(hwnd: isize) -> bool {
    unsafe {
        let h = HWND(hwnd as *mut _);
        IsWindow(h).as_bool() && windows::Win32::UI::WindowsAndMessaging::IsZoomed(h).as_bool()
    }
}

pub fn is_hwnd_minimized(hwnd: isize) -> bool {
    unsafe {
        let h = HWND(hwnd as *mut _);
        IsWindow(h).as_bool() && IsIconic(h).as_bool()
    }
}

pub fn minimize_hwnd(hwnd: isize) {
    unsafe {
        let h = HWND(hwnd as *mut _);
        if IsWindow(h).as_bool() {
            let _ = ShowWindow(h, windows::Win32::UI::WindowsAndMessaging::SW_MINIMIZE);
        }
    }
}

pub fn maximize_or_restore_hwnd(hwnd: isize) {
    unsafe {
        let h = HWND(hwnd as *mut _);
        if IsWindow(h).as_bool() {
            if IsIconic(h).as_bool()
                || windows::Win32::UI::WindowsAndMessaging::IsZoomed(h).as_bool()
            {
                let _ = ShowWindow(h, SW_RESTORE);
            } else {
                let _ = ShowWindow(h, windows::Win32::UI::WindowsAndMessaging::SW_MAXIMIZE);
            }
            crate::native::force_activate_window(h);
        }
    }
}

fn is_generic_or_noise_token(clean: &str) -> bool {
    if matches!(
        clean,
        "exe"
            | "app"
            | "com"
            | "net"
            | "org"
            | "tencent"
            | "windows"
            | "microsoft"
            | "system"
            | "system32"
            | "systemtoast"
            | "shell"
            | "program"
            | "files"
            | "users"
            | "appdata"
            | "local"
            | "roaming"
            | "programs"
            | "x86"
            | "x64"
            | "64"
            | "32"
            | "bin"
            | "core"
            | "helper"
            | "tray"
            | "service"
            | "host"
            | "client"
            | "desktop"
            | "update"
            | "updater"
            | "notify"
            | "notification"
    ) {
        return true;
    }
    if clean.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    let hex_guid_chunk = matches!(clean.len(), 4 | 8 | 12 | 16 | 32)
        && clean.bytes().all(|b| b.is_ascii_hexdigit())
        && clean.bytes().any(|b| b.is_ascii_digit());
    hex_guid_chunk
}

pub(crate) fn collect_app_match_tokens(raw_app_id: &str, app_name: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    fn push_tok(tokens: &mut Vec<String>, s: &str) {
        let clean = s
            .trim()
            .trim_end_matches(".exe")
            .to_ascii_lowercase();
        if clean.len() >= 2 && !is_generic_or_noise_token(&clean) && !tokens.contains(&clean) {
            tokens.push(clean);
        }
    }

    let norm = raw_app_id.replace('/', "\\");
    if let Some(stem) = Path::new(&norm).file_stem().and_then(|s| s.to_str()) {
        push_tok(&mut tokens, stem);
    }
    push_tok(&mut tokens, app_name);
    let tail = norm.rsplit(['\\', '!']).next().unwrap_or(&norm);
    let scan_src = if let Some((pkg_head, _)) = tail.split_once('_') {
        pkg_head
    } else {
        tail
    };
    for part in scan_src.split(|c: char| !c.is_ascii_alphanumeric()) {
        push_tok(&mut tokens, part);
    }

    // Known messenger / Chinese desktop app aliases
    let snapshot = tokens.clone();
    for t in snapshot {
        match t.as_str() {
            "qq" | "qqnt" | "tencentqq" | "tim" => {
                for a in ["qq", "qqnt", "tencentqq", "tim"] {
                    push_tok(&mut tokens, a);
                }
            }
            "weixin" | "wechat" | "微信" => {
                for a in ["weixin", "wechat", "微信"] {
                    push_tok(&mut tokens, a);
                }
            }
            "feishu" | "lark" | "飞书" => {
                for a in ["feishu", "lark", "飞书"] {
                    push_tok(&mut tokens, a);
                }
            }
            "dingtalk" | "钉钉" => {
                for a in ["dingtalk", "钉钉"] {
                    push_tok(&mut tokens, a);
                }
            }
            "ayugram" | "telegram" => {
                for a in ["ayugram", "telegram"] {
                    push_tok(&mut tokens, a);
                }
            }
            _ => {}
        }
    }
    tokens
}

pub fn pick_notification_tray_match<'a>(
    raw_app_id: &str,
    app_name: &str,
    tray_icons: &'a [crate::taskbar::tray::TrayIconEntry],
) -> Option<usize> {
    let tokens = collect_app_match_tokens(raw_app_id, app_name);
    if tokens.is_empty() {
        return None;
    }
    let mut best: Option<(i32, usize)> = None;
    for (idx, ic) in tray_icons.iter().enumerate() {
        let exe_stem = Path::new(&ic.exe_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&ic.exe_name)
            .to_ascii_lowercase();
        let tip_l = ic.tooltip.to_ascii_lowercase();
        let mut score = 0i32;
        for t in &tokens {
            if !exe_stem.is_empty() && exe_stem == *t {
                score = score.max(100);
            } else if exe_stem.len() >= 4
                && t.len() >= 4
                && (exe_stem.contains(t.as_str()) || t.contains(exe_stem.as_str()))
            {
                score = score.max(70);
            } else if !tip_l.is_empty()
                && (t.chars().count() >= 3 || (!t.is_ascii() && t.chars().count() >= 2))
                && tip_l.contains(t.as_str())
            {
                score = score.max(60);
            }
        }
        if score > 0 && best.map(|(bs, _)| score > bs).unwrap_or(true) {
            best = Some((score, idx));
        }
    }
    best.map(|(_, i)| i)
}

unsafe fn find_hidden_process_window(tokens: &[String]) -> Option<isize> {
    struct Ctx<'a> {
        tokens: &'a [String],
        found: isize,
    }
    let mut ctx = Ctx { tokens, found: 0 };
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx<'_>);
        let mut tbuf = [0u16; 128];
        if GetWindowTextW(hwnd, &mut tbuf) == 0 {
            return BOOL(1);
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }
        let exe_path = window_exe_path(hwnd);
        let stem = Path::new(&exe_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !stem.is_empty() && ctx.tokens.iter().any(|t| stem == *t) {
            ctx.found = hwnd.0 as isize;
            return BOOL(0);
        }
        BOOL(1)
    }
    let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx<'_> as isize));
    if ctx.found != 0 { Some(ctx.found) } else { None }
}

/// Notification activation priority:
fn strip_notification_boilerplate(s: &str) -> &str {
    let trimmed = s.trim();
    let lower = trimmed.to_ascii_lowercase();
    for prefix in [
        "agent finished:",
        "agent needs input:",
        "agent waiting:",
        "new message from ",
        "message from ",
        "新邮件来自 ",
        "新邮件来自",
        "来自 ",
    ] {
        if lower.starts_with(prefix) && trimmed.is_char_boundary(prefix.len()) {
            return trimmed[prefix.len()..].trim();
        }
    }
    trimmed
}

fn collect_window_match_keywords(text: &str, app_name_lower: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_kw = |kw: &str| {
        let k = kw.trim().to_ascii_lowercase();
        if k.is_empty() || k == app_name_lower {
            return;
        }
        if matches!(
            k.as_str(),
            "the" | "and" | "for" | "with" | "from" | "this" | "that" | "your" | "finished"
                | "completed" | "complete" | "agent" | "command" | "approval" | "notification"
                | "notifications" | "windows" | "alert" | "message" | "允许" | "是否" | "确认"
        ) {
            return;
        }
        if !out.contains(&k) {
            out.push(k);
        }
    };

    let mut ascii_buf = String::new();
    let mut cjk_buf = String::new();
    let flush_ascii = |buf: &mut String, push: &mut dyn FnMut(&str)| {
        if buf.len() >= 3 {
            push(buf);
        }
        buf.clear();
    };
    let flush_cjk = |buf: &mut String, push: &mut dyn FnMut(&str)| {
        let chars: Vec<char> = buf.chars().collect();
        if chars.len() >= 2 {
            if chars.len() <= 8 {
                push(buf);
            } else {
                for w in chars.windows(2).take(12) {
                    let s: String = w.iter().collect();
                    push(&s);
                }
            }
        }
        buf.clear();
    };

    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            if !cjk_buf.is_empty() {
                flush_cjk(&mut cjk_buf, &mut push_kw);
            }
            ascii_buf.push(ch.to_ascii_lowercase());
        } else if ('\u{4E00}'..='\u{9FFF}').contains(&ch) {
            if !ascii_buf.is_empty() {
                flush_ascii(&mut ascii_buf, &mut push_kw);
            }
            cjk_buf.push(ch);
        } else {
            if !ascii_buf.is_empty() {
                flush_ascii(&mut ascii_buf, &mut push_kw);
            }
            if !cjk_buf.is_empty() {
                flush_cjk(&mut cjk_buf, &mut push_kw);
            }
        }
    }
    if !ascii_buf.is_empty() {
        flush_ascii(&mut ascii_buf, &mut push_kw);
    }
    if !cjk_buf.is_empty() {
        flush_cjk(&mut cjk_buf, &mut push_kw);
    }
    out
}

pub fn score_window_title_for_notification(
    win_title: &str,
    app_name: &str,
    notif_title: &str,
    notif_body: &str,
    extra_hints: &[String],
) -> i32 {
    let wt_lower = win_title.trim().to_ascii_lowercase();
    if wt_lower.is_empty() {
        return 0;
    }
    let app_l = app_name.trim().to_ascii_lowercase();
    let title_cleaned = strip_notification_boilerplate(notif_title).to_ascii_lowercase();
    let body_first = notif_body
        .split(" · ")
        .next()
        .unwrap_or(notif_body)
        .lines()
        .next()
        .unwrap_or(notif_body);
    let body_cleaned = strip_notification_boilerplate(body_first).to_ascii_lowercase();

    let mut score = 0i32;
    if title_cleaned.chars().count() >= 2 && title_cleaned != app_l && wt_lower.contains(&title_cleaned) {
        score += 300;
    }
    if body_cleaned.chars().count() >= 3 && body_cleaned != app_l && wt_lower.contains(&body_cleaned) {
        score += 240;
    }
    for hint in extra_hints {
        let h_clean = strip_notification_boilerplate(hint).to_ascii_lowercase();
        if h_clean.chars().count() >= 2 && h_clean != app_l && wt_lower.contains(&h_clean) {
            score += 200;
            break;
        }
    }
    let mut combined = String::new();
    if title_cleaned != app_l {
        combined.push_str(&title_cleaned);
        combined.push(' ');
    }
    combined.push_str(&body_cleaned);
    for hint in extra_hints {
        combined.push(' ');
        combined.push_str(hint);
    }
    let kws = collect_window_match_keywords(&combined, &app_l);
    let mut kw_hits = 0i32;
    for kw in kws {
        if wt_lower.contains(&kw) {
            kw_hits += 1;
            if kw_hits >= 4 {
                break;
            }
        }
    }
    score + kw_hits * 60
}

/// 1) Existing visible window best matching notification title / body / workspace hints;
/// 2) Any visible window of the app (bring directly to front without toggling/menuing via tray);
/// 3) Live system tray icon click (when minimized to tray with no visible window);
/// 4) Hidden/minimized top-level window of the running process;
/// 5) Cold launch via AUMID / Start Menu only if not running.
pub fn activate_notification_app(
    raw_app_id: &str,
    app_name: &str,
    notif_title: &str,
    notif_body: &str,
    extra_hints: &[String],
    tray_icons: &[crate::taskbar::tray::TrayIconEntry],
    index: &crate::services::indexer::IndexStore,
) -> bool {
    let tokens = collect_app_match_tokens(raw_app_id, app_name);
    let norm_lower = raw_app_id.replace('/', "\\").to_ascii_lowercase();
    let live = enumerate_live_windows(&HashSet::new());

    let matches_win = |w: &LiveWindow| -> bool {
        let exe_l = w.exe_path.to_ascii_lowercase();
        let stem = Path::new(&exe_l)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let name_l = w.exe_name.to_ascii_lowercase();
        (!norm_lower.is_empty() && exe_l == norm_lower)
            || tokens.iter().any(|t| stem == *t || name_l.contains(t.as_str()))
    };

    // 1. Live window whose title best matches notification title/body/workspace hints
    if let Some((best_w, _)) = live
        .iter()
        .filter(|w| matches_win(w))
        .filter_map(|w| {
            let s = score_window_title_for_notification(
                &w.title,
                app_name,
                notif_title,
                notif_body,
                extra_hints,
            );
            (s > 0).then_some((w, s))
        })
        .max_by_key(|(_, s)| *s)
    {
        crate::native::force_activate_window(HWND(best_w.hwnd as *mut _));
        return true;
    }

    // 2. Any visible live window of that app
    if let Some(w) = live.iter().find(|w| matches_win(w)) {
        crate::native::force_activate_window(HWND(w.hwnd as *mut _));
        return true;
    }

    // 3. Live system tray icon click (when minimized to tray with no visible window)
    if let Some(ti) = pick_notification_tray_match(raw_app_id, app_name, tray_icons) {
        let ic = &tray_icons[ti];
        if ic.owner_hwnd != 0 && ic.callback_msg != 0 {
            unsafe {
                let mut pid = 0u32;
                GetWindowThreadProcessId(HWND(ic.owner_hwnd as *mut _), Some(&mut pid));
                if pid != 0 {
                    let _ = AllowSetForegroundWindow(pid);
                }
            }
            let pt = windows::Win32::Foundation::POINT { x: 0, y: 0 };
            crate::taskbar::tray::forward_tray_mouse(ic, WM_LBUTTONUP, pt);
            return true;
        }
    }

    // 4. Hidden/minimized-to-background top-level window of the running process
    if let Some(hidden_hwnd) = unsafe { find_hidden_process_window(&tokens) } {
        unsafe {
            let _ = ShowWindow(HWND(hidden_hwnd as *mut _), SW_RESTORE);
        }
        crate::native::force_activate_window(HWND(hidden_hwnd as *mut _));
        return true;
    }

    // 5. Launch only when app isn't running anywhere
    activate_or_launch_app_by_id(raw_app_id, app_name, index)
}

pub fn activate_or_launch_app_by_id(
    raw_app_id: &str,
    app_name: &str,
    index: &crate::services::indexer::IndexStore,
) -> bool {
    let norm_id = raw_app_id.replace('/', "\\");
    let norm_lower = norm_id.to_ascii_lowercase();
    let app_lower = app_name.trim().to_ascii_lowercase();
    let stem_lower = Path::new(&norm_id)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    // 1. Focus an already-running window belonging to the app first
    let live = enumerate_live_windows(&HashSet::new());
    for w in &live {
        let exe_l = w.exe_path.to_ascii_lowercase();
        let name_l = w.exe_name.to_ascii_lowercase();
        let title_l = w.title.to_ascii_lowercase();
        let matched = (!norm_lower.is_empty() && exe_l == norm_lower)
            || (!stem_lower.is_empty() && name_l.contains(&stem_lower))
            || (!app_lower.is_empty() && (name_l.contains(&app_lower) || title_l.contains(&app_lower)));
        if matched {
            crate::native::force_activate_window(HWND(w.hwnd as *mut _));
            return true;
        }
    }

    // 2. Launch normalized desktop path if present
    if !norm_id.is_empty() && (norm_id.contains('\\') || norm_id.contains(':')) && Path::new(&norm_id).exists() {
        shell_open(&norm_id, None);
        return true;
    }

    // 3. Activate Packaged/Desktop AUMID via Windows IApplicationActivationManager
    if !raw_app_id.is_empty() {
        unsafe {
            if let Ok(mgr) = CoCreateInstance::<_, IApplicationActivationManager>(
                &ApplicationActivationManager,
                None,
                CLSCTX_LOCAL_SERVER,
            ) {
                let aumid_w = to_wide(raw_app_id);
                if mgr.ActivateApplication(PCWSTR(aumid_w.as_ptr()), PCWSTR::null(), AO_NONE).is_ok() {
                    return true;
                }
            }
        }
    }

    // 4. Match indexed Start Menu shortcut
    if !app_lower.is_empty() {
        if let Some(app) = index
            .apps
            .iter()
            .find(|a| a.name.to_ascii_lowercase() == app_lower)
            .or_else(|| index.apps.iter().find(|a| a.name.to_ascii_lowercase().contains(&app_lower)))
        {
            shell_open(&app.path.to_string_lossy(), None);
            return true;
        }
    }

    // 5. Final fallback via shell:AppsFolder\<AUMID>
    if !raw_app_id.is_empty() && !raw_app_id.contains('\\') && !raw_app_id.contains('/') {
        let arg = format!("shell:AppsFolder\\{raw_app_id}");
        shell_open("explorer.exe", Some(&arg));
        return true;
    }
    false
}

const MAX_ICON_CACHE_ENTRIES: usize = 256;
const MAX_PATH_ICON_REVS: usize = 2048;
const MAX_KEY_ICON_REVS: usize = 1024;
const MAX_HWND_ICON_REVS: usize = 1024;
const MAX_FILE_SIG_ENTRIES: usize = 2048;
pub const WM_APP_ICON_CACHE_READY: u32 = WM_APP + 52;

type IconPixels = (u32, u32, Vec<u8>);

static GLOBAL_ICON_EPOCH: AtomicU64 = AtomicU64::new(0);
static NEXT_ICON_REV: AtomicU64 = AtomicU64::new(1);

fn path_icon_revs() -> &'static Mutex<HashMap<String, u64>> {
    static MAP: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn key_icon_revs() -> &'static Mutex<HashMap<String, u64>> {
    static MAP: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn hwnd_icon_revs() -> &'static Mutex<HashMap<isize, u64>> {
    static MAP: OnceLock<Mutex<HashMap<isize, u64>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn dynamic_icon_hwnds() -> &'static Mutex<HashSet<isize>> {
    static SET: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

fn file_sig_cache() -> &'static Mutex<HashMap<String, Option<(u64, u64)>>> {
    static MAP: OnceLock<Mutex<HashMap<String, Option<(u64, u64)>>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn pe_name_cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn window_props_cache() -> &'static Mutex<HashMap<(isize, u32, u64), WindowAppProps>> {
    static CACHE: OnceLock<Mutex<HashMap<(isize, u32, u64), WindowAppProps>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn hwnd_name_cache() -> &'static Mutex<HashMap<(isize, u32, u64, String), Option<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<(isize, u32, u64, String), Option<String>>>> =
        OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn normalize_icon_path_key(path: &str) -> String {
    let trimmed = path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return String::new();
    }
    let replaced = trimmed.replace('/', "\\");
    let bytes = replaced.as_bytes();
    let is_drive_root =
        bytes.len() == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    let norm = if is_drive_root {
        replaced.as_str()
    } else {
        replaced.trim_end_matches('\\')
    };
    norm.to_ascii_lowercase()
}

pub fn global_icon_epoch() -> u64 {
    GLOBAL_ICON_EPOCH.load(Ordering::Acquire)
}

pub fn invalidate_all_icon_caches() -> u64 {
    let next = GLOBAL_ICON_EPOCH.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    if let Ok(mut g) = pe_name_cache().lock() {
        g.clear();
    }
    if let Ok(mut g) = window_props_cache().lock() {
        g.clear();
    }
    if let Ok(mut g) = hwnd_name_cache().lock() {
        g.clear();
    }
    next
}

pub fn bump_path_icon_revision(path: &str) -> u64 {
    let norm = normalize_icon_path_key(path);
    if norm.is_empty() {
        return 0;
    }
    let rev = NEXT_ICON_REV.fetch_add(1, Ordering::AcqRel);
    let overflowed = if let Ok(mut g) = path_icon_revs().lock() {
        let ov = g.len() >= MAX_PATH_ICON_REVS && !g.contains_key(&norm);
        if ov {
            g.clear();
        }
        g.insert(norm.clone(), rev);
        ov
    } else {
        false
    };
    if overflowed {
        GLOBAL_ICON_EPOCH.fetch_add(1, Ordering::AcqRel);
    }
    if let Ok(mut g) = pe_name_cache().lock() {
        g.remove(&norm);
    }
    rev
}

pub fn bump_key_icon_revision(key: &str) -> u64 {
    let norm = key.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return 0;
    }
    let rev = NEXT_ICON_REV.fetch_add(1, Ordering::AcqRel);
    let overflowed = if let Ok(mut g) = key_icon_revs().lock() {
        let ov = g.len() >= MAX_KEY_ICON_REVS && !g.contains_key(&norm);
        if ov {
            g.clear();
        }
        g.insert(norm, rev);
        ov
    } else {
        false
    };
    if overflowed {
        GLOBAL_ICON_EPOCH.fetch_add(1, Ordering::AcqRel);
    }
    rev
}

pub fn bump_hwnd_icon_revision(hwnd: isize) -> u64 {
    if hwnd == 0 {
        return 0;
    }
    let rev = NEXT_ICON_REV.fetch_add(1, Ordering::AcqRel);
    let overflowed = if let Ok(mut g) = hwnd_icon_revs().lock() {
        let ov = g.len() >= MAX_HWND_ICON_REVS && !g.contains_key(&hwnd);
        if ov {
            g.clear();
        }
        g.insert(hwnd, rev);
        ov
    } else {
        false
    };
    if overflowed {
        GLOBAL_ICON_EPOCH.fetch_add(1, Ordering::AcqRel);
    }
    if let Ok(mut g) = window_props_cache().lock() {
        g.retain(|k, _| k.0 != hwnd);
    }
    if let Ok(mut g) = hwnd_name_cache().lock() {
        g.retain(|k, _| k.0 != hwnd);
    }
    rev
}

pub fn mark_hwnd_dynamic_icon(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    if let Ok(mut g) = dynamic_icon_hwnds().lock() {
        if g.len() >= MAX_HWND_ICON_REVS && !g.contains(&hwnd) {
            g.clear();
        }
        g.insert(hwnd);
    }
}

pub fn has_hwnd_dynamic_icon(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    dynamic_icon_hwnds()
        .lock()
        .map(|g| g.contains(&hwnd))
        .unwrap_or(false)
}

pub fn prune_hwnd_icon_state(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    if let Ok(mut g) = dynamic_icon_hwnds().lock() {
        g.remove(&hwnd);
    }
    if let Ok(mut g) = hwnd_icon_revs().lock() {
        g.remove(&hwnd);
    }
    if let Ok(mut g) = window_props_cache().lock() {
        g.retain(|k, _| k.0 != hwnd);
    }
    if let Ok(mut g) = hwnd_name_cache().lock() {
        g.retain(|k, _| k.0 != hwnd);
    }
}

pub fn path_icon_revision(path: &str) -> u64 {
    let norm = normalize_icon_path_key(path);
    if norm.is_empty() {
        return 0;
    }
    path_icon_revs()
        .lock()
        .ok()
        .and_then(|g| g.get(&norm).copied())
        .unwrap_or(0)
}

fn key_icon_revision(key: &str) -> u64 {
    let norm = key.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return 0;
    }
    key_icon_revs()
        .lock()
        .ok()
        .and_then(|g| g.get(&norm).copied())
        .unwrap_or(0)
}

fn hwnd_icon_revision(hwnd: isize) -> u64 {
    if hwnd == 0 {
        return 0;
    }
    hwnd_icon_revs()
        .lock()
        .ok()
        .and_then(|g| g.get(&hwnd).copied())
        .unwrap_or(0)
}

fn mix_revisions(parts: &[u64]) -> u64 {
    if parts.iter().all(|&p| p == 0) {
        return 0;
    }
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for (idx, &p) in parts.iter().enumerate() {
        h ^= p.rotate_left(((idx * 17) % 64) as u32);
        h = h.wrapping_mul(0x0100_0000_01b3);
        h ^= (idx as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

fn current_icon_revision(key: &str, source_path: &str, hwnd: isize) -> u64 {
    mix_revisions(&[
        path_icon_revision(source_path),
        key_icon_revision(key),
        hwnd_icon_revision(hwnd),
    ])
}

fn current_resource_icon_revision(
    key: &str,
    icon_path: &str,
    fallback_path: &str,
    hwnd: isize,
) -> u64 {
    mix_revisions(&[
        key_icon_revision(key),
        path_icon_revision(icon_path),
        path_icon_revision(fallback_path),
        hwnd_icon_revision(hwnd),
    ])
}

fn read_local_file_signature(path: &str) -> Option<(u64, u64)> {
    let cleaned = path.trim().trim_matches('"');
    if cleaned.is_empty()
        || cleaned.starts_with("appsfolder:")
        || jumplist::is_remote_path(cleaned)
    {
        return None;
    }
    let meta = std::fs::metadata(cleaned).ok()?;
    Some((meta.len(), meta.last_write_time()))
}

fn seed_file_signature_if_missing(path: &str) {
    let cleaned = path.trim().trim_matches('"');
    if cleaned.is_empty()
        || cleaned.starts_with("appsfolder:")
        || jumplist::is_remote_path(cleaned)
    {
        return;
    }
    let norm = normalize_icon_path_key(cleaned);
    if norm.is_empty() {
        return;
    }
    let already_present = file_sig_cache()
        .lock()
        .map(|g| g.contains_key(&norm))
        .unwrap_or(true);
    if already_present {
        return;
    }
    let sig = read_local_file_signature(cleaned);
    if let Ok(mut g) = file_sig_cache().lock() {
        if g.len() >= MAX_FILE_SIG_ENTRIES && !g.contains_key(&norm) {
            g.clear();
        }
        g.entry(norm).or_insert(sig);
    }
}

pub fn probe_and_invalidate_if_file_changed(path: &str) -> bool {
    let cleaned = path.trim().trim_matches('"');
    if cleaned.is_empty()
        || cleaned.starts_with("appsfolder:")
        || jumplist::is_remote_path(cleaned)
    {
        return false;
    }
    let norm = normalize_icon_path_key(cleaned);
    if norm.is_empty() {
        return false;
    }
    let new_sig = read_local_file_signature(cleaned);
    let changed = if let Ok(mut g) = file_sig_cache().lock() {
        match g.get(&norm).copied() {
            None => {
                if g.len() >= MAX_FILE_SIG_ENTRIES {
                    g.clear();
                }
                g.insert(norm, new_sig);
                false
            }
            Some(prev) if prev == new_sig => false,
            Some(_) => {
                g.insert(norm, new_sig);
                true
            }
        }
    } else {
        false
    };
    if changed {
        bump_path_icon_revision(cleaned);
    }
    changed
}

pub fn query_window_icon_signature(hwnd: isize) -> (usize, usize) {
    let h = HWND(hwnd as *mut _);
    if hwnd == 0 || !unsafe { IsWindow(h).as_bool() } {
        return (0, 0);
    }
    unsafe {
        let mut wm_icon = 0usize;
        for icon_ty in [ICON_BIG, ICON_SMALL2] {
            let mut res = 0usize;
            if SendMessageTimeoutW(
                h,
                WM_GETICON,
                WPARAM(icon_ty as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                25,
                Some(&mut res),
            )
            .0 != 0
                && res != 0
            {
                wm_icon = res;
                break;
            }
        }
        let mut cls_icon = GetClassLongPtrW(h, GCLP_HICON) as usize;
        if cls_icon == 0 {
            cls_icon = GetClassLongPtrW(h, GCLP_HICONSM) as usize;
        }
        (wm_icon, cls_icon)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct IconKey(u64, u64);

impl IconKey {
    fn for_app(key: &str, source_path: &str, has_hwnd: bool) -> Self {
        Self::hash_parts(1, &[key, source_path], 0, has_hwnd, false)
    }

    fn for_resource(
        key: &str,
        icon_path: &str,
        icon_index: i32,
        fallback_path: &str,
        has_hwnd: bool,
        is_folder: bool,
    ) -> Self {
        Self::hash_parts(2, &[key, icon_path, fallback_path], icon_index, has_hwnd, is_folder)
    }

    fn hash_parts(tag: u8, strings: &[&str], index: i32, has_hwnd: bool, is_folder: bool) -> Self {
        let mut hash = Self(0xcbf2_9ce4_8422_2325, 0x6c62_272e_07bb_0142);
        hash.write(&[tag]);
        for part in strings {
            hash.write(&(part.len() as u64).to_le_bytes());
            hash.write(part.as_bytes());
        }
        hash.write(&index.to_le_bytes());
        hash.write(&[u8::from(has_hwnd), u8::from(is_folder)]);
        Self(hash.0 ^ (hash.0 >> 32), hash.1 ^ (hash.1 >> 32))
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            self.1 = (self.1 ^ u64::from(byte)).wrapping_mul(0x9e37_79b1_85eb_ca87);
        }
    }
}

#[derive(Clone)]
struct CachedIconEntry {
    bitmap: Option<ID2D1Bitmap>,
    global_epoch: u64,
    source_rev: u64,
}

enum IconWorkerCommand {
    Extract(IconWorkerRequest),
    ProbePaths(Vec<(String, Option<String>)>),
}

struct IconWorkerRequest {
    generation: u64,
    key: IconKey,
    source_path: String,
    hwnd: isize,
    global_epoch: u64,
    source_rev: u64,
}

enum IconWorkerResult {
    Extracted {
        generation: u64,
        key: IconKey,
        global_epoch: u64,
        source_rev: u64,
        pixels: Option<IconPixels>,
    },
    ProbeInvalidated,
}

struct IconWorker {
    req_tx: mpsc::SyncSender<IconWorkerCommand>,
    res_rx: mpsc::Receiver<IconWorkerResult>,
}

impl IconWorker {
    fn spawn(wake_pending: Arc<AtomicBool>, notify_target: Arc<(AtomicIsize, AtomicU32)>) -> Option<Self> {
        // Both queues stay bounded even if the device changes before the UI drains results.
        let (req_tx, req_rx) = mpsc::sync_channel::<IconWorkerCommand>(MAX_ICON_CACHE_ENTRIES);
        let (res_tx, res_rx) = mpsc::sync_channel(MAX_ICON_CACHE_ENTRIES);
        std::thread::Builder::new()
            .name("taskbar-icon-loader".into())
            .spawn(move || {
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                while let Ok(cmd) = req_rx.recv() {
                    match cmd {
                        IconWorkerCommand::Extract(req) => {
                            let pixels = if com {
                                extract_d2d_icon_pixels(&req.source_path, req.hwnd)
                            } else {
                                unsafe { extract_hwnd_window_icon_pixels(req.hwnd) }
                            };
                            if res_tx
                                .send(IconWorkerResult::Extracted {
                                    generation: req.generation,
                                    key: req.key,
                                    global_epoch: req.global_epoch,
                                    source_rev: req.source_rev,
                                    pixels,
                                })
                                .is_err()
                            {
                                break;
                            }
                            post_icon_cache_wake(&wake_pending, &notify_target);
                        }
                        IconWorkerCommand::ProbePaths(pairs) => {
                            let mut any_changed = false;
                            for (file, linked_lnk) in pairs {
                                if probe_and_invalidate_if_file_changed(&file) {
                                    if let Some(lnk) = linked_lnk {
                                        bump_path_icon_revision(&lnk);
                                    }
                                    any_changed = true;
                                }
                            }
                            if any_changed {
                                if res_tx.send(IconWorkerResult::ProbeInvalidated).is_err() {
                                    break;
                                }
                                post_icon_cache_wake(&wake_pending, &notify_target);
                            }
                        }
                    }
                }
                if com {
                    unsafe { CoUninitialize() };
                }
            })
            .ok()?;
        Some(Self { req_tx, res_rx })
    }
}

fn post_icon_cache_wake(wake_pending: &AtomicBool, notify_target: &(AtomicIsize, AtomicU32)) {
    let hwnd = notify_target.0.load(Ordering::Acquire);
    let msg = notify_target.1.load(Ordering::Acquire);
    if hwnd != 0 && msg != 0 && !wake_pending.swap(true, Ordering::AcqRel) {
        if unsafe { PostMessageW(HWND(hwnd as *mut _), msg, WPARAM(0), LPARAM(0)) }.is_err() {
            wake_pending.store(false, Ordering::Release);
        }
    }
}

pub struct IconCache {
    bitmaps: HashMap<IconKey, CachedIconEntry>,
    order: VecDeque<IconKey>,
    in_flight: HashSet<IconKey>,
    device_generation: u64,
    worker_gen: u64,
    worker: Option<IconWorker>,
    wake_pending: Arc<AtomicBool>,
    notify_target: Arc<(AtomicIsize, AtomicU32)>,
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new()
    }
}

impl IconCache {
    pub fn new() -> Self {
        Self {
            bitmaps: HashMap::new(),
            order: VecDeque::new(),
            in_flight: HashSet::new(),
            device_generation: 0,
            worker_gen: 0,
            worker: None,
            wake_pending: Arc::new(AtomicBool::new(false)),
            notify_target: Arc::new((AtomicIsize::new(0), AtomicU32::new(0))),
        }
    }

    pub fn new_async(notify_hwnd: HWND, notify_msg: u32) -> Self {
        let mut cache = Self::new();
        cache.set_notify_target(notify_hwnd, notify_msg);
        cache
    }

    pub fn set_notify_target(&mut self, notify_hwnd: HWND, notify_msg: u32) {
        let hwnd = notify_hwnd.0 as isize;
        let old_msg = self.notify_target.1.swap(notify_msg, Ordering::AcqRel);
        let old_hwnd = self.notify_target.0.swap(hwnd, Ordering::AcqRel);
        if old_hwnd != hwnd || old_msg != notify_msg {
            self.wake_pending.store(false, Ordering::Release);
            if self.has_pending() {
                post_icon_cache_wake(&self.wake_pending, &self.notify_target);
            }
        }
    }

    pub fn device_generation(&self) -> u64 {
        self.device_generation
    }

    pub fn sync_device_generation(&mut self, device_generation: u64) -> bool {
        if self.device_generation == device_generation {
            return false;
        }
        self.clear();
        self.device_generation = device_generation;
        true
    }

    pub fn clear(&mut self) {
        self.bitmaps.clear();
        self.order.clear();
        self.in_flight.clear();
        self.worker_gen = self.worker_gen.wrapping_add(1);
        self.wake_pending.store(false, Ordering::Release);
    }

    pub fn has_pending(&self) -> bool {
        !self.in_flight.is_empty()
    }

    pub fn probe_paths(&mut self, pairs: Vec<(String, Option<String>)>) {
        if pairs.is_empty() {
            return;
        }
        if self.worker.is_none() {
            self.worker = IconWorker::spawn(Arc::clone(&self.wake_pending), Arc::clone(&self.notify_target));
        }
        if let Some(worker) = &self.worker {
            let _ = worker.req_tx.try_send(IconWorkerCommand::ProbePaths(pairs));
        }
    }

    pub fn get_cached(&self, key: &str, source_path: &str, hwnd: isize) -> Option<Option<ID2D1Bitmap>> {
        let entry = self.bitmaps.get(&IconKey::for_app(key, source_path, hwnd != 0))?;
        let cur_epoch = global_icon_epoch();
        let cur_rev = current_icon_revision(key, source_path, hwnd);
        (entry.global_epoch == cur_epoch && entry.source_rev == cur_rev)
            .then(|| entry.bitmap.clone())
    }

    pub fn get_or_enqueue(&mut self, key: &str, source_path: &str, hwnd: isize) -> Option<ID2D1Bitmap> {
        let cache_key = IconKey::for_app(key, source_path, hwnd != 0);
        let cur_epoch = global_icon_epoch();
        let cur_rev = current_icon_revision(key, source_path, hwnd);
        let stale_fallback = if let Some(cached) = self.bitmaps.get(&cache_key) {
            if cached.global_epoch == cur_epoch && cached.source_rev == cur_rev {
                return cached.bitmap.clone();
            }
            cached.bitmap.clone()
        } else {
            None
        };
        if source_path.is_empty() && hwnd == 0 {
            self.insert_bounded_versioned(cache_key, None, cur_epoch, cur_rev);
            return None;
        }
        if self.in_flight.len() >= MAX_ICON_CACHE_ENTRIES || !self.in_flight.insert(cache_key) {
            return stale_fallback;
        }

        if self.worker.is_none() {
            self.worker = IconWorker::spawn(Arc::clone(&self.wake_pending), Arc::clone(&self.notify_target));
        }
        let Some(worker) = &self.worker else {
            self.in_flight.remove(&cache_key);
            return stale_fallback;
        };
        match worker.req_tx.try_send(IconWorkerCommand::Extract(IconWorkerRequest {
            generation: self.worker_gen,
            key: cache_key,
            source_path: source_path.to_owned(),
            hwnd,
            global_epoch: cur_epoch,
            source_rev: cur_rev,
        })) {
            Ok(()) => {}
            Err(mpsc::TrySendError::Full(_)) => {
                self.in_flight.remove(&cache_key);
            }
            Err(mpsc::TrySendError::Disconnected(_)) => {
                self.worker = None;
                self.clear();
            }
        }
        stale_fallback
    }

    pub fn get_or_enqueue_for_generation(
        &mut self,
        device_generation: u64,
        key: &str,
        source_path: &str,
        hwnd: isize,
    ) -> Option<ID2D1Bitmap> {
        self.sync_device_generation(device_generation);
        self.get_or_enqueue(key, source_path, hwnd)
    }

    pub fn drain_ready(&mut self, dc: &ID2D1DeviceContext) -> bool {
        // Let results arriving during the drain schedule another wake.
        self.wake_pending.store(false, Ordering::Release);
        let mut changed = false;
        while let Some(Ok(result)) = self.worker.as_ref().map(|worker| worker.res_rx.try_recv()) {
            match result {
                IconWorkerResult::Extracted {
                    generation,
                    key,
                    global_epoch,
                    source_rev,
                    pixels,
                } => {
                    if generation != self.worker_gen || !self.in_flight.remove(&key) {
                        continue;
                    }
                    let bmp = pixels.and_then(|(w, h, px)| bgra_to_d2d_bitmap(dc, w, h, &px, None));
                    self.insert_bounded_versioned(key, bmp, global_epoch, source_rev);
                    changed = true;
                }
                IconWorkerResult::ProbeInvalidated => {
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn drain_ready_for_generation(&mut self, dc: &ID2D1DeviceContext, device_generation: u64) -> bool {
        self.sync_device_generation(device_generation);
        self.drain_ready(dc)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn insert_bounded(&mut self, cache_key: IconKey, bmp: Option<ID2D1Bitmap>) {
        self.insert_bounded_versioned(cache_key, bmp, global_icon_epoch(), 0);
    }

    fn insert_bounded_versioned(
        &mut self,
        cache_key: IconKey,
        bmp: Option<ID2D1Bitmap>,
        global_epoch: u64,
        source_rev: u64,
    ) {
        self.insert_bounded_with_cap(
            cache_key,
            CachedIconEntry {
                bitmap: bmp,
                global_epoch,
                source_rev,
            },
            MAX_ICON_CACHE_ENTRIES,
        );
    }

    fn insert_bounded_with_cap(
        &mut self,
        cache_key: IconKey,
        entry: CachedIconEntry,
        cap: usize,
    ) {
        let cap = cap.max(1);
        if let Some(slot) = self.bitmaps.get_mut(&cache_key) {
            *slot = entry;
            return;
        }
        while self.bitmaps.len() >= cap {
            let Some(oldest) = self.order.pop_front() else {
                self.bitmaps.clear();
                break;
            };
            self.bitmaps.remove(&oldest);
        }
        self.order.push_back(cache_key);
        self.bitmaps.insert(cache_key, entry);
    }

    pub fn get_or_extract(
        &mut self,
        dc: &ID2D1DeviceContext,
        key: &str,
        source_path: &str,
        hwnd: isize,
    ) -> Option<ID2D1Bitmap> {
        let cache_key = IconKey::for_app(key, source_path, hwnd != 0);
        let cur_epoch = global_icon_epoch();
        let cur_rev = current_icon_revision(key, source_path, hwnd);
        self.in_flight.remove(&cache_key);
        if let Some(cached) = self.bitmaps.get(&cache_key) {
            if cached.global_epoch == cur_epoch && cached.source_rev == cur_rev {
                return cached.bitmap.clone();
            }
        }
        let bmp = extract_d2d_icon(dc, source_path, hwnd);
        self.insert_bounded_versioned(cache_key, bmp.clone(), cur_epoch, cur_rev);
        bmp
    }

    pub fn get_or_extract_for_generation(
        &mut self,
        dc: &ID2D1DeviceContext,
        device_generation: u64,
        key: &str,
        source_path: &str,
        hwnd: isize,
    ) -> Option<ID2D1Bitmap> {
        self.sync_device_generation(device_generation);
        self.get_or_extract(dc, key, source_path, hwnd)
    }

    pub fn get_or_extract_resource(
        &mut self,
        dc: &ID2D1DeviceContext,
        key: &str,
        icon_path: &str,
        icon_index: i32,
        fallback_path: &str,
        fallback_hwnd: isize,
        is_folder: bool,
    ) -> Option<ID2D1Bitmap> {
        let cache_key = IconKey::for_resource(
            key, icon_path, icon_index, fallback_path, fallback_hwnd != 0, is_folder,
        );
        let cur_epoch = global_icon_epoch();
        let cur_rev = current_resource_icon_revision(key, icon_path, fallback_path, fallback_hwnd);
        if let Some(cached) = self.bitmaps.get(&cache_key) {
            if cached.global_epoch == cur_epoch && cached.source_rev == cur_rev {
                return cached.bitmap.clone();
            }
        }
        let mut bmp = if !icon_path.trim().is_empty() {
            extract_icon_at_index(dc, icon_path, icon_index)
        } else {
            None
        };
        if bmp.is_none() && !fallback_path.trim().is_empty() && !jumplist::is_remote_path(fallback_path) {
            bmp = extract_d2d_icon(dc, fallback_path, fallback_hwnd);
        }
        if bmp.is_none() && !fallback_path.trim().is_empty() {
            unsafe {
                let wide = to_wide(fallback_path);
                let mut sfi = SHFILEINFOW::default();
                let attrs = if is_folder {
                    FILE_ATTRIBUTE_DIRECTORY
                } else {
                    FILE_ATTRIBUTE_NORMAL
                };
                if SHGetFileInfoW(
                    PCWSTR(wide.as_ptr()),
                    attrs,
                    Some(&mut sfi),
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
                ) != 0
                    && !sfi.hIcon.0.is_null()
                {
                    bmp = extract_hicon_pixels(sfi.hIcon, true)
                        .and_then(|(w, h, px)| bgra_to_d2d_bitmap(dc, w, h, &px, None));
                }
            }
        }
        self.insert_bounded_versioned(cache_key, bmp.clone(), cur_epoch, cur_rev);
        bmp
    }
}

pub fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let name = &after[..end];
            if !name.is_empty() {
                if let Ok(val) = std::env::var(name) {
                    if !val.is_empty() {
                        out.push_str(&val);
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
            out.push('%');
            out.push_str(name);
            out.push('%');
            rest = &after[end + 1..];
        } else {
            out.push('%');
            rest = after;
            break;
        }
    }
    out.push_str(rest);
    out
}

pub fn extract_icon_at_index(
    dc: &ID2D1DeviceContext,
    raw_path: &str,
    icon_index: i32,
) -> Option<ID2D1Bitmap> {
    extract_icon_at_index_pixels(raw_path, icon_index)
        .and_then(|(w, h, px)| bgra_to_d2d_bitmap(dc, w, h, &px, None))
}

unsafe fn private_extract_icon_pixels(path: &str, icon_index: i32, size: i32) -> Option<IconPixels> {
    let cleaned = path.trim().trim_matches('"');
    if cleaned.is_empty() || jumplist::is_remote_path(cleaned) {
        return None;
    }
    let wide = to_wide(cleaned);
    if wide.len() > 260 {
        return None;
    }
    let mut buf = [0u16; 260];
    buf[..wide.len()].copy_from_slice(&wide);
    let mut icons = [HICON::default(); 1];
    let mut icon_id = 0u32;
    let count = PrivateExtractIconsW(
        &buf,
        icon_index,
        size,
        size,
        Some(&mut icons),
        Some(&mut icon_id),
        0,
    );
    if count == 0 || count == u32::MAX || icons[0].0.is_null() {
        return None;
    }
    extract_hicon_pixels_with_limit(icons[0], true, size)
}

fn should_prefer_direct_pe_icon(path_lower: &str) -> bool {
    (path_lower.ends_with(".exe") || path_lower.ends_with(".ico"))
        && !path_lower.contains("\\windowsapps\\")
        && !path_lower.ends_with("\\applicationframehost.exe")
}

unsafe fn resolve_lnk_icon_target(lnk: &Path) -> Option<(String, i32)> {
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
    let persist: IPersistFile = link.cast().ok()?;
    let wide = to_wide(&lnk.to_string_lossy());
    persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

    let mut icon_buf = [0u16; 520];
    let mut icon_idx = 0i32;
    if link.GetIconLocation(&mut icon_buf, &mut icon_idx).is_ok() {
        let len = icon_buf.iter().position(|&c| c == 0).unwrap_or(icon_buf.len());
        let raw = String::from_utf16_lossy(&icon_buf[..len]);
        let expanded = expand_env_vars(raw.trim().trim_matches('"')).replace('/', "\\");
        let expanded = expanded.trim().trim_matches('"');
        let lower = expanded.to_ascii_lowercase();
        if !expanded.is_empty()
            && !jumplist::is_remote_path(expanded)
            && !lower.contains("\\windowsapps\\")
            && Path::new(expanded).exists()
        {
            return Some((expanded.to_string(), icon_idx));
        }
    }

    let mut target_buf = [0u16; 520];
    let mut fd = Default::default();
    if link.GetPath(&mut target_buf, &mut fd, SLGP_RAWPATH.0 as u32).is_ok() {
        let len = target_buf.iter().position(|&c| c == 0).unwrap_or(target_buf.len());
        let raw = String::from_utf16_lossy(&target_buf[..len]);
        let expanded = expand_env_vars(raw.trim().trim_matches('"')).replace('/', "\\");
        let expanded = expanded.trim().trim_matches('"');
        let lower = expanded.to_ascii_lowercase();
        if !expanded.is_empty()
            && lower.ends_with(".exe")
            && !lower.ends_with("\\explorer.exe")
            && !lower.contains("\\windowsapps\\")
            && !jumplist::is_remote_path(expanded)
            && Path::new(expanded).exists()
        {
            return Some((expanded.to_string(), 0));
        }
    }
    None
}

pub(crate) fn extract_direct_file_icon_pixels(source: &str, size: i32) -> Option<IconPixels> {
    let cleaned = source.trim().trim_matches('"');
    if cleaned.is_empty() || jumplist::is_remote_path(cleaned) {
        return None;
    }
    let lower = cleaned.to_ascii_lowercase();
    if should_prefer_direct_pe_icon(&lower) {
        seed_file_signature_if_missing(cleaned);
        return unsafe { private_extract_icon_pixels(cleaned, 0, size) };
    }
    if lower.ends_with(".lnk") {
        seed_file_signature_if_missing(cleaned);
        if let Some((target, idx)) = unsafe { resolve_lnk_icon_target(Path::new(cleaned)) } {
            seed_file_signature_if_missing(&target);
            return unsafe { private_extract_icon_pixels(&target, idx, size) };
        }
    }
    None
}

fn extract_icon_at_index_pixels(raw_path: &str, icon_index: i32) -> Option<IconPixels> {
    let cleaned = raw_path.trim().trim_matches('"');
    let cleaned = cleaned.strip_prefix('@').unwrap_or(cleaned).trim();
    if cleaned.is_empty() {
        return None;
    }
    let expanded = expand_env_vars(cleaned).replace('/', "\\");
    let expanded = expanded.trim().trim_matches('"');
    if expanded.is_empty() || jumplist::is_remote_path(expanded) || !Path::new(expanded).exists() {
        return None;
    }
    seed_file_signature_if_missing(expanded);
    let lower = expanded.to_ascii_lowercase();
    if (lower.ends_with(".exe") || lower.ends_with(".dll") || lower.ends_with(".ico"))
        && !lower.contains("\\windowsapps\\")
    {
        if let Some(pixels) = unsafe { private_extract_icon_pixels(expanded, icon_index, 128) } {
            return Some(pixels);
        }
    }
    if icon_index == 0 {
        if let Some(pixels) = unsafe { shell_icon_pixels(expanded, false) } {
            return Some(pixels);
        }
    }
    unsafe {
        let wide = to_wide(expanded);
        let mut large = HICON::default();
        let mut small = HICON::default();
        let got = ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            icon_index,
            Some(&mut large),
            Some(&mut small),
            1,
        );
        let chosen = if !large.0.is_null() {
            large
        } else {
            small
        };
        let pixels = if got > 0 {
            extract_hicon_pixels_with_limit(chosen, false, 128)
        } else {
            None
        };
        if !large.0.is_null() {
            let _ = DestroyIcon(large);
        }
        if !small.0.is_null() && small != large {
            let _ = DestroyIcon(small);
        }
        pixels
    }
}

unsafe fn shell_icon_pixels(source: &str, apps_folder: bool) -> Option<IconPixels> {
    let hbmp = shell_icon_bitmap(source, apps_folder)?;
    let result = hbitmap_to_premul_bgra(hbmp);
    let _ = DeleteObject(hbmp);
    result
}

unsafe fn shell_icon_bitmap(source: &str, apps_folder: bool) -> Option<HBITMAP> {
    if source.is_empty() { return None; }
    let wide = to_wide(source);
    let factory: IShellItemImageFactory = if apps_folder {
        SHCreateItemInKnownFolder(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, PCWSTR(wide.as_ptr()))
    } else {
        SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
    }.ok()?;
    factory.GetImage(SIZE { cx: 128, cy: 128 }, SIIGBF_ICONONLY).ok()
}

fn start_app_icon_source(path: &Path) -> Option<(String, bool)> {
    let source = path.to_string_lossy();
    if let Some(id) = source.strip_prefix("appsfolder:") {
        return Some((id.to_owned(), true));
    }
    let normalized = source.replace('/', "\\");
    if normalized.is_empty() || jumplist::is_remote_path(&normalized) {
        return None;
    }
    Some((normalized, false))
}

pub(crate) fn extract_start_app_icon_pixels(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let (source, apps_folder) = start_app_icon_source(path)?;
    let source = source.as_str();
    unsafe {
        if !apps_folder
            && Path::new(source)
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("batten.exe"))
        {
            let icon = create_batten_app_hicon(128);
            if !icon.0.is_null() {
                let pixels = extract_hicon_premul_bgra(icon);
                let _ = DestroyIcon(icon);
                if pixels.is_some() {
                    return pixels;
                }
            }
        }
        if let Some(pixels) = shell_icon_pixels(source, apps_folder) {
            return Some(pixels);
        }
        if apps_folder {
            return None;
        }
        let wide = to_wide(source);
        let mut info = SHFILEINFOW::default();
        if SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            Default::default(),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        ) == 0
            || info.hIcon.0.is_null()
        {
            return None;
        }
        let pixels = extract_hicon_premul_bgra(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        pixels
    }
}

unsafe fn extract_hicon_pixels(hicon: HICON, destroy_after: bool) -> Option<IconPixels> {
    extract_hicon_pixels_with_limit(hicon, destroy_after, 64)
}

unsafe fn extract_hicon_pixels_with_limit(
    hicon: HICON,
    destroy_after: bool,
    limit: i32,
) -> Option<IconPixels> {
    if hicon.0.is_null() {
        return None;
    }
    let pixels = extract_hicon_premul_bgra_with_limit(hicon, limit).or_else(|| {
        let mut info = ICONINFO::default();
        GetIconInfo(hicon, &mut info).ok()?;
        let bitmap = if info.hbmColor.0.is_null() { info.hbmMask } else { info.hbmColor };
        let pixels = hbitmap_to_premul_bgra(bitmap);
        if !info.hbmColor.0.is_null() {
            let _ = DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.0.is_null() {
            let _ = DeleteObject(info.hbmMask);
        }
        pixels
    });
    if destroy_after {
        let _ = DestroyIcon(hicon);
    }
    pixels
}

unsafe fn extract_hwnd_window_icon_pixels(hwnd: isize) -> Option<IconPixels> {
    let h = HWND(hwnd as *mut _);
    if hwnd == 0 || !IsWindow(h).as_bool() {
        return None;
    }
    for icon_ty in [ICON_BIG, ICON_SMALL2] {
        let mut res = 0usize;
        if SendMessageTimeoutW(
            h,
            WM_GETICON,
            WPARAM(icon_ty as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            60,
            Some(&mut res),
        )
        .0 != 0
            && res != 0
        {
            if let Some(pixels) = extract_hicon_pixels_with_limit(HICON(res as *mut _), false, 128) {
                return Some(pixels);
            }
        }
    }
    for class_icon in [GCLP_HICON, GCLP_HICONSM] {
        let icon = HICON(GetClassLongPtrW(h, class_icon) as *mut _);
        if let Some(pixels) = extract_hicon_pixels_with_limit(icon, false, 128) {
            return Some(pixels);
        }
    }
    None
}

unsafe fn extract_icon_resource_pixels(res_spec: &str) -> Option<IconPixels> {
    let trimmed = res_spec.trim();
    let trimmed = trimmed.strip_prefix('@').unwrap_or(trimmed).trim();
    if trimmed.is_empty() {
        return None;
    }
    let (raw_file, idx) = match trimmed.rsplit_once(',') {
        Some((p, n)) => {
            if let Ok(parsed_idx) = n.trim().parse::<i32>() {
                (p.trim().trim_matches('"'), parsed_idx)
            } else {
                (trimmed.trim_matches('"'), 0)
            }
        }
        None => (trimmed.trim_matches('"'), 0),
    };
    extract_icon_at_index_pixels(raw_file, idx)
}

pub fn extract_d2d_icon(dc: &ID2D1DeviceContext, source_path: &str, hwnd: isize) -> Option<ID2D1Bitmap> {
    if !source_path.starts_with("appsfolder:") && (is_batten_icon_source(source_path) || is_own_icon_window(hwnd)) {
        if let Some(bitmap) = crate::render::create_batten_app_bitmap(dc) {
            return Some(bitmap);
        }
    }
    extract_d2d_icon_pixels(source_path, hwnd)
        .and_then(|(w, h, px)| bgra_to_d2d_bitmap(dc, w, h, &px, None))
}

pub fn extract_d2d_icon_adapted(
    dc: &ID2D1DeviceContext,
    source_path: &str,
    hwnd: isize,
    dark: bool,
) -> Option<ID2D1Bitmap> {
    if !source_path.starts_with("appsfolder:") && (is_batten_icon_source(source_path) || is_own_icon_window(hwnd)) {
        if let Some(bitmap) = crate::render::create_batten_app_bitmap(dc) {
            return Some(bitmap);
        }
    }
    extract_d2d_icon_pixels(source_path, hwnd)
        .and_then(|(w, h, px)| bgra_to_d2d_bitmap(dc, w, h, &px, Some(dark)))
}

fn is_batten_icon_source(source_path: &str) -> bool {
    Path::new(source_path)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("batten.exe"))
}

fn is_own_icon_window(hwnd: isize) -> bool {
    hwnd != 0 && unsafe {
        let mut wpid = 0u32;
        GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut wpid));
        wpid != 0 && wpid == GetCurrentProcessId()
    }
}

pub(crate) fn extract_d2d_icon_pixels(source_path: &str, hwnd: isize) -> Option<(u32, u32, Vec<u8>)> {
    let norm_path = if let Some(aumid) = source_path.strip_prefix("appsfolder:") {
        if let Some(pixels) = unsafe { shell_icon_pixels(aumid, true) } {
            return Some(pixels);
        }
        String::new()
    } else {
        source_path.replace('/', "\\")
    };
    if !norm_path.is_empty() && !jumplist::is_remote_path(&norm_path) {
        seed_file_signature_if_missing(&norm_path);
    }
    let lower = norm_path.to_ascii_lowercase();
    let is_batten_exe = is_batten_icon_source(&norm_path);
    let is_self_hwnd = is_own_icon_window(hwnd);
    if is_self_hwnd || is_batten_exe {
        if let Some(pixels) = unsafe { extract_hicon_pixels(create_batten_app_hicon(128), true) } {
            return Some(pixels);
        }
    }
    let is_generic_host = lower.ends_with("vscodium.exe")
        || lower.ends_with("electron.exe")
        || lower.ends_with("applicationframehost.exe")
        || lower.ends_with("javaw.exe")
        || lower.ends_with("java.exe")
        || lower.ends_with("pythonw.exe")
        || lower.ends_with("msedgewebview2.exe")
        || is_batten_exe;

    if hwnd != 0 {
        let props = unsafe { read_window_prop_strings_for_hwnd(hwnd) };
        if let Some(ref spec) = props.relaunch_icon {
            if let Some(pixels) = unsafe { extract_icon_resource_pixels(spec) } {
                return Some(pixels);
            }
        }
        if lower.ends_with("applicationframehost.exe") {
            if let Some(ref aumid) = props.aumid {
                if let Some(pixels) = unsafe { shell_icon_pixels(aumid, true) } {
                    return Some(pixels);
                }
            }
        }
        if has_hwnd_dynamic_icon(hwnd) {
            if let Some(pixels) = unsafe { extract_hwnd_window_icon_pixels(hwnd) } {
                return Some(pixels);
            }
        }
        if props.aumid.as_deref().is_some_and(|a| !a.is_empty()) {
            if let Some(pixels) = unsafe { extract_hwnd_window_icon_pixels(hwnd) } {
                return Some(pixels);
            }
        }
    }

    // Windhawk UI runs inside VSCodium.exe; resolve crisp sibling windhawk.exe icon when present
    if lower.contains("\\windhawk\\ui\\vscodium.exe") {
        if let Some(wh_exe) = Path::new(&norm_path)
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("windhawk.exe"))
        {
            if wh_exe.exists() {
                let wh_str = wh_exe.to_string_lossy();
                if let Some(pixels) = unsafe { private_extract_icon_pixels(&wh_str, 0, 128) }
                    .or_else(|| unsafe { shell_icon_pixels(&wh_str, false) })
                {
                    return Some(pixels);
                }
            }
        }
    }

    if is_generic_host && hwnd != 0 && !is_self_hwnd {
        if let Some(pixels) = unsafe { extract_hwnd_window_icon_pixels(hwnd) } {
            return Some(pixels);
        }
    }

    if !norm_path.is_empty() {
        if let Some(pixels) = extract_direct_file_icon_pixels(&norm_path, 128) {
            return Some(pixels);
        }
        if should_prefer_direct_pe_icon(&lower) && hwnd != 0 && !is_self_hwnd {
            if let Some(pixels) = unsafe { extract_hwnd_window_icon_pixels(hwnd) } {
                return Some(pixels);
            }
        }
        if let Some(pixels) = unsafe { shell_icon_pixels(&norm_path, false) } {
            return Some(pixels);
        }
    }

    if hwnd != 0 && !is_self_hwnd {
        if let Some(pixels) = unsafe { extract_hwnd_window_icon_pixels(hwnd) } {
            return Some(pixels);
        }
    }

    if !norm_path.is_empty() {
        unsafe {
            let wide = to_wide(&norm_path);
            let mut sfi = SHFILEINFOW::default();
            if SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                Default::default(),
                Some(&mut sfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            ) != 0
                && !sfi.hIcon.0.is_null()
            {
                return extract_hicon_pixels(sfi.hIcon, true);
            }
        }
    }

    None
}

// ---------- High-Efficiency 120Hz Spring + Gaussian Wave Dock Magnification ----------

#[derive(Debug, Clone)]
pub struct IconSlotLayout {
    pub center_x: f32,
    pub center_y: f32,
    pub size: f32,
    pub hit_rect: RECT,
}

#[derive(Debug, Clone)]
pub struct DockAnimState {
    pub scales: Vec<f32>,
    springs: Vec<Spring>,
    x_offsets: Vec<Spring>,
    pub bounces: Vec<f32>,
    pub bounce_phase: Vec<f32>,
    hover_slot: Option<usize>,
    hover_dwell_sec: f32,
    hover_phase_sec: f32,
    hover_bounce_intensity: Vec<f32>,
    last_preset: DockAnimPreset,
    last_response: f32,
    last_bounce: f32,
}

pub fn eval_hover_bounce_wave(phase_sec: f32, intensity: f32, max_height: f32) -> (f32, f32) {
    if intensity <= 0.001 {
        return (0.0, 0.0);
    }
    const PERIOD_SEC: f32 = 1.2;
    let t = (phase_sec.rem_euclid(PERIOD_SEC)) / PERIOD_SEC;
    let wave = 0.5 * (1.0 - (t * std::f32::consts::TAU).cos());
    let raw = intensity.clamp(0.0, 1.0);
    let ease = raw * raw * (3.0 - 2.0 * raw);
    (max_height * wave * ease, 0.05 * wave * ease)
}

impl DockAnimState {
    pub fn new() -> Self {
        let (resp, bounce) = DockAnimPreset::MacOsWave.default_params();
        Self {
            scales: Vec::new(),
            springs: Vec::new(),
            x_offsets: Vec::new(),
            bounces: Vec::new(),
            bounce_phase: Vec::new(),
            hover_slot: None,
            hover_dwell_sec: 0.0,
            hover_phase_sec: 0.0,
            hover_bounce_intensity: Vec::new(),
            last_preset: DockAnimPreset::MacOsWave,
            last_response: resp,
            last_bounce: bounce,
        }
    }

    pub fn sync_len(&mut self, len: usize, preset: DockAnimPreset) {
        let (resp, bounce) = preset.default_params();
        self.sync_len_params(len, preset, resp, bounce);
    }

    pub fn sync_len_params(&mut self, len: usize, preset: DockAnimPreset, response: f32, bounce: f32) {
        let resp = response.max(0.06);
        let bnc = bounce.clamp(-0.5, 0.8);
        self.scales.resize(len, 1.0);
        if self.springs.len() < len {
            for _ in self.springs.len()..len {
                self.springs.push(Spring::new(1.0, resp, bnc));
            }
        } else if self.springs.len() > len {
            self.springs.truncate(len);
        }
        if self.x_offsets.len() < len {
            for _ in self.x_offsets.len()..len {
                self.x_offsets.push(Spring::new(0.0, 0.16, 0.10));
            }
        } else if self.x_offsets.len() > len {
            self.x_offsets.truncate(len);
        }
        if preset != self.last_preset
            || (resp - self.last_response).abs() > 1e-4
            || (bnc - self.last_bounce).abs() > 1e-4
        {
            self.last_preset = preset;
            self.last_response = resp;
            self.last_bounce = bnc;
            for (i, sp) in self.springs.iter_mut().enumerate() {
                sp.response = resp;
                sp.bounce = bnc;
                sp.target = self.scales[i];
            }
        }
        self.bounces.resize(len, 0.0);
        self.bounce_phase.resize(len, 0.0);
        self.hover_bounce_intensity.resize(len, 0.0);
    }

    pub fn offset_x(&self, idx: usize) -> f32 {
        self.x_offsets.get(idx).map(|s| s.value).unwrap_or(0.0)
    }

    pub fn nudge_x(&mut self, idx: usize, delta_x: f32) {
        if let Some(sp) = self.x_offsets.get_mut(idx) {
            sp.value += delta_x;
            sp.target = 0.0;
        }
    }

    pub fn swap_slots(&mut self, a: usize, b: usize) {
        if a < self.scales.len() && b < self.scales.len() {
            self.scales.swap(a, b);
            self.springs.swap(a, b);
            self.x_offsets.swap(a, b);
            self.bounces.swap(a, b);
            self.bounce_phase.swap(a, b);
            self.hover_bounce_intensity.swap(a, b);
        }
    }

    pub fn step_hover_bounce(
        &mut self,
        hovered_slot: Option<usize>,
        dt_sec: f32,
        enabled: bool,
        delay_ms: u32,
    ) -> bool {
        if hovered_slot != self.hover_slot {
            self.hover_slot = hovered_slot;
            self.hover_dwell_sec = 0.0;
            self.hover_phase_sec = 0.0;
        }
        let delay_sec = delay_ms as f32 / 1000.0;
        if enabled && hovered_slot.is_some() {
            self.hover_dwell_sec = (self.hover_dwell_sec + dt_sec).min(delay_sec + 10.0);
            if self.hover_dwell_sec >= delay_sec {
                self.hover_phase_sec += dt_sec;
            }
        } else {
            self.hover_dwell_sec = 0.0;
        }
        let fade_step = (dt_sec / 0.22).clamp(0.0, 1.0);
        let mut active = enabled && hovered_slot.is_some();
        for (i, inten) in self.hover_bounce_intensity.iter_mut().enumerate() {
            let target = if enabled && hovered_slot == Some(i) && self.hover_dwell_sec >= delay_sec {
                1.0
            } else {
                0.0
            };
            if (*inten - target).abs() <= fade_step {
                *inten = target;
            } else if *inten < target {
                *inten = (*inten + fade_step).min(1.0);
            } else {
                *inten = (*inten - fade_step).max(0.0);
            }
            if *inten > 0.002 {
                active = true;
            }
        }
        active
    }

    pub fn hover_bounce_transform(&self, idx: usize, max_height: f32) -> (f32, f32) {
        let intensity = self.hover_bounce_intensity.get(idx).copied().unwrap_or(0.0);
        eval_hover_bounce_wave(self.hover_phase_sec, intensity, max_height)
    }

    pub fn has_above_bar_motion(&self) -> bool {
        self.scales.iter().any(|&s| s > 1.01)
            || self.bounces.iter().any(|&b| b > 0.5)
            || self.bounce_phase.iter().any(|&p| p > 0.0)
            || self.hover_bounce_intensity.iter().any(|&v| v > 0.002)
    }

    pub fn is_settled(&self) -> bool {
        self.scales.iter().all(|&s| (s - 1.0).abs() < 0.001)
            && !self.has_moving_springs()
            && self.hover_slot.is_none()
    }

    pub fn has_moving_springs(&self) -> bool {
        self.springs
            .iter()
            .any(|s| s.velocity.abs() >= 0.005 || (s.value - s.target).abs() >= 0.0008)
            || self
                .x_offsets
                .iter()
                .any(|s| s.value.abs() >= 0.05 || s.velocity.abs() >= 0.2)
            || self.bounce_phase.iter().any(|&p| p > 0.0)
            || self.hover_bounce_intensity.iter().any(|&v| v > 0.002)
    }

    pub fn reset_to_rest(&mut self) {
        self.scales.fill(1.0);
        for sp in &mut self.springs {
            sp.snap(1.0);
        }
        for sp in &mut self.x_offsets {
            sp.snap(0.0);
        }
        self.bounces.fill(0.0);
        self.bounce_phase.fill(0.0);
        self.hover_slot = None;
        self.hover_dwell_sec = 0.0;
        self.hover_phase_sec = 0.0;
        self.hover_bounce_intensity.fill(0.0);
    }

    pub fn trigger_bounce(&mut self, idx: usize) {
        if idx < self.bounce_phase.len() {
            self.bounce_phase[idx] = 1.0;
        }
    }

    pub fn step(&mut self, targets: &[f32], dt_sec: f32, animated: bool, preset: DockAnimPreset) -> bool {
        let (resp, bounce) = preset.default_params();
        self.step_params(targets, dt_sec, animated, preset, resp, bounce)
    }

    pub fn step_params(
        &mut self,
        targets: &[f32],
        dt_sec: f32,
        animated: bool,
        preset: DockAnimPreset,
        response: f32,
        bounce: f32,
    ) -> bool {
        self.sync_len_params(targets.len(), preset, response, bounce);
        if !animated {
            for i in 0..targets.len() {
                self.scales[i] = targets[i];
                self.springs[i].snap(targets[i]);
                self.x_offsets[i].snap(0.0);
                self.bounces[i] = 0.0;
                self.bounce_phase[i] = 0.0;
            }
            return false;
        }

        let mut moving = false;
        for i in 0..targets.len() {
            self.springs[i].set_target(targets[i]);
            if self.springs[i].step(dt_sec) {
                moving = true;
            }
            self.scales[i] = self.springs[i].value.clamp(0.92, 2.45);

            self.x_offsets[i].set_target(0.0);
            if self.x_offsets[i].step(dt_sec) {
                moving = true;
            }
            if self.x_offsets[i].value.abs() < 0.05 && self.x_offsets[i].velocity.abs() < 0.2 {
                self.x_offsets[i].snap(0.0);
            }

            if self.bounce_phase[i] > 0.0 {
                self.bounce_phase[i] = (self.bounce_phase[i] - dt_sec * 1.8).max(0.0);
                let t = 1.0 - self.bounce_phase[i];
                self.bounces[i] = if t < 0.64 {
                    let u = t / 0.64;
                    (4.0 * u * (1.0 - u)).max(0.0) * 10.5
                } else {
                    let u = (t - 0.64) / 0.36;
                    let s = (std::f32::consts::PI * u).sin();
                    s * s * 2.6
                };
                moving = true;
            } else {
                self.bounces[i] = 0.0;
            }
        }
        moving
    }
}

pub fn solve_bounded_dock_x(
    widths: &[f32],
    gap: f32,
    anchor_x: f32,
    align_fraction: f32,
    min_x: f32,
    max_right: f32,
) -> f32 {
    if widths.is_empty() {
        return min_x;
    }
    let total_w: f32 = widths.iter().sum::<f32>() + gap * (widths.len().saturating_sub(1) as f32);
    let desired = anchor_x - total_w * align_fraction;
    let hi = (max_right - total_w).max(min_x);
    desired.clamp(min_x, hi)
}

fn fit_bounded_scales_and_gap(
    scales: &[f32],
    base_icon_size: f32,
    gap: f32,
    avail: f32,
) -> (Vec<f32>, f32) {
    let n = scales.len();
    if n == 0 {
        return (Vec::new(), gap);
    }
    let gap_count = n.saturating_sub(1) as f32;
    let base_icons_w = n as f32 * base_icon_size;
    let rest_total_gap = gap_count * gap;
    let raw_icons_w: f32 = scales.iter().map(|&s| base_icon_size * s.max(1.0)).sum();
    let raw_total_w = raw_icons_w + rest_total_gap;

    if raw_total_w <= avail + 0.01 || raw_icons_w <= base_icons_w + 0.01 {
        let eff = scales.iter().map(|&s| s.max(1.0)).collect();
        return (eff, gap);
    }

    // Absorb magnification expansion into elastic gap compression first so narrow/overflowed bars
    // preserve smooth hover zoom without clipping or colliding into adjacent controls.
    let min_gap = if gap_count > 0.0 {
        (gap * 0.25).min(2.5).min(gap)
    } else {
        gap
    };
    let min_total_gap = gap_count * min_gap;

    if raw_icons_w + min_total_gap <= avail + 0.01 {
        let eff_gap = if gap_count > 0.0 {
            ((avail - raw_icons_w) / gap_count).clamp(min_gap, gap)
        } else {
            gap
        };
        let eff = scales.iter().map(|&s| s.max(1.0)).collect();
        return (eff, eff_gap);
    }

    let eff_gap = min_gap;
    let k = if avail >= base_icons_w + min_total_gap - 0.01 {
        ((avail - min_total_gap - base_icons_w) / (raw_icons_w - base_icons_w)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let eff = scales
        .iter()
        .map(|&s| {
            let s = s.max(1.0);
            if s > 1.0 { 1.0 + (s - 1.0) * k } else { s }
        })
        .collect();
    (eff, eff_gap)
}

#[allow(clippy::too_many_arguments)]
pub fn compute_target_scales_for_layout(
    count: usize,
    base_icon_size: f32,
    gap: f32,
    min_x: f32,
    max_right: f32,
    anchor_x: f32,
    align_fraction: f32,
    cursor_x: Option<f32>,
    enabled: bool,
    max_scale: f32,
    radius: f32,
    preset: DockAnimPreset,
) -> Vec<f32> {
    if count == 0 {
        return Vec::new();
    }
    let pitch = (base_icon_size + gap).max(1.0);
    let rest_origin = solve_bounded_dock_x(
        &vec![base_icon_size; count],
        gap,
        anchor_x,
        align_fraction,
        min_x,
        max_right,
    );
    let Some(mx) = cursor_x.filter(|_| enabled && max_scale > 1.001) else {
        return vec![1.0; count];
    };

    // Map cursor position in visual magnified coordinates back onto rest-space coordinates
    // so left-aligned and edge-clamped magnification peaks directly under the pointer.
    let mut scales = compute_target_scales(
        count,
        pitch,
        rest_origin,
        Some(mx),
        true,
        max_scale,
        radius,
        preset,
    );
    let avail = (max_right - min_x).max(0.0);
    for _iter in 0..3 {
        let (eff_scales, eff_gap) = fit_bounded_scales_and_gap(&scales, base_icon_size, gap, avail);
        let widths: Vec<f32> = eff_scales.iter().map(|&s| base_icon_size * s).collect();
        let mut x = solve_bounded_dock_x(&widths, eff_gap, anchor_x, align_fraction, min_x, max_right);
        let mut cx_vis = Vec::with_capacity(count);
        for &w in &widths {
            cx_vis.push(x + w * 0.5);
            x += w + eff_gap;
        }
        let mx_eff = if count == 1 || mx <= cx_vis[0] {
            rest_origin + 0.5 * pitch + (mx - cx_vis[0])
        } else if mx >= cx_vis[count - 1] {
            rest_origin + ((count - 1) as f32 + 0.5) * pitch + (mx - cx_vis[count - 1])
        } else {
            let mut mapped = mx;
            for i in 0..count - 1 {
                if mx >= cx_vis[i] && mx <= cx_vis[i + 1] {
                    let span = (cx_vis[i + 1] - cx_vis[i]).max(1e-3);
                    let u = i as f32 + (mx - cx_vis[i]) / span;
                    mapped = rest_origin + (u + 0.5) * pitch;
                    break;
                }
            }
            mapped
        };
        let next = compute_target_scales(
            count,
            pitch,
            rest_origin,
            Some(mx_eff),
            true,
            max_scale,
            radius,
            preset,
        );
        for (dst, src) in scales.iter_mut().zip(next) {
            *dst = *dst * 0.35 + src * 0.65;
        }
    }
    scales
}

pub fn compute_target_scales(
    count: usize,
    base_pitch: f32,
    group_origin_x: f32,
    cursor_x: Option<f32>,
    enabled: bool,
    max_scale: f32,
    radius: f32,
    preset: DockAnimPreset,
) -> Vec<f32> {
    if count == 0 {
        return Vec::new();
    }
    let Some(mx) = cursor_x.filter(|_| enabled) else {
        return vec![1.0; count];
    };
    let sigma = (radius * 0.42).max(18.0);
    let mut scales = Vec::with_capacity(count);
    for i in 0..count {
        let cx = group_origin_x + (i as f32 + 0.5) * base_pitch;
        let dx = (mx - cx).abs();
        if dx < radius {
            let weight = match preset {
                DockAnimPreset::MacOsWave => {
                    // Gaussian bell wave with smooth C1 taper to 0 at boundary
                    let gauss = (-0.5 * (dx / sigma).powi(2)).exp();
                    let cos_env = 0.5 * (1.0 + (std::f32::consts::PI * dx / radius).cos());
                    (gauss * 0.72 + cos_env * 0.28).clamp(0.0, 1.0)
                }
                DockAnimPreset::SnappySpring => {
                    let u = 1.0 - dx / radius;
                    u * u * (3.0 - 2.0 * u)
                }
                DockAnimPreset::FluentSmooth => {
                    0.5 * (1.0 + (std::f32::consts::PI * dx / radius).cos())
                }
            };
            scales.push(1.0 + (max_scale - 1.0) * weight);
        } else {
            scales.push(1.0);
        }
    }
    scales
}

#[allow(clippy::too_many_arguments)]
pub fn compute_dock_slots_bounded(
    scales: &[f32],
    bounces: &[f32],
    base_icon_size: f32,
    gap: f32,
    anchor_x: f32,
    bar_top_y: f32,
    bar_height: f32,
    align_fraction: f32,
    expand_downward: bool,
    min_x: f32,
    max_right: f32,
) -> Vec<IconSlotLayout> {
    let n = scales.len();
    if n == 0 {
        return Vec::new();
    }
    let avail = (max_right - min_x).max(0.0);
    let (eff_scales, eff_gap) = fit_bounded_scales_and_gap(scales, base_icon_size, gap, avail);
    let widths: Vec<f32> = eff_scales.iter().map(|&s| base_icon_size * s).collect();

    let mut x = solve_bounded_dock_x(&widths, eff_gap, anchor_x, align_fraction, min_x, max_right);
    let base_center_y = bar_top_y + bar_height * 0.5;
    let base_bottom_y = base_center_y + base_icon_size * 0.5;
    let base_top_y = base_center_y - base_icon_size * 0.5;
    let bar_top_px = bar_top_y.round() as i32;
    let bar_bot_px = (bar_top_y + bar_height).round() as i32;

    let mut out = Vec::with_capacity(n);
    let mut prev_right = (x - eff_gap * 0.5).floor() as i32;
    for (i, &s) in eff_scales.iter().enumerate() {
        let w = widths[i];
        let cx = x + w * 0.5;
        let bounce = bounces.get(i).copied().unwrap_or(0.0);
        let lift = (s - 1.0) * base_icon_size * 0.18 + bounce;
        let cy = if expand_downward {
            base_top_y + w * 0.5 + lift
        } else {
            base_bottom_y - w * 0.5 - lift
        };

        let resting = s <= 1.01 && bounce <= 0.5;
        let top_raw = if expand_downward {
            bar_top_y as i32
        } else {
            (cy - w * 0.5 - 4.0) as i32
        };
        let bottom_raw = if expand_downward {
            (cy + w * 0.5 + 4.0) as i32
        } else {
            (bar_top_y + bar_height) as i32
        };
        let left = prev_right;
        let right = if i + 1 < n {
            ((x + w + eff_gap * 0.5).round() as i32).max(left + 1)
        } else {
            ((x + w + eff_gap * 0.5).ceil() as i32).max(left + 1)
        };
        prev_right = right;

        let hit_rect = RECT {
            left,
            top: if resting { bar_top_px } else { top_raw.min(bar_top_px) },
            right,
            bottom: if resting { bar_bot_px } else { bottom_raw.max(bar_bot_px) },
        };
        out.push(IconSlotLayout {
            center_x: cx,
            center_y: cy,
            size: w,
            hit_rect,
        });
        x += w + eff_gap;
    }
    out
}

pub fn compute_dock_slots(
    scales: &[f32],
    bounces: &[f32],
    base_icon_size: f32,
    gap: f32,
    anchor_x: f32,
    bar_top_y: f32,
    bar_height: f32,
    align_fraction: f32,
    expand_downward: bool,
) -> Vec<IconSlotLayout> {
    if scales.is_empty() {
        return Vec::new();
    }
    let widths: Vec<f32> = scales.iter().map(|&s| base_icon_size * s).collect();
    let total_w: f32 = widths.iter().sum::<f32>() + gap * (scales.len().saturating_sub(1) as f32);
    let mut x = anchor_x - total_w * align_fraction;

    let base_center_y = bar_top_y + bar_height * 0.5;
    let base_bottom_y = base_center_y + base_icon_size * 0.5;
    let base_top_y = base_center_y - base_icon_size * 0.5;

    let mut out = Vec::with_capacity(scales.len());
    for (i, &s) in scales.iter().enumerate() {
        let w = widths[i];
        let cx = x + w * 0.5;
        let bounce = bounces.get(i).copied().unwrap_or(0.0);
        let lift = (s - 1.0) * base_icon_size * 0.18 + bounce;

        let cy = if expand_downward {
            base_top_y + w * 0.5 + lift
        } else {
            base_bottom_y - w * 0.5 - lift
        };

        let resting = s <= 1.01 && bounce <= 0.5;
        let top_raw = if expand_downward {
            bar_top_y as i32
        } else {
            (cy - w * 0.5 - 4.0) as i32
        };
        let bottom_raw = if expand_downward {
            (cy + w * 0.5 + 4.0) as i32
        } else {
            (bar_top_y + bar_height) as i32
        };
        let bar_top_px = bar_top_y.round() as i32;
        let bar_bot_px = (bar_top_y + bar_height).round() as i32;
        let hit_rect = RECT {
            left: (cx - w * 0.5 - gap * 0.5).floor() as i32,
            top: if resting { bar_top_px } else { top_raw.min(bar_top_px) },
            right: (cx + w * 0.5 + gap * 0.5).ceil() as i32,
            bottom: if resting { bar_bot_px } else { bottom_raw.max(bar_bot_px) },
        };
        out.push(IconSlotLayout {
            center_x: cx,
            center_y: cy,
            size: w,
            hit_rect,
        });
        x += w + gap;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_app_icon_source_normalizes_file_paths_and_preserves_apps_folder_ids() {
        let (source, apps_folder) = start_app_icon_source(Path::new("C:/Apps/Batten.exe")).unwrap();
        assert_eq!(source, r"C:\Apps\Batten.exe");
        assert!(!apps_folder);

        let (source, apps_folder) = start_app_icon_source(Path::new("appsfolder:Example!App")).unwrap();
        assert_eq!(source, "Example!App");
        assert!(apps_folder);
    }

    #[test]
    fn start_app_icon_extraction_skips_unc_paths_before_shell_lookup() {
        for path in ["//server/share/App.lnk", r"\\server\share\Batten.exe"] {
            assert!(start_app_icon_source(Path::new(path)).is_none());
            assert!(extract_start_app_icon_pixels(Path::new(path)).is_none());
        }
    }

    #[test]
    fn explorer_namespace_pin_uses_live_windows_and_keeps_its_saved_position() {
        let explorer_pin = PinnedApp {
            id: "file explorer".into(),
            name: "File Explorer".into(),
            lnk_path: "File Explorer.lnk".into(),
            target_exe: String::new(),
            app_user_model_id: Some("Microsoft.Windows.Explorer".into()),
        };
        let other_pin = PinnedApp {
            id: "everything.exe".into(),
            name: "Everything".into(),
            lnk_path: "Everything.lnk".into(),
            target_exe: r"C:\Everything.exe".into(),
            app_user_model_id: None,
        };
        let window = LiveWindow {
            hwnd: 42,
            pid: 7,
            process_image: r"C:\Windows\explorer.exe".into(),
            process_creation_time: 1,
            title: "Downloads".into(),
            exe_path: r"C:\Windows\explorer.exe".into(),
            exe_name: "File Explorer".into(),
            app_user_model_id: None,
            monitor_handle: 1,
            is_active: true,
            is_flashing: false,
        };
        let pins = [other_pin, explorer_pin];
        let windows = [window];
        let mut running_order = vec!["explorer.exe".into()];
        sync_running_order(&pins, &windows, &mut running_order);
        assert!(running_order.is_empty());

        let saved_order = ["file explorer".into(), "everything.exe".into(), "explorer.exe".into()];
        let entries = build_taskbar_entries(
            &pins, &windows, 1, true, WindowScope::AllBars, &running_order, &saved_order,
        );
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].key, "file explorer");
        assert_eq!(entries[0].windows[0].hwnd, 42);
        assert!(entries[0].pinned.is_some() && entries[0].any_active);
        assert_eq!(entries[1].key, "everything.exe");
    }

    #[test]
    fn dock_magnification_overflows_up_on_bottom_and_down_on_top() {
        let scales = compute_target_scales(
            5,
            44.0,
            100.0,
            Some(210.0),
            true,
            1.65,
            130.0,
            DockAnimPreset::MacOsWave,
        );
        assert_eq!(scales.len(), 5);
        assert!((scales[2] - 1.65).abs() < 0.001);
        assert!((scales[1] - scales[3]).abs() < 0.001);

        let slots_bottom = compute_dock_slots(&scales, &[0.0; 5], 28.0, 14.0, 210.0, 44.0, 48.0, 0.5, false);
        assert!(slots_bottom[2].center_y - slots_bottom[2].size * 0.5 < 44.0);

        let slots_top = compute_dock_slots(&scales, &[0.0; 5], 28.0, 14.0, 210.0, 0.0, 48.0, 0.5, true);
        assert!(slots_top[2].center_y + slots_top[2].size * 0.5 > 48.0);
    }

    #[test]
    fn unpinned_running_order_stays_stable_on_zorder_change() {
        let w_a = LiveWindow {
            hwnd: 101,
            pid: 1001,
            process_image: "c:\\alpha.exe".into(),
            process_creation_time: 1001,
            title: "Alpha".into(),
            exe_path: "C:\\alpha.exe".into(),
            exe_name: "Alpha".into(),
            app_user_model_id: None,
            monitor_handle: 1,
            is_active: false,
            is_flashing: false,
        };
        let w_b = LiveWindow {
            hwnd: 102,
            pid: 1002,
            process_image: "c:\\beta.exe".into(),
            process_creation_time: 1002,
            title: "Beta".into(),
            exe_path: "C:\\beta.exe".into(),
            exe_name: "Beta".into(),
            app_user_model_id: None,
            monitor_handle: 1,
            is_active: true,
            is_flashing: false,
        };
        let mut order = Vec::new();
        sync_running_order(&[], &[w_a.clone(), w_b.clone()], &mut order);
        let e1 = build_taskbar_entries(&[], &[w_a.clone(), w_b.clone()], 1, true, WindowScope::AllBars, &order, &[]);
        assert_eq!(e1.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), vec!["alpha.exe", "beta.exe"]);

        // Simulate clicking Alpha -> EnumWindows returns [Alpha(active), Beta] or Z-order [Beta, Alpha]
        let mut w_a2 = w_a.clone();
        w_a2.is_active = true;
        let mut w_b2 = w_b.clone();
        w_b2.is_active = false;
        sync_running_order(&[], &[w_b2.clone(), w_a2.clone()], &mut order);
        let e2 = build_taskbar_entries(&[], &[w_b2, w_a2], 1, true, WindowScope::AllBars, &order, &[]);
        assert_eq!(
            e2.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(),
            vec!["alpha.exe", "beta.exe"],
            "clicking an app must NOT reorder unpinned taskbar icons!"
        );
    }

    #[test]
    fn dual_monitor_main_all_secondary_own_never_scrambles_order() {
        let mk = |hwnd: isize, exe: &str, mon: isize, active: bool| LiveWindow {
            hwnd,
            pid: 2000 + hwnd as u32,
            process_image: format!("c:\\{exe}.exe"),
            process_creation_time: 2000 + hwnd as u64,
            title: exe.into(),
            exe_path: format!("C:\\{exe}.exe"),
            exe_name: exe.into(),
            app_user_model_id: None,
            monitor_handle: mon,
            is_active: active,
            is_flashing: false,
        };
        let wins_1 = vec![
            mk(1, "zeta", 1, false),
            mk(2, "alpha", 1, true),
            mk(3, "beta", 1, false),
            mk(4, "gamma", 2, false),
        ];
        let mut order = Vec::new();
        sync_running_order(&[], &wins_1, &mut order);
        let m1_a = build_taskbar_entries(&[], &wins_1, 1, true, WindowScope::MainAllSecondaryOwn, &order, &[]);
        let m2_a = build_taskbar_entries(&[], &wins_1, 2, false, WindowScope::MainAllSecondaryOwn, &order, &[]);
        assert_eq!(m1_a.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), vec!["alpha.exe", "beta.exe", "gamma.exe", "zeta.exe"]);
        assert_eq!(m2_a.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), vec!["gamma.exe"]);

        // Now Z-order flips because user clicked zeta (on primary) then gamma (on secondary)
        let wins_2 = vec![
            mk(4, "gamma", 2, true),
            mk(1, "zeta", 1, false),
            mk(3, "beta", 1, false),
            mk(2, "alpha", 1, false),
        ];
        sync_running_order(&[], &wins_2, &mut order);
        let m1_b = build_taskbar_entries(&[], &wins_2, 1, true, WindowScope::MainAllSecondaryOwn, &order, &[]);
        assert_eq!(
            m1_b.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(),
            vec!["alpha.exe", "beta.exe", "gamma.exe", "zeta.exe"],
            "secondary monitor refresh must NEVER clear primary monitor's running_order!"
        );
    }

    #[test]
    fn unified_order_allows_dragging_pinned_past_running_to_far_right() {
        let p = PinnedApp {
            id: "pinned.exe".into(),
            name: "Pinned".into(),
            lnk_path: PathBuf::new(),
            target_exe: "C:\\pinned.exe".into(),
            app_user_model_id: None,
        };
        let r1 = LiveWindow {
            hwnd: 10,
            pid: 3010,
            process_image: "c:\\run1.exe".into(),
            process_creation_time: 3010,
            title: "Run1".into(),
            exe_path: "C:\\run1.exe".into(),
            exe_name: "Run1".into(),
            app_user_model_id: None,
            monitor_handle: 1,
            is_active: false,
            is_flashing: false,
        };
        let r2 = LiveWindow {
            hwnd: 11,
            pid: 3011,
            process_image: "c:\\run2.exe".into(),
            process_creation_time: 3011,
            title: "Run2".into(),
            exe_path: "C:\\run2.exe".into(),
            exe_name: "Run2".into(),
            app_user_model_id: None,
            monitor_handle: 1,
            is_active: true,
            is_flashing: false,
        };
        let unified = vec!["run1.exe".into(), "run2.exe".into(), "pinned.exe".into()];
        let out = build_taskbar_entries(&[p], &[r1, r2], 1, true, WindowScope::AllBars, &[], &unified);
        assert_eq!(
            out.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(),
            vec!["run1.exe", "run2.exe", "pinned.exe"]
        );
    }

    #[test]
    fn chrome_multi_profile_aumids_stay_separate_entries() {
        let mk = |hwnd: isize, aumid: &str, active: bool| LiveWindow {
            hwnd,
            pid: 4000 + hwnd as u32,
            process_image: "c:\\chrome.exe".into(),
            process_creation_time: 4000 + hwnd as u64,
            title: aumid.into(),
            exe_path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
            exe_name: "Google Chrome".into(),
            app_user_model_id: Some(aumid.into()),
            monitor_handle: 1,
            is_active: active,
            is_flashing: false,
        };
        let p1 = mk(21, "Chrome.UserData.Profile1", true);
        let p2 = mk(22, "Chrome.UserData.Profile2", false);
        let mut order = Vec::new();
        sync_running_order(&[], &[p1.clone(), p2.clone()], &mut order);
        let entries = build_taskbar_entries(&[], &[p1, p2], 1, true, WindowScope::AllBars, &order, &[]);
        assert_eq!(entries.len(), 2);
        assert_ne!(entries[0].key, entries[1].key);
    }

    #[test]
    fn chrome_pinned_profile_args_matches_running_window_aumid() {
        let base = "chrome.exe";
        let args = Some("--profile-directory=\"Profile 1\"");
        let pin_id = format!(
            "{base}::{}",
            canonical_browser_group_suffix(base, None, args).unwrap()
        );
        let pinned = vec![PinnedApp {
            id: pin_id.clone(),
            name: "Chrome P1".into(),
            lnk_path: PathBuf::from("C:\\dummy\\Chrome P1.lnk"),
            target_exe: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
            app_user_model_id: extract_profile_tag_from_args(args),
        }];
        let mk = |hwnd: isize, aumid: &str, active: bool| LiveWindow {
            hwnd,
            pid: 5000 + hwnd as u32,
            process_image: "c:\\chrome.exe".into(),
            process_creation_time: 5000 + hwnd as u64,
            title: aumid.into(),
            exe_path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
            exe_name: "Google Chrome".into(),
            app_user_model_id: Some(aumid.into()),
            monitor_handle: 1,
            is_active: active,
            is_flashing: false,
        };
        let w1 = mk(31, "Chrome.UserData.Profile1", true);
        let w2 = mk(32, "Chrome.UserData.Profile2", false);
        let mut order = Vec::new();
        sync_running_order(&pinned, &[w1.clone(), w2.clone()], &mut order);
        assert_eq!(order.len(), 1);
        let entries = build_taskbar_entries(&pinned, &[w1, w2], 1, true, WindowScope::AllBars, &order, &[]);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].key, pin_id);
        assert_eq!(entries[0].windows.len(), 1);
        assert_eq!(entries[0].windows[0].hwnd, 31);
        assert_eq!(entries[1].windows.len(), 1);
        assert_eq!(entries[1].windows[0].hwnd, 32);
    }

    #[test]
    fn bare_chrome_pin_does_not_claim_profile2_window() {
        let bare_pin = PinnedApp {
            id: "chrome.exe".into(),
            name: "Google Chrome".into(),
            lnk_path: PathBuf::from("C:\\dummy\\Google Chrome.lnk"),
            target_exe: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
            app_user_model_id: None,
        };
        let p2_win = LiveWindow {
            hwnd: 41,
            pid: 6041,
            process_image: "c:\\chrome.exe".into(),
            process_creation_time: 6041,
            title: "Chrome Profile 2".into(),
            exe_path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
            exe_name: "Google Chrome".into(),
            app_user_model_id: resolve_effective_browser_aumid(
                "chrome.exe",
                Some("Chrome".into()),
                Some(r#""C:\chrome.exe" --profile-directory="Profile 2""#),
                None,
            ),
            monitor_handle: 1,
            is_active: true,
            is_flashing: false,
        };
        let mut order = Vec::new();
        sync_running_order(&[bare_pin.clone()], &[p2_win.clone()], &mut order);
        assert_eq!(order, vec!["chrome.exe::profile::profile2".to_string()]);
        let entries =
            build_taskbar_entries(&[bare_pin], &[p2_win], 1, true, WindowScope::AllBars, &order, &[]);
        assert_eq!(entries.len(), 2);
        assert!(entries[0].windows.is_empty());
        assert_eq!(entries[1].key, "chrome.exe::profile::profile2");
        assert_eq!(entries[1].windows.len(), 1);
    }

    #[test]
    fn chrome_profile2_pin_does_not_claim_profile2_pwa_window() {
        let p2_args = Some(r#"--profile-directory="Profile 2""#);
        let p2_pin = PinnedApp {
            id: format!(
                "chrome.exe::{}",
                canonical_browser_group_suffix("chrome.exe", None, p2_args).unwrap()
            ),
            name: "Chrome P2".into(),
            lnk_path: PathBuf::from("C:\\dummy\\Chrome P2.lnk"),
            target_exe: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
            app_user_model_id: extract_profile_tag_from_args(p2_args),
        };
        let pwa_win = LiveWindow {
            hwnd: 42,
            pid: 6042,
            process_image: "c:\\chrome.exe".into(),
            process_creation_time: 6042,
            title: "Docs PWA".into(),
            exe_path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
            exe_name: "Google Chrome".into(),
            app_user_model_id: resolve_effective_browser_aumid(
                "chrome.exe",
                Some("Chrome._crx_abcdef.UserData.Profile2".into()),
                Some(r#""C:\chrome.exe" --profile-directory="Profile 2" --app-id=abcdef"#),
                None,
            ),
            monitor_handle: 1,
            is_active: true,
            is_flashing: false,
        };
        let mut order = Vec::new();
        sync_running_order(&[p2_pin.clone()], &[pwa_win.clone()], &mut order);
        assert_eq!(
            order,
            vec!["chrome.exe::aumid::chrome._crx_abcdef.userdata.profile2".to_string()]
        );
        let entries =
            build_taskbar_entries(&[p2_pin], &[pwa_win], 1, true, WindowScope::AllBars, &order, &[]);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].key, "chrome.exe::profile::profile2");
        assert!(entries[0].windows.is_empty());
        assert_eq!(
            entries[1].key,
            "chrome.exe::aumid::chrome._crx_abcdef.userdata.profile2"
        );
        assert_eq!(entries[1].windows.len(), 1);
    }

    #[test]
    fn chrome_untagged_window_matches_default_pin_without_merging_profile1() {
        let base = "chrome.exe";
        let pin_def_id = format!(
            "{base}::{}",
            canonical_browser_group_suffix(base, None, Some("--profile-directory=Default")).unwrap()
        );
        let pin_p1_id = format!(
            "{base}::{}",
            canonical_browser_group_suffix(base, None, Some("--profile-directory=\"Profile 1\"")).unwrap()
        );
        let pinned = vec![
            PinnedApp {
                id: pin_def_id.clone(),
                name: "Chrome Default".into(),
                lnk_path: PathBuf::from("C:\\dummy\\ChromeDef.lnk"),
                target_exe: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
                app_user_model_id: extract_profile_tag_from_args(Some("--profile-directory=Default")),
            },
            PinnedApp {
                id: pin_p1_id.clone(),
                name: "Chrome Profile 1".into(),
                lnk_path: PathBuf::from("C:\\dummy\\ChromeP1.lnk"),
                target_exe: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
                app_user_model_id: extract_profile_tag_from_args(Some("--profile-directory=\"Profile 1\"")),
            },
        ];
        let w_def = LiveWindow {
            hwnd: 41,
            pid: 6041,
            process_image: "c:\\chrome.exe".into(),
            process_creation_time: 6041,
            title: "Chrome".into(),
            exe_path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
            exe_name: "Google Chrome".into(),
            app_user_model_id: None,
            monitor_handle: 1,
            is_active: true,
            is_flashing: false,
        };
        let w_p1 = LiveWindow {
            hwnd: 42,
            pid: 6042,
            process_image: "c:\\chrome.exe".into(),
            process_creation_time: 6042,
            title: "Chrome P1".into(),
            exe_path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
            exe_name: "Google Chrome".into(),
            app_user_model_id: Some("Chrome.Profile1".into()),
            monitor_handle: 1,
            is_active: false,
            is_flashing: false,
        };
        let mut order = Vec::new();
        sync_running_order(&pinned, &[w_def.clone(), w_p1.clone()], &mut order);
        assert!(order.is_empty());
        let entries = build_taskbar_entries(&pinned, &[w_def, w_p1], 1, true, WindowScope::AllBars, &order, &[]);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].key, pin_def_id);
        assert_eq!(entries[0].windows[0].hwnd, 41);
        assert_eq!(entries[1].key, pin_p1_id);
        assert_eq!(entries[1].windows[0].hwnd, 42);
    }

    #[test]
    fn chrome_custom_user_data_dir_never_merges_with_default_pin_or_profile() {
        let base = "chrome.exe";
        let pin_args = Some("--source-shortcut-location=taskbar");
        let pin_id = canonical_browser_group_suffix(base, None, pin_args)
            .map(|s| format!("{base}::{s}"))
            .unwrap_or_else(|| base.to_string());
        let bare_pin = PinnedApp {
            id: pin_id.clone(),
            name: "Google Chrome".into(),
            lnk_path: PathBuf::from("C:\\dummy\\Google Chrome.lnk"),
            target_exe: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
            app_user_model_id: resolve_effective_browser_aumid(base, None, pin_args, None),
        };
        let proc_cmd_1 = r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --source-shortcut-location=taskbar"#;
        let proc_cmd_2 = r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --user-data-dir=C:\Test\Browser\Profiles\Alternate --no-first-run --no-default-browser-check --lang=en-US --window-size=1280,900 --new-window https://example.com/"#;

        for raw in [None, Some("Chrome".to_string()), Some("Chrome.UserData.Default".to_string())] {
            for relaunch in [None, Some(r#""C:\chrome.exe" --profile-directory="Default""#)] {
                let w1 = LiveWindow {
                    hwnd: 101,
                    pid: 25248,
                    process_image: "c:\\chrome.exe".into(),
                    process_creation_time: 100,
                    title: "Google Chrome".into(),
                    exe_path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
                    exe_name: "Google Chrome".into(),
                    app_user_model_id: resolve_effective_browser_aumid(base, None, None, Some(proc_cmd_1)),
                    monitor_handle: 1,
                    is_active: false,
                    is_flashing: false,
                };
                let w2 = LiveWindow {
                    hwnd: 102,
                    pid: 68464,
                    process_image: "c:\\chrome.exe".into(),
                    process_creation_time: 101,
                    title: "Alternate browser profile".into(),
                    exe_path: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe".into(),
                    exe_name: "Google Chrome".into(),
                    app_user_model_id: resolve_effective_browser_aumid(base, raw.clone(), relaunch, Some(proc_cmd_2)),
                    monitor_handle: 1,
                    is_active: true,
                    is_flashing: false,
                };
                let mut order = Vec::new();
                sync_running_order(&[bare_pin.clone()], &[w1.clone(), w2.clone()], &mut order);
                assert_eq!(order.len(), 1);
                let entries = build_taskbar_entries(
                    &[bare_pin.clone()],
                    &[w1, w2],
                    1,
                    true,
                    WindowScope::AllBars,
                    &order,
                    &[],
                );
                assert_eq!(entries.len(), 2, "must not merge default Chrome and --user-data-dir Chrome");
                assert_eq!(entries[0].key, pin_id);
                assert_eq!(entries[0].windows.len(), 1);
                assert_eq!(entries[0].windows[0].hwnd, 101);
                assert_eq!(entries[1].windows.len(), 1);
                assert_eq!(entries[1].windows[0].hwnd, 102);
                assert_ne!(entries[0].key, entries[1].key);
            }
        }
    }

    #[test]
    fn chrome_two_user_data_dirs_and_path_normalization_work() {
        let a_eff = resolve_effective_browser_aumid(
            "chrome.exe",
            None,
            Some(r#""C:\chrome.exe" --profile-directory="Profile 1""#),
            Some(r#""C:\chrome.exe" --user-data-dir "D:\My Profiles\Alt 1""#),
        );
        let a_slash_eff = resolve_effective_browser_aumid(
            "chrome.exe",
            None,
            Some(r#""C:\chrome.exe" --profile-directory="Profile 1""#),
            Some(r#""C:\chrome.exe" "--user-data-dir=D:/My Profiles/Alt 1/""#),
        );
        let b_eff = resolve_effective_browser_aumid(
            "chrome.exe",
            None,
            Some(r#""C:\chrome.exe" --profile-directory="Profile 1""#),
            Some(r#""C:\chrome.exe" --user-data-dir="D:\My Profiles\Alt 2""#),
        );
        let k_a = canonical_browser_group_suffix("chrome.exe", a_eff.as_deref(), None).unwrap();
        let k_a_slash = canonical_browser_group_suffix("chrome.exe", a_slash_eff.as_deref(), None).unwrap();
        let k_b = canonical_browser_group_suffix("chrome.exe", b_eff.as_deref(), None).unwrap();
        assert_eq!(k_a, k_a_slash);
        assert_ne!(k_a, k_b);
        assert!(k_a.starts_with("userdata::") && k_a.ends_with("::profile::profile1"));

        // Hashed custom Windows AUMIDs must NEVER collapse into profile::default
        let h1 = canonical_browser_group_suffix("chrome.exe", Some("Chrome.1A2B3C.UserData.Default"), None).unwrap();
        let h2 = canonical_browser_group_suffix("chrome.exe", Some("Chrome.1A2B3C.Default"), None).unwrap();
        assert_eq!(h1, "aumid::chrome.1a2b3c.userdata.default");
        assert_eq!(h2, "aumid::chrome.1a2b3c.default");
    }

    #[test]
    fn hover_bounce_wave_zero_at_boundaries_and_peaks_mid_cycle() {
        let (l0, s0) = eval_hover_bounce_wave(0.0, 1.0, 5.0);
        assert!(l0.abs() < 1e-4 && s0.abs() < 1e-4);
        // C-infinity cosine turnaround starts softly with near-zero initial velocity.
        let (l_early, _) = eval_hover_bounce_wave(0.03, 1.0, 5.0);
        assert!(l_early < 0.08);
        let (lm, sm) = eval_hover_bounce_wave(0.6, 1.0, 5.0);
        assert!((lm - 5.0).abs() < 1e-3 && (sm - 0.05).abs() < 1e-4);
        let (l1, _) = eval_hover_bounce_wave(1.2, 1.0, 5.0);
        assert!(l1.abs() < 1e-3);
    }

    #[test]
    fn clean_host_app_name_extracts_windhawk_from_vscodium() {
        assert_eq!(clean_host_app_name("VSCodium", "Windhawk").as_deref(), Some("Windhawk"));
        assert_eq!(clean_host_app_name("electron", "Settings - MyTool").as_deref(), Some("MyTool"));
        assert_eq!(clean_host_app_name("chrome", "Google Chrome"), None);
    }

    #[test]
    fn pick_notification_tray_match_finds_qq_tray_icon() {
        use crate::taskbar::tray::TrayIconEntry;
        let mk = |exe: &str, tip: &str| TrayIconEntry {
            key: format!("1:{exe}"),
            stable_id: exe.into(),
            owner_hwnd: 1,
            owner_pid: 0,
            u_id: 1,
            callback_msg: 0x8001,
            hicon: 0,
            hicon_owner: None,
            icon_pixels: None,
            icon_rev: 1,
            tooltip: tip.into(),
            exe_name: exe.into(),
            exe_path: String::new(),
            guid_str: String::new(),
            hidden: false,
            version: 4,
            show_standard_tip: true,
            attention: Default::default(),
        };
        let icons = vec![
            mk("Weixin.exe", "微信"),
            mk("QQ.exe", "QQ"),
            mk("CoreTemp.exe", "Core Temp 67C"),
            mk("procexp64.exe", "Process Explorer"),
        ];
        assert_eq!(pick_notification_tray_match("TencentQQNT", "QQ", &icons), Some(1));
        assert_eq!(pick_notification_tray_match("WeChat", "微信", &icons), Some(0));
        assert_eq!(
            pick_notification_tray_match(
                r"C:\Program Files (x86)\Vendor\64\Core\Windows.SystemToast.Security",
                "Windows 安全中心",
                &icons,
            ),
            None
        );
        assert_eq!(
            pick_notification_tray_match(
                "Microsoft.MicrosoftPCManager_8wekyb3d8bbwe!App",
                "电脑管家",
                &icons,
            ),
            None
        );
    }

    #[test]
    fn windhawk_vscodium_host_maps_to_pinned_windhawk_key() {
        let win = LiveWindow {
            hwnd: 101,
            pid: 4101,
            process_image: r"c:\program files\windhawk\ui\vscodium.exe".into(),
            process_creation_time: 4101,
            title: "Windhawk".into(),
            exe_path: r"C:\Program Files\Windhawk\UI\VSCodium.exe".into(),
            exe_name: "Windhawk".into(),
            app_user_model_id: None,
            monitor_handle: 1,
            is_active: false,
            is_flashing: false,
        };
        assert_eq!(live_window_group_key(&win), "windhawk.exe");
        assert_eq!(
            resolve_pin_exe_path("Windhawk", r"C:\NonExistent\VSCodium.exe"),
            r"C:\NonExistent\VSCodium.exe"
        );

        let dir = std::env::temp_dir().join(format!("batten_wh_test_{}", std::process::id()));
        let ui_dir = dir.join("UI");
        let _ = std::fs::create_dir_all(&ui_dir);
        let wh_exe = dir.join("windhawk.exe");
        let vsc = ui_dir.join("VSCodium.exe");
        let _ = std::fs::write(&wh_exe, b"");
        let _ = std::fs::write(&vsc, b"");
        let resolved = resolve_pin_exe_path("Windhawk", &vsc.to_string_lossy());
        assert_eq!(resolved.to_ascii_lowercase(), wh_exe.to_string_lossy().to_ascii_lowercase());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resting_dock_slot_hit_rect_never_exceeds_bar_bounds() {
        let scales = [1.0f32, 1.0, 1.0];
        let bounces = [0.0f32, 0.0, 0.0];
        let slots_bottom = compute_dock_slots(
            &scales,
            &bounces,
            40.0,
            8.0,
            100.0,
            100.0,
            48.0,
            0.0,
            false,
        );
        for s in &slots_bottom {
            assert!(s.hit_rect.top >= 100, "bottom bar hit_rect.top={} < 100", s.hit_rect.top);
            assert!(s.hit_rect.bottom <= 148, "bottom bar hit_rect.bottom={} > 148", s.hit_rect.bottom);
        }
        let slots_top = compute_dock_slots(
            &scales,
            &bounces,
            40.0,
            8.0,
            100.0,
            0.0,
            48.0,
            0.0,
            true,
        );
        for s in &slots_top {
            assert!(s.hit_rect.top >= 0, "top bar hit_rect.top={} < 0", s.hit_rect.top);
            assert!(s.hit_rect.bottom <= 48, "top bar hit_rect.bottom={} > 48", s.hit_rect.bottom);
        }
    }

    #[test]
    fn explorer_namespace_pin_claims_overridden_file_manager_live_windows() {
        let arke_pin = PinnedApp {
            id: "file explorer".into(),
            name: "Arke".into(),
            lnk_path: "File Explorer.lnk".into(),
            target_exe: r"C:\Program Files\Arke\arke.exe".into(),
            app_user_model_id: Some("Microsoft.Windows.Explorer".into()),
        };
        let arke_win = LiveWindow {
            hwnd: 8888,
            pid: 5678,
            process_image: r"C:\Program Files\Arke\arke.exe".into(),
            process_creation_time: 100,
            title: "Home - Arke".into(),
            exe_path: r"C:\Program Files\Arke\arke.exe".into(),
            exe_name: "Arke".into(),
            app_user_model_id: None,
            monitor_handle: 1,
            is_active: true,
            is_flashing: false,
        };
        let entries = build_taskbar_entries(
            &[arke_pin],
            &[arke_win],
            1,
            true,
            WindowScope::AllBars,
            &[],
            &[],
        );
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].key, "file explorer");
        assert_eq!(entries[0].windows.len(), 1);
        assert_eq!(entries[0].windows[0].hwnd, 8888);
    }

    #[test]
    fn notification_window_scorer_prefers_matching_workspace_or_chat() {
        let ag_hints = vec!["example-workspace".to_string()];
        let score_match = score_window_title_for_notification(
            "example-workspace - Antigravity",
            "Antigravity",
            "Antigravity",
            "Agent finished: Workspace setup (1)",
            &ag_hints,
        );
        let score_other = score_window_title_for_notification(
            "tmp - Antigravity",
            "Antigravity",
            "Antigravity",
            "Agent finished: Workspace setup (1)",
            &ag_hints,
        );
        assert!(score_match > score_other && score_match >= 200);
        // Generic Electron title == app_name must not match unrelated windows
        assert_eq!(score_other, 0);

        let chat_score = score_window_title_for_notification(
            "示例讨论组 - QQ",
            "QQ",
            "示例讨论组",
            "今晚吃什么",
            &[],
        );
        let other_chat = score_window_title_for_notification(
            "工作群 - QQ",
            "QQ",
            "示例讨论组",
            "今晚吃什么",
            &[],
        );
        assert!(chat_score >= 300);
        assert_eq!(other_chat, 0);
    }

    #[test]
    fn icon_cache_evicts_oldest_entries_beyond_limit() {
        let mut cache = IconCache::new();
        let key = |i| IconKey::for_app(&format!("k{i}"), "", false);
        for i in 0..300 {
            cache.insert_bounded(key(i), None);
        }
        assert_eq!(cache.bitmaps.len(), MAX_ICON_CACHE_ENTRIES);
        assert_eq!(cache.order.len(), MAX_ICON_CACHE_ENTRIES);
        assert!(!cache.bitmaps.contains_key(&key(0)));
        assert!(!cache.bitmaps.contains_key(&key(43)));
        assert!(cache.bitmaps.contains_key(&key(44)));
        assert!(cache.bitmaps.contains_key(&key(299)));
        cache.clear();
        assert!(cache.bitmaps.is_empty());
        assert!(cache.order.is_empty());
    }

    #[test]
    fn icon_key_delimits_strings_and_separates_kinds_and_flags() {
        let app = IconKey::for_app("ab", "c", false);
        assert_ne!(app, IconKey::for_app("a", "bc", false));
        assert_ne!(app, IconKey::for_app("ab", "c", true));
        assert_ne!(app, IconKey::hash_parts(2, &["ab", "c"], 0, false, false));
        let resource = IconKey::for_resource("ab", "c", 0, "", false, false);
        assert_ne!(app, resource);
        assert_ne!(resource, IconKey::for_resource("ab", "c", -1, "", false, false));
        assert_ne!(resource, IconKey::for_resource("ab", "c", 0, "", false, true));
    }

    #[test]
    fn icon_cache_sync_discards_previous_device_state() {
        let mut cache = IconCache::new();
        let key = IconKey::for_app("app", "", false);
        cache.insert_bounded(key, None);
        cache.in_flight.insert(IconKey::for_app("pending", "", true));
        cache.wake_pending.store(true, Ordering::Release);
        assert_eq!(cache.device_generation(), 0);
        assert!(!cache.sync_device_generation(0));
        assert!(matches!(cache.get_cached("app", "", 0), Some(None)));
        assert!(cache.has_pending());
        assert_eq!(cache.worker_gen, 0);

        assert!(cache.sync_device_generation(9));
        assert_eq!(cache.device_generation(), 9);
        assert!(cache.get_cached("app", "", 0).is_none());
        assert!(!cache.has_pending());
        assert!(cache.order.is_empty());
        assert_eq!(cache.worker_gen, 1);
        assert!(!cache.wake_pending.load(Ordering::Acquire));
    }

    #[test]
    fn icon_cache_enqueue_deduplicates_and_clear_invalidates_work() {
        let mut cache = IconCache::new_async(HWND::default(), WM_APP_ICON_CACHE_READY);
        assert!(cache.get_or_enqueue("empty", "", 0).is_none());
        assert!(matches!(cache.get_cached("empty", "", 0), Some(None)));
        assert!(cache.worker.is_none());
        assert!(!cache.has_pending());

        // Hold the worker channels locally so the queue can be inspected without timing or Shell calls.
        let (req_tx, req_rx) = mpsc::sync_channel(2);
        let (_res_tx, res_rx) = mpsc::sync_channel(1);
        cache.worker = Some(IconWorker { req_tx, res_rx });
        assert!(cache.get_or_enqueue("app", "fixture.exe", 0).is_none());
        assert!(cache.get_or_enqueue("app", "fixture.exe", 0).is_none());
        assert!(cache.has_pending());
        assert_eq!(cache.in_flight.len(), 1);
        let first = match req_rx.try_recv().unwrap() {
            IconWorkerCommand::Extract(req) => req,
            IconWorkerCommand::ProbePaths(_) => panic!("expected Extract command"),
        };
        assert_eq!(first.key, IconKey::for_app("app", "fixture.exe", false));
        assert!(matches!(req_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));

        cache.clear();
        assert!(!cache.has_pending());
        assert!(cache.get_cached("empty", "", 0).is_none());
        assert!(cache.get_or_enqueue("app", "fixture.exe", 0).is_none());
        let next = match req_rx.try_recv().unwrap() {
            IconWorkerCommand::Extract(req) => req,
            IconWorkerCommand::ProbePaths(_) => panic!("expected Extract command"),
        };
        assert_eq!(first.key, next.key);
        assert_ne!(first.generation, next.generation);
        assert_eq!(next.generation, cache.worker_gen);
    }

    #[test]
    fn icon_cache_revalidates_stale_entries_without_dropping_placeholder() {
        let engine = crate::render::RenderEngine::new().unwrap();
        let dc = unsafe { engine.d2d_device.CreateDeviceContext(Default::default()) }.unwrap();
        let old_bmp = bgra_to_d2d_bitmap(&dc, 2, 2, &[255; 16], None).unwrap();

        let src = r"C:\NonExistent\stale_revalidate_test.exe";
        let key_name = "stale_revalidate_test";
        let cache_key = IconKey::for_app(key_name, src, false);

        let mut cache = IconCache::new_async(HWND::default(), WM_APP_ICON_CACHE_READY);
        let (req_tx, req_rx) = mpsc::sync_channel(4);
        let (res_tx, res_rx) = mpsc::sync_channel(4);
        cache.worker = Some(IconWorker { req_tx, res_rx });

        let initial_epoch = global_icon_epoch();
        let initial_rev = current_icon_revision(key_name, src, 0);
        cache.insert_bounded_versioned(cache_key, Some(old_bmp), initial_epoch, initial_rev);
        assert!(matches!(cache.get_cached(key_name, src, 0), Some(Some(_))));

        // Path revision bump marks the entry stale while keeping the placeholder bitmap visible.
        bump_path_icon_revision(src);
        assert!(cache.get_cached(key_name, src, 0).is_none());
        assert!(cache.get_or_enqueue(key_name, src, 0).is_some());
        let req1 = match req_rx.try_recv().unwrap() {
            IconWorkerCommand::Extract(req) => req,
            IconWorkerCommand::ProbePaths(_) => panic!("expected Extract command"),
        };
        assert_eq!(req1.global_epoch, initial_epoch);
        assert_ne!(req1.source_rev, initial_rev);

        res_tx
            .send(IconWorkerResult::Extracted {
                generation: req1.generation,
                key: req1.key,
                global_epoch: req1.global_epoch,
                source_rev: req1.source_rev,
                pixels: Some((2, 2, vec![128; 16])),
            })
            .unwrap();
        assert!(cache.drain_ready(&dc));
        assert!(matches!(cache.get_cached(key_name, src, 0), Some(Some(_))));
        assert!(cache.get_or_enqueue(key_name, src, 0).is_some());
        assert!(matches!(req_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));

        // Global epoch bump also triggers non-flickering revalidation.
        let prev_epoch = global_icon_epoch();
        let next_epoch = invalidate_all_icon_caches();
        assert!(next_epoch > prev_epoch);
        assert!(cache.get_cached(key_name, src, 0).is_none());
        assert!(cache.get_or_enqueue(key_name, src, 0).is_some());
        let req2 = match req_rx.try_recv().unwrap() {
            IconWorkerCommand::Extract(req) => req,
            IconWorkerCommand::ProbePaths(_) => panic!("expected Extract command"),
        };
        assert_eq!(req2.global_epoch, next_epoch);
    }

    #[test]
    fn file_signature_probe_detects_in_place_overwrite_and_bumps_revision() {
        let dir = crate::test_support::TempTestDir::new("icon-sig-probe");
        let file = dir.path().join("sample_app.exe");
        std::fs::write(&file, b"v1").unwrap();
        let path_str = file.to_string_lossy().to_string();

        assert!(!probe_and_invalidate_if_file_changed(&path_str));
        let rev_before = path_icon_revision(&path_str);
        assert!(!probe_and_invalidate_if_file_changed(&path_str));
        assert_eq!(path_icon_revision(&path_str), rev_before);

        std::fs::write(&file, b"v2-larger-payload").unwrap();
        assert!(probe_and_invalidate_if_file_changed(&path_str));
        let rev_after = path_icon_revision(&path_str);
        assert!(rev_after > rev_before);

        assert!(!probe_and_invalidate_if_file_changed(&path_str));
        assert_eq!(path_icon_revision(&path_str), rev_after);
    }

    #[test]
    fn private_extract_icon_pixels_reads_real_windows_exe_icon() {
        let explorer = r"C:\Windows\explorer.exe";
        if Path::new(explorer).exists() {
            let (w, h, px) = unsafe { private_extract_icon_pixels(explorer, 0, 64) }
                .expect("explorer.exe should expose an embedded icon via PrivateExtractIconsW");
            assert!(w > 0 && h > 0);
            assert_eq!(px.len(), (w * h * 4) as usize);
            assert!(px.chunks_exact(4).any(|p| p[3] >= 12));
        }

        let dir = crate::test_support::TempTestDir::new("private-extract-empty");
        let dummy = dir.path().join("not_an_exe.txt");
        std::fs::write(&dummy, b"hello").unwrap();
        assert!(unsafe { private_extract_icon_pixels(&dummy.to_string_lossy(), 0, 64) }.is_none());
    }

    #[test]
    fn dock_anim_reset_to_rest_clears_magnification_and_hover_bounce() {
        let mut anim = DockAnimState::new();
        assert!(anim.step(&[1.65, 1.25], 0.016, true, DockAnimPreset::MacOsWave));
        anim.trigger_bounce(0);
        assert!(anim.step(&[1.65, 1.25], 0.05, true, DockAnimPreset::MacOsWave));
        anim.nudge_x(0, 12.0);
        assert!(anim.step_hover_bounce(Some(0), 0.25, true, 100));
        assert!(!anim.is_settled());
        assert!(anim.has_above_bar_motion());

        anim.reset_to_rest();
        assert!(anim.scales.iter().all(|&s| (s - 1.0).abs() < 1e-6));
        assert!(anim.is_settled());
        assert!(!anim.has_above_bar_motion());
        assert_eq!(anim.offset_x(0), 0.0);
    }

    #[test]
    fn bounded_dock_layout_never_overflows_bounds_and_keeps_contiguous_hit_rects() {
        let mut scales = vec![1.0; 14];
        scales[10] = 1.65;
        scales[11] = 2.2;
        scales[12] = 1.7;
        let bounces = vec![0.0; 14];
        let min_x = 120.0f32;
        let max_right = 680.0f32;
        let slots = compute_dock_slots_bounded(
            &scales,
            &bounces,
            28.0,
            10.0,
            min_x,
            56.0,
            48.0,
            0.0,
            false,
            min_x,
            max_right,
        );
        assert_eq!(slots.len(), 14);
        let first_left = slots.first().unwrap().center_x - slots.first().unwrap().size * 0.5;
        let last_right = slots.last().unwrap().center_x + slots.last().unwrap().size * 0.5;
        assert!(first_left >= min_x - 0.1, "first_left={first_left} < {min_x}");
        assert!(last_right <= max_right + 0.1, "last_right={last_right} > {max_right}");
        for pair in slots.windows(2) {
            assert_eq!(
                pair[0].hit_rect.right, pair[1].hit_rect.left,
                "adjacent hit_rects must be contiguous without overlap or gap"
            );
        }
    }

    #[test]
    fn fixed_point_target_scales_prevent_left_aligned_drift() {
        let count = 12usize;
        let icon_size = 28.0f32;
        let gap = 10.0f32;
        let min_x = 110.0f32;
        let max_right = 900.0f32;
        let target_idx = 5usize;
        // Simulate resting pointer X over target_idx
        let cursor_x = min_x + (target_idx as f32 + 0.5) * (icon_size + gap);
        let scales = compute_target_scales_for_layout(
            count,
            icon_size,
            gap,
            min_x,
            max_right,
            min_x,
            0.0,
            Some(cursor_x),
            true,
            2.2,
            130.0,
            DockAnimPreset::MacOsWave,
        );
        let slots = compute_dock_slots_bounded(
            &scales,
            &vec![0.0; count],
            icon_size,
            gap,
            min_x,
            56.0,
            48.0,
            0.0,
            false,
            min_x,
            max_right,
        );
        let peak_idx = scales
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        let peak_slot = &slots[peak_idx];
        assert!(
            cursor_x >= peak_slot.center_x - peak_slot.size * 0.6
                && cursor_x <= peak_slot.center_x + peak_slot.size * 0.6,
            "cursor_x={cursor_x} should lie inside peak slot {peak_idx} ([{}, {}])",
            peak_slot.center_x - peak_slot.size * 0.5,
            peak_slot.center_x + peak_slot.size * 0.5
        );
    }

    #[test]
    fn overflowed_tight_bar_preserves_magnification_via_elastic_gap_within_bounds() {
        let count = 17usize;
        let icon_size = 28.0f32;
        let gap = 10.0f32;
        let min_x = 54.0f32;
        let base_w = count as f32 * icon_size + (count - 1) as f32 * gap;
        let cursor_x = min_x + 7.5 * (icon_size + gap);

        for extra_right in [0.0f32, 20.0f32] {
            let max_right = min_x + base_w + extra_right;
            let scales = compute_target_scales_for_layout(
                count,
                icon_size,
                gap,
                min_x,
                max_right,
                min_x,
                0.0,
                Some(cursor_x),
                true,
                2.2,
                130.0,
                DockAnimPreset::MacOsWave,
            );
            let slots = compute_dock_slots_bounded(
                &scales,
                &vec![0.0; count],
                icon_size,
                gap,
                min_x,
                56.0,
                48.0,
                0.0,
                false,
                min_x,
                max_right,
            );
            assert_eq!(slots.len(), count);
            let (peak_idx, peak_slot) = slots
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.size.total_cmp(&b.1.size))
                .unwrap();
            assert!(
                peak_slot.size >= icon_size * 1.85,
                "extra_right={extra_right}: peak size {:.2} should keep strong zoom (>= {:.2})",
                peak_slot.size,
                icon_size * 1.85
            );
            let first_left = slots.first().unwrap().center_x - slots.first().unwrap().size * 0.5;
            let last_right = slots.last().unwrap().center_x + slots.last().unwrap().size * 0.5;
            assert!(first_left >= min_x - 0.1, "first_left={first_left} < {min_x}");
            assert!(last_right <= max_right + 0.1, "last_right={last_right} > {max_right}");
            assert!(
                cursor_x >= peak_slot.center_x - peak_slot.size * 0.65
                    && cursor_x <= peak_slot.center_x + peak_slot.size * 0.65,
                "cursor_x={cursor_x} should lie inside peak slot {peak_idx} ([{}, {}])",
                peak_slot.center_x - peak_slot.size * 0.5,
                peak_slot.center_x + peak_slot.size * 0.5
            );
            for pair in slots.windows(2) {
                assert_eq!(pair[0].hit_rect.right, pair[1].hit_rect.left);
            }
        }
    }
}
