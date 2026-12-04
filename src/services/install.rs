//! Installation mode detection, directory ACL security validation, and protected directory setup.

use std::ffi::c_void;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::OnceLock;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_SUCCESS, HANDLE, HLOCAL,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSidToSidW, GetSecurityInfo, SetEntriesInAclW, SetSecurityInfo, EXPLICIT_ACCESS_W,
    GRANT_ACCESS, SE_FILE_OBJECT, TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
};
use windows::Win32::Security::{
    AclSizeInformation, CreateWellKnownSid, EqualSid, GetAce, GetAclInformation,
    WinBuiltinAdministratorsSid, WinBuiltinUsersSid, WinCreatorOwnerSid, WinLocalSystemSid,
    ACCESS_ALLOWED_ACE, ACL, ACL_SIZE_INFORMATION, CONTAINER_INHERIT_ACE,
    DACL_SECURITY_INFORMATION, OBJECT_INHERIT_ACE, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_MAX_SID_SIZE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDriveTypeW, GetFileInformationByHandle, GetVolumeInformationW,
    QueryDosDeviceW, BY_HANDLE_FILE_INFORMATION, FILE_ALL_ACCESS, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_EXECUTE,
    FILE_GENERIC_READ, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    READ_CONTROL, WRITE_DAC, WRITE_OWNER,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE,
    KEY_READ, KEY_WOW64_64KEY, KEY_WRITE, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::SystemServices::FILE_PERSISTENT_ACLS;

const DRIVE_FIXED: u32 = 3;

use crate::native::to_wide;
use crate::services::updates::CURRENT_VERSION;

// The installer and existing installations share a stable Windows product identity.
pub const INSTALL_REG_KEY: &str = "Software\\FluentBar";
pub const UNINSTALL_REG_KEY: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\FluentBar";
pub const APP_EXE_NAME: &str = "Batten.exe";
pub const UNINSTALLER_EXE_NAME: &str = "uninstall.exe";

const TRUSTED_INSTALLER_SID: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
const ALL_APP_PACKAGES_SID: &str = "S-1-15-2-1";

// Win32 file/directory access mask bits checked for non-admin write exposure.
const FILE_WRITE_DATA_BIT: u32 = 0x0002;
const FILE_APPEND_DATA_BIT: u32 = 0x0004;
const FILE_WRITE_EA_BIT: u32 = 0x0010;
const FILE_DELETE_CHILD_BIT: u32 = 0x0040;
const FILE_WRITE_ATTRIBUTES_BIT: u32 = 0x0100;
const DELETE_BIT: u32 = 0x0001_0000;
const WRITE_DAC_BIT: u32 = 0x0004_0000;
const WRITE_OWNER_BIT: u32 = 0x0008_0000;
const GENERIC_WRITE_BIT: u32 = 0x4000_0000;
const GENERIC_ALL_BIT: u32 = 0x1000_0000;

const NON_ROOT_DISALLOWED_MASK: u32 = FILE_WRITE_DATA_BIT
    | FILE_APPEND_DATA_BIT
    | FILE_WRITE_EA_BIT
    | FILE_DELETE_CHILD_BIT
    | FILE_WRITE_ATTRIBUTES_BIT
    | DELETE_BIT
    | WRITE_DAC_BIT
    | WRITE_OWNER_BIT
    | GENERIC_WRITE_BIT
    | GENERIC_ALL_BIT;

// Volume roots allow Authenticated Users to create new top-level subdirectories (FILE_APPEND_DATA).
const ROOT_DISALLOWED_MASK: u32 = FILE_WRITE_DATA_BIT
    | FILE_DELETE_CHILD_BIT
    | DELETE_BIT
    | WRITE_DAC_BIT
    | WRITE_OWNER_BIT
    | GENERIC_WRITE_BIT
    | GENERIC_ALL_BIT;

const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const INHERIT_ONLY_ACE_FLAG: u8 = 0x08;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    Installed,
    Portable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathSecurity {
    Protected,
    Unprotected(String),
}

#[derive(Debug, Clone)]
pub struct InstallStatus {
    pub kind: InstallKind,
    pub exe_path: PathBuf,
    pub install_dir: Option<PathBuf>,
    pub security: PathSecurity,
}

struct SafeHandle(HANDLE);

impl Drop for SafeHandle {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

struct LocalAllocGuard(HLOCAL);

impl Drop for LocalAllocGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = LocalFree(self.0);
            }
        }
    }
}

