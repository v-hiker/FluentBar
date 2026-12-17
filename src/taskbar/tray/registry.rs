use super::*;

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

pub(super) const NOTIFY_ICON_SETTINGS_ROOT: &str = "Control Panel\\NotifyIconSettings";

pub(super) struct TrayRegistryWatch {
    pub(super) key: HKEY,
    pub(super) event: HANDLE,
}

impl TrayRegistryWatch {
    pub(super) fn new() -> Option<Self> {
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

    pub(super) fn arm(&self) -> bool {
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

pub(super) fn normalize_guid_str(raw: &str) -> String {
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

pub(super) fn resolve_known_folder_path(raw: &str) -> String {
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

pub(super) fn format_guid_bytes(b: &[u8; 16]) -> String {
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
                        let mut u16_buf = [0u16; 64];
                        let mut count = 0usize;
                        for chunk in gbuf[..u16_len * 2].chunks_exact(2) {
                            let code = u16::from_le_bytes([chunk[0], chunk[1]]);
                            if code == 0 {
                                break;
                            }
                            u16_buf[count] = code;
                            count += 1;
                        }
                        let s = normalize_guid_str(&String::from_utf16_lossy(&u16_buf[..count]));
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
pub(super) enum RegValBackup {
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

pub(super) fn resolve_exe_info_for_hwnd(hwnd: isize) -> (String, String) {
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

pub(super) fn tray_entry_user_position(ic: &TrayIconEntry, tray_order: &[String]) -> Option<usize> {
    tray_order.iter().position(|k| {
        k == &ic.stable_id
            || (!ic.exe_name.is_empty() && k == &ic.exe_name)
            || (!ic.guid_str.is_empty() && k == &ic.guid_str)
            || k == &ic.key
    })
}

pub(super) fn sort_tray_entries_by_order(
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

#[cfg(test)]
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

