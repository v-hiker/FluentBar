use super::*;

// Stable startup identities let portable and installed upgrades update the existing entry.
pub(super) const AUTOSTART_TASK_NAME: &str = "FluentBar_Autostart";
pub(super) const AUTOSTART_RUN_VALUE: &str = "FluentBar";
pub(super) const AUTOSTART_RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
pub(super) const CREATE_NO_WINDOW_FLAG: u32 = 0x0800_0000;

pub(super) fn run_schtasks(args: &[&str]) -> std::io::Result<std::process::Output> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW_FLAG)
        .output()
}

pub(super) fn is_autostart_task_registered() -> bool {
    run_schtasks(&["/Query", "/TN", AUTOSTART_TASK_NAME])
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn autostart_supports_elevated_task() -> bool {
    crate::services::install::inspect_current_exe_security()
        == crate::services::install::PathSecurity::Protected
}

pub(super) fn write_autostart_run_key(exe: &Path, force_standard_user: bool) -> Result<(), String> {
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

pub(super) fn delete_autostart_run_key() -> Result<(), String> {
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

pub(super) fn delete_autostart_task_if_registered() -> Result<(), String> {
    if is_autostart_task_registered() {
        let result = run_schtasks(&["/Delete", "/TN", AUTOSTART_TASK_NAME, "/F"])
            .map_err(|err| err.to_string())?;
        if !result.status.success() && is_autostart_task_registered() {
            return Err(format!("schtasks /Delete: {}", result.status));
        }
    }
    Ok(())
}

pub(super) fn has_legacy_run_autostart() -> Result<bool, String> {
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