/// Normalizes a Windows path for case-insensitive equality comparison without resolving missing paths.
pub fn normalize_win_path_key(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut s = resolved.to_string_lossy().replace('/', "\\");
    if let Some(rest) = s.strip_prefix("\\\\?\\UNC\\") {
        s = format!("\\\\{rest}");
    } else if let Some(rest) = s.strip_prefix("\\\\?\\") {
        s = rest.to_string();
    }
    let trimmed = s.trim();
    let bytes = trimmed.as_bytes();
    let is_drive_root = bytes.len() == 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\';
    let out = if is_drive_root {
        trimmed.to_string()
    } else {
        trimmed.trim_end_matches('\\').to_string()
    };
    out.to_ascii_lowercase()
}

fn clean_registry_dir_value(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

fn read_hklm_reg_sz(subkey: &str, value_name: &str) -> Option<String> {
    let sub_w = to_wide(subkey);
    let val_w = to_wide(value_name);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(sub_w.as_ptr()),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut hkey,
        )
    };
    if status.0 != 0 {
        return None;
    }
    let _guard = RegKeyGuard(hkey);
    let mut reg_type = REG_VALUE_TYPE(0);
    let mut byte_len = 0u32;
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut reg_type),
            None,
            Some(&mut byte_len),
        )
    };
    if q1.0 != 0 || byte_len < 2 || reg_type != REG_SZ {
        return None;
    }
    let word_len = (byte_len as usize).div_ceil(2);
    let mut buf = vec![0u16; word_len];
    let mut actual_bytes = (buf.len() * 2) as u32;
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr().cast()),
            Some(&mut actual_bytes),
        )
    };
    if q2.0 != 0 {
        return None;
    }
    let used_words = ((actual_bytes as usize) / 2).min(buf.len());
    let end = buf[..used_words]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(used_words);
    Some(String::from_utf16_lossy(&buf[..end]))
}

fn write_hklm_reg_sz(subkey: &str, value_name: &str, value: &str) -> Result<(), String> {
    let sub_w = to_wide(subkey);
    let val_w = to_wide(value_name);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(sub_w.as_ptr()),
            0,
            KEY_WRITE | KEY_READ | KEY_WOW64_64KEY,
            &mut hkey,
        )
    };
    if status.0 != 0 {
        return Err(format!("RegOpenKeyExW({subkey}) failed: {}", status.0));
    }
    let _guard = RegKeyGuard(hkey);
    let data_w = to_wide(value);
    let bytes = unsafe { std::slice::from_raw_parts(data_w.as_ptr().cast::<u8>(), data_w.len() * 2) };
    let res = unsafe { RegSetValueExW(hkey, PCWSTR(val_w.as_ptr()), 0, REG_SZ, Some(bytes)) };
    if res.0 != 0 {
        Err(format!("RegSetValueExW({value_name}) failed: {}", res.0))
    } else {
        Ok(())
    }
}

/// Reads the installed directory from HKLM (64-bit registry view).
pub fn read_registered_install_dir() -> Option<PathBuf> {
    for (subkey, val_name) in [
        (INSTALL_REG_KEY, "InstallLocation"),
        (INSTALL_REG_KEY, ""),
        (UNINSTALL_REG_KEY, "InstallLocation"),
    ] {
        if let Some(raw) = read_hklm_reg_sz(subkey, val_name) {
            if let Some(dir) = clean_registry_dir_value(&raw) {
                return Some(dir);
            }
        }
    }
    None
}

