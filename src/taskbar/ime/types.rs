use super::*;

pub(super) const WM_IME_CONTROL: u32 = 0x0283;
pub(super) const IMC_GETCONVERSIONMODE: usize = 0x0001;
pub(super) const IMC_SETCONVERSIONMODE: usize = 0x0002;
pub(super) const IMC_GETOPENSTATUS: usize = 0x0005;
pub(super) const IMC_SETOPENSTATUS: usize = 0x0006;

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

pub(super) fn guid_to_braced_str(g: &GUID) -> String {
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

pub(super) fn parse_braced_guid(s: &str) -> Option<GUID> {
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

pub(super) fn resolve_indirect_string(raw: &str) -> String {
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

pub(super) fn call_install_layout_or_tip(tip_str: &str, flags: u32) -> bool {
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

pub(super) fn lookup_klid_for_substituted_device_id(device_id: u16) -> Option<String> {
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

pub(super) fn call_set_default_layout_or_tip(tip_str: &str, flags: u32) -> bool {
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

pub(super) fn write_user_profile_default_override(tip_str: Option<&str>) -> bool {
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

pub(super) fn broadcast_international_setting_change() {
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

pub(super) fn read_tip_registry_info(lang_id: u16, clsid: &GUID, profile: &GUID) -> Option<(String, String, i32)> {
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

pub(super) fn read_tip_registry_info_from_root(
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

pub(super) fn read_tip_registry_info_uncached(lang_id: u16, clsid: &GUID, profile: &GUID) -> Option<(String, String, i32)> {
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

pub(super) const CLSID_INPUT_SWITCH_CONTROL: GUID =
    GUID::from_u128(0xB9BC2A50_43C3_41AA_A086_5DB14E184BAE);
pub(super) const IID_IINPUT_SWITCH_CONTROL: GUID =
    GUID::from_u128(0xB9BC2A50_43C3_41AA_A082_5DB14E184BAE);
pub(super) const IID_IINPUT_SWITCH_CALLBACK: GUID =
    GUID::from_u128(0xB9BC2A50_43C3_41AA_A083_5DB14E184BAE);

pub(super) const ISCT_IDL_DESKTOP: i32 = 0;
pub(super) const ISCT_IDL_DESKTOP_XAML: i32 = 7;
pub(super) const INPUT_SWITCH_IME_CLICK_LEFT: i32 = 0;
#[allow(dead_code)]
pub(super) const INPUT_SWITCH_IME_CLICK_RIGHT: i32 = 1;

pub(crate) const fn input_switch_uses_sv2_abi(major: u32, build: u32) -> bool {
    major > 10 || (major == 10 && build >= 22621)
}