pub(crate) fn detect_install_kind_inner(
    exe_path: &Path,
    registered_dir: Option<&Path>,
    has_uninstaller: bool,
) -> InstallKind {
    let Some(reg_dir) = registered_dir else {
        return InstallKind::Portable;
    };
    if !has_uninstaller {
        return InstallKind::Portable;
    }
    let Some(parent) = exe_path.parent() else {
        return InstallKind::Portable;
    };
    let Some(file_name) = exe_path.file_name().and_then(|s| s.to_str()) else {
        return InstallKind::Portable;
    };
    if !file_name.eq_ignore_ascii_case(APP_EXE_NAME) && !file_name.eq_ignore_ascii_case("FluentBar.exe") {
        return InstallKind::Portable;
    }
    if normalize_win_path_key(parent) == normalize_win_path_key(reg_dir) {
        InstallKind::Installed
    } else {
        InstallKind::Portable
    }
}

fn compute_current_install_status() -> InstallStatus {
    let exe_path = std::env::current_exe().unwrap_or_default();
    let install_dir = read_registered_install_dir();
    let has_uninstaller = exe_path
        .parent()
        .is_some_and(|dir| dir.join(UNINSTALLER_EXE_NAME).is_file());
    let kind = detect_install_kind_inner(&exe_path, install_dir.as_deref(), has_uninstaller);
    let security = exe_path
        .parent()
        .map(inspect_dir_security)
        .unwrap_or_else(|| PathSecurity::Unprotected("missing executable parent directory".to_string()));
    InstallStatus {
        kind,
        exe_path,
        install_dir,
        security,
    }
}

/// Returns cached install status for the current process so high-FPS UI rendering never hits registry/ACL.
pub fn current_install_status() -> &'static InstallStatus {
    static STATUS: OnceLock<InstallStatus> = OnceLock::new();
    STATUS.get_or_init(compute_current_install_status)
}

pub fn is_installed_build() -> bool {
    current_install_status().kind == InstallKind::Installed
}

/// Keeps HKLM version metadata aligned when an installed build is updated or launched elevated.
pub fn sync_installed_registry_version_if_needed() {
    if !is_installed_build() || !crate::native::is_current_process_elevated() {
        return;
    }
    if read_hklm_reg_sz(UNINSTALL_REG_KEY, "DisplayVersion").as_deref() != Some(CURRENT_VERSION) {
        let _ = write_hklm_reg_sz(UNINSTALL_REG_KEY, "DisplayVersion", CURRENT_VERSION);
    }
    if read_hklm_reg_sz(INSTALL_REG_KEY, "Version").as_deref() != Some(CURRENT_VERSION) {
        let _ = write_hklm_reg_sz(INSTALL_REG_KEY, "Version", CURRENT_VERSION);
    }
}

fn is_reserved_dos_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ((upper.starts_with("COM") || upper.starts_with("LPT"))
        && upper[3..].chars().count() == 1
        && upper[3..]
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³')))
}

pub(crate) fn validate_local_dir_path(dir: &Path) -> Result<(u8, Vec<PathBuf>), String> {
    let mut parts = dir.components();
    let letter = match parts.next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(letter) if letter.is_ascii_alphabetic() => letter.to_ascii_uppercase(),
            _ => return Err("not a local drive-letter path".to_string()),
        },
        _ => return Err("not an absolute local drive path".to_string()),
    };
    if parts.next() != Some(Component::RootDir) {
        return Err("relative drive path is not allowed".to_string());
    }
    let mut cur = PathBuf::from(format!("{}:\\", letter as char));
    let mut chain = vec![cur.clone()];
    for part in parts {
        let Component::Normal(seg) = part else {
            return Err("relative path component is not allowed".to_string());
        };
        let s = seg.to_string_lossy();
        if s.is_empty()
            || s.ends_with(['.', ' '])
            || s.contains([':', '\u{fffd}', '/', '\\'])
            || is_reserved_dos_name(&s)
        {
            return Err(format!("invalid path segment '{s}'"));
        }
        cur.push(&*s);
        chain.push(cur.clone());
    }
    if chain.len() < 2 {
        return Err("volume root cannot be used directly".to_string());
    }
    Ok((letter, chain))
}

fn check_local_fixed_acl_volume(letter: u8) -> Result<(), String> {
    let root = to_wide(&format!("{}:\\", letter as char));
    if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != DRIVE_FIXED {
        return Err("not a fixed local drive".to_string());
    }
    let device = to_wide(&format!("{}:", letter as char));
    let mut target = [0u16; 512];
    let len = unsafe { QueryDosDeviceW(PCWSTR(device.as_ptr()), Some(&mut target)) } as usize;
    let end = target[..len.min(target.len())]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(0);
    let dos_target = String::from_utf16_lossy(&target[..end]);
    if !dos_target.starts_with(r"\Device\") {
        return Err("drive letter is a SUBST or virtual mapping".to_string());
    }
    let mut flags = 0u32;
    unsafe {
        GetVolumeInformationW(
            PCWSTR(root.as_ptr()),
            None,
            None,
            None,
            Some(&mut flags),
            None,
        )
    }
    .map_err(|e| format!("volume information unavailable: {e}"))?;
    if (flags & FILE_PERSISTENT_ACLS) == 0 {
        return Err("filesystem does not enforce persistent ACLs".to_string());
    }
    Ok(())
}

fn well_known_sid(kind: windows::Win32::Security::WELL_KNOWN_SID_TYPE) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; SECURITY_MAX_SID_SIZE as usize];
    let mut size = buf.len() as u32;
    unsafe { CreateWellKnownSid(kind, None, PSID(buf.as_mut_ptr().cast()), &mut size) }
        .map_err(|e| format!("CreateWellKnownSid failed: {e}"))?;
    buf.truncate(size as usize);
    Ok(buf)
}

fn string_sid_local(s: &str) -> Option<LocalAllocGuard> {
    let w = to_wide(s);
    let mut psid = PSID::default();
    if unsafe { ConvertStringSidToSidW(PCWSTR(w.as_ptr()), &mut psid) }.is_ok() && !psid.0.is_null() {
        Some(LocalAllocGuard(HLOCAL(psid.0)))
    } else {
        None
    }
}

fn is_trusted_sid(
    sid: PSID,
    system_sid: &[u8],
    admins_sid: &[u8],
    ti_sid: Option<PSID>,
    creator_owner_sid: Option<&[u8]>,
) -> bool {
    if sid.0.is_null() {
        return false;
    }
    unsafe {
        if EqualSid(sid, PSID(system_sid.as_ptr().cast_mut().cast())).is_ok()
            || EqualSid(sid, PSID(admins_sid.as_ptr().cast_mut().cast())).is_ok()
        {
            return true;
        }
        if let Some(ti) = ti_sid {
            if EqualSid(sid, ti).is_ok() {
                return true;
            }
        }
        if let Some(co) = creator_owner_sid {
            if EqualSid(sid, PSID(co.as_ptr().cast_mut().cast())).is_ok() {
                return true;
            }
        }
    }
    false
}

fn open_dir_handle_no_follow(path: &Path, desired_access: u32) -> Result<SafeHandle, String> {
    let w = to_wide(&path.to_string_lossy());
    let h = unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            desired_access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .map_err(|e| format!("open {} failed: {e}", path.display()))?;
    Ok(SafeHandle(h))
}

fn inspect_existing_component_security(
    path: &Path,
    is_volume_root: bool,
    system_sid: &[u8],
    admins_sid: &[u8],
    creator_sid: &[u8],
    ti_sid: Option<PSID>,
) -> Result<(), String> {
    let handle = open_dir_handle_no_follow(path, READ_CONTROL.0)?;
    if !is_volume_root {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        unsafe { GetFileInformationByHandle(handle.0, &mut info) }
            .map_err(|e| format!("GetFileInformationByHandle({}) failed: {e}", path.display()))?;
        if (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0 {
            return Err(format!("reparse point / junction not allowed at {}", path.display()));
        }
    }

    let mut owner_sid = PSID::default();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    let sec_res = unsafe {
        GetSecurityInfo(
            handle.0,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner_sid),
            None,
            Some(&mut dacl),
            None,
            Some(&mut sd),
        )
    };
    let _sd_guard = LocalAllocGuard(HLOCAL(sd.0));
    if sec_res != ERROR_SUCCESS {
        return Err(format!("GetSecurityInfo({}) failed: {}", path.display(), sec_res.0));
    }
    if !is_trusted_sid(owner_sid, system_sid, admins_sid, ti_sid, None) {
        return Err(format!("owner of {} is not SYSTEM/Administrators/TrustedInstaller", path.display()));
    }
    if dacl.is_null() {
        return Err(format!("null DACL on {}", path.display()));
    }

    let mut size_info = ACL_SIZE_INFORMATION::default();
    unsafe {
        GetAclInformation(
            dacl,
            (&mut size_info as *mut ACL_SIZE_INFORMATION).cast(),
            std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )
    }
    .map_err(|e| format!("GetAclInformation({}) failed: {e}", path.display()))?;

    let disallowed = if is_volume_root {
        ROOT_DISALLOWED_MASK
    } else {
        NON_ROOT_DISALLOWED_MASK
    };

    for idx in 0..size_info.AceCount {
        let mut ace_ptr: *mut c_void = std::ptr::null_mut();
        if unsafe { GetAce(dacl, idx, &mut ace_ptr) }.is_err() || ace_ptr.is_null() {
            return Err(format!("GetAce({}) failed", path.display()));
        }
        let ace = unsafe { &*(ace_ptr as *const ACCESS_ALLOWED_ACE) };
        if ace.Header.AceType != ACCESS_ALLOWED_ACE_TYPE {
            continue;
        }
        if (ace.Header.AceFlags & INHERIT_ONLY_ACE_FLAG) != 0 {
            continue;
        }
        let trustee_sid = PSID((&ace.SidStart as *const u32 as usize) as *mut c_void);
        if is_trusted_sid(trustee_sid, system_sid, admins_sid, ti_sid, Some(creator_sid)) {
            continue;
        }
        if (ace.Mask & disallowed) != 0 {
            return Err(format!("writable by non-admin on {}", path.display()));
        }
    }

    Ok(())
}

/// Checks whether `dir` (and every existing ancestor down from the local fixed volume root)
/// is owned by SYSTEM/Administrators/TrustedInstaller and cannot be modified by non-admin accounts.
pub fn inspect_dir_security(dir: &Path) -> PathSecurity {
    let (letter, chain) = match validate_local_dir_path(dir) {
        Ok(v) => v,
        Err(reason) => return PathSecurity::Unprotected(reason),
    };
    if let Err(reason) = check_local_fixed_acl_volume(letter) {
        return PathSecurity::Unprotected(reason);
    }
    let Ok(system_sid) = well_known_sid(WinLocalSystemSid) else {
        return PathSecurity::Unprotected("failed to build SYSTEM SID".to_string());
    };
    let Ok(admins_sid) = well_known_sid(WinBuiltinAdministratorsSid) else {
        return PathSecurity::Unprotected("failed to build Administrators SID".to_string());
    };
    let Ok(creator_sid) = well_known_sid(WinCreatorOwnerSid) else {
        return PathSecurity::Unprotected("failed to build CREATOR OWNER SID".to_string());
    };
    let ti_guard = string_sid_local(TRUSTED_INSTALLER_SID);
    let ti_sid = ti_guard.as_ref().map(|g| PSID(g.0 .0));

    for (idx, component) in chain.iter().enumerate() {
        if !component.exists() {
            break;
        }
        if let Err(reason) = inspect_existing_component_security(
            component,
            idx == 0,
            &system_sid,
            &admins_sid,
            &creator_sid,
            ti_sid,
        ) {
            return PathSecurity::Unprotected(reason);
        }
    }
    PathSecurity::Protected
}

pub fn inspect_current_exe_security() -> PathSecurity {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(inspect_dir_security))
        .unwrap_or_else(|| PathSecurity::Unprotected("cannot resolve current executable folder".to_string()))
}

fn is_batten_owned_entry(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low == "uninstall.exe" || ["batten.", "fluentbar."].iter().any(|prefix| {
        low.strip_prefix(prefix).is_some_and(|rest| {
            rest == "exe" || rest == "old.exe"
                || (rest.starts_with("old.") && rest.ends_with(".exe"))
                || (rest.starts_with("downloaded-backup.") && rest.ends_with(".exe"))
                || rest.ends_with(".tmp")
        })
    })
}

fn dir_contains_only_batten_files(dir: &Path) -> Result<bool, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("read_dir failed: {e}"))?;
    let mut count = 0usize;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read_dir entry failed: {e}"))?;
        count += 1;
        if count > 256 {
            return Ok(false);
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = std::fs::symlink_metadata(entry.path())
            .map_err(|e| format!("symlink_metadata({name}) failed: {e}"))?;
        if meta.is_dir() || meta.file_type().is_symlink() || !is_batten_owned_entry(&name) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn apply_protected_dir_acl(dir: &Path) -> Result<(), String> {
    let system_sid = well_known_sid(WinLocalSystemSid)?;
    let admins_sid = well_known_sid(WinBuiltinAdministratorsSid)?;
    let users_sid = well_known_sid(WinBuiltinUsersSid)?;
    let app_pkgs_guard = string_sid_local(ALL_APP_PACKAGES_SID);

    let inherit_flags = CONTAINER_INHERIT_ACE | OBJECT_INHERIT_ACE;
    let read_exec_mask = FILE_GENERIC_READ.0 | FILE_GENERIC_EXECUTE.0;
    let mut entries = vec![
        EXPLICIT_ACCESS_W {
            grfAccessPermissions: FILE_ALL_ACCESS.0,
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: inherit_flags,
            Trustee: TRUSTEE_W {
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                ptstrName: PWSTR(system_sid.as_ptr().cast_mut().cast()),
                ..Default::default()
            },
        },
        EXPLICIT_ACCESS_W {
            grfAccessPermissions: FILE_ALL_ACCESS.0,
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: inherit_flags,
            Trustee: TRUSTEE_W {
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                ptstrName: PWSTR(admins_sid.as_ptr().cast_mut().cast()),
                ..Default::default()
            },
        },
        EXPLICIT_ACCESS_W {
            grfAccessPermissions: read_exec_mask,
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: inherit_flags,
            Trustee: TRUSTEE_W {
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                ptstrName: PWSTR(users_sid.as_ptr().cast_mut().cast()),
                ..Default::default()
            },
        },
    ];
    if let Some(ref app_pkgs) = app_pkgs_guard {
        entries.push(EXPLICIT_ACCESS_W {
            grfAccessPermissions: read_exec_mask,
            grfAccessMode: GRANT_ACCESS,
            grfInheritance: inherit_flags,
            Trustee: TRUSTEE_W {
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                ptstrName: PWSTR(app_pkgs.0 .0.cast()),
                ..Default::default()
            },
        });
    }

    let mut new_dacl: *mut ACL = std::ptr::null_mut();
    let acl_status = unsafe { SetEntriesInAclW(Some(&entries), None, &mut new_dacl) };
    if acl_status != ERROR_SUCCESS || new_dacl.is_null() {
        return Err(format!("SetEntriesInAclW failed: {}", acl_status.0));
    }
    let _acl_guard = LocalAllocGuard(HLOCAL(new_dacl.cast()));

    let handle = open_dir_handle_no_follow(dir, READ_CONTROL.0 | WRITE_DAC.0 | WRITE_OWNER.0)?;
    let set_status = unsafe {
        SetSecurityInfo(
            handle.0,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            PSID(admins_sid.as_ptr().cast_mut().cast()),
            None,
            Some(new_dacl),
            None,
        )
    };
    if set_status != ERROR_SUCCESS {
        return Err(format!("SetSecurityInfo({}) failed: {}", dir.display(), set_status.0));
    }
    Ok(())
}

/// Ensures `dir` exists without following reparse points and hardens its ACL when on a local
/// fixed NTFS/ACL volume and newly created or holding only Batten files.
pub fn prepare_protected_install_dir(dir: &Path) -> Result<(), String> {
    if dir.as_os_str().is_empty() {
        return Err("install directory path is empty".to_string());
    }
    let local_check = validate_local_dir_path(dir);
    if let Ok((_, ref chain)) = local_check {
        for (idx, component) in chain.iter().enumerate() {
            if component.exists() {
                let meta = std::fs::symlink_metadata(component)
                    .map_err(|e| format!("metadata({}) failed: {e}", component.display()))?;
                if !meta.is_dir() {
                    return Err(format!("{} exists and is not a directory", component.display()));
                }
                if idx > 0 && meta.file_type().is_symlink() {
                    return Err(format!("reparse point not allowed at {}", component.display()));
                }
            }
        }
    } else if dir.exists() {
        let meta = std::fs::symlink_metadata(dir)
            .map_err(|e| format!("metadata({}) failed: {e}", dir.display()))?;
        if !meta.is_dir() {
            return Err(format!("{} exists and is not a directory", dir.display()));
        }
        if meta.file_type().is_symlink() {
            return Err(format!("reparse point not allowed at {}", dir.display()));
        }
    }

    let existed = dir.exists();
    let can_harden = !existed || dir_contains_only_batten_files(dir)?;
    if !existed {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("create_dir_all({}) failed: {e}", dir.display()))?;
    }
    if can_harden {
        if let Ok((letter, _)) = local_check {
            if check_local_fixed_acl_volume(letter).is_ok() {
                apply_protected_dir_acl(dir)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_install_kind_matches_normalized_paths_and_requires_uninstaller() {
        let exe = Path::new(r"C:\Program Files\Batten\Batten.exe");
        let reg = Path::new(r"c:/program files/batten/\");
        assert_eq!(
            detect_install_kind_inner(exe, Some(reg), true),
            InstallKind::Installed
        );
        let legacy = Path::new(r"C:\Program Files\FluentBar");
        for name in ["FluentBar.exe", APP_EXE_NAME] {
            assert_eq!(detect_install_kind_inner(&legacy.join(name), Some(legacy), true), InstallKind::Installed);
        }
        assert_eq!(
            detect_install_kind_inner(exe, Some(reg), false),
            InstallKind::Portable
        );
        assert_eq!(
            detect_install_kind_inner(exe, None, true),
            InstallKind::Portable
        );
        let other_name = Path::new(r"C:\Program Files\Batten\Batten-copy.exe");
        assert_eq!(
            detect_install_kind_inner(other_name, Some(reg), true),
            InstallKind::Portable
        );
        let downloads_exe = Path::new(r"C:\Users\demo\Downloads\Batten.exe");
        assert_eq!(
            detect_install_kind_inner(downloads_exe, Some(reg), true),
            InstallKind::Portable
        );
    }

    #[test]
    fn validate_local_dir_path_rejects_unc_relative_and_reserved_names() {
        assert!(validate_local_dir_path(Path::new(r"\\server\share\Batten")).is_err());
        assert!(validate_local_dir_path(Path::new(r"Batten")).is_err());
        assert!(validate_local_dir_path(Path::new(r"C:\")).is_err());
        assert!(validate_local_dir_path(Path::new(r"C:\CON\Batten")).is_err());
        assert!(validate_local_dir_path(Path::new(r"C:\Apps\Batten ")).is_err());
        assert!(validate_local_dir_path(Path::new(r"C:\Program Files\Batten")).is_ok());
    }

    #[test]
    fn program_files_is_protected_and_user_temp_is_unprotected() {
        let pf = std::env::var_os("ProgramFiles")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
        assert_eq!(
            inspect_dir_security(&pf.join("Batten")),
            PathSecurity::Protected
        );
        let tmp = std::env::temp_dir().join("Batten");
        assert!(matches!(
            inspect_dir_security(&tmp),
            PathSecurity::Unprotected(_)
        ));
    }
}
