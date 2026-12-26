use super::*;

pub fn is_current_process_elevated() -> bool {
    use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut tok = windows::Win32::Foundation::HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            tok,
            TokenElevation,
            Some(&mut elev as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(tok);
        ok && elev.TokenIsElevated != 0
    }
}

pub fn is_window_elevated(hwnd: HWND) -> bool {
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, HANDLE};
    use windows::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel,
        TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::OpenProcessToken;
    if hwnd.0.is_null() {
        return false;
    }
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let h = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) => h,
            Err(_) => return GetLastError() == ERROR_ACCESS_DENIED,
        };
        let mut tok = HANDLE::default();
        if OpenProcessToken(h, TOKEN_QUERY, &mut tok).is_err() {
            let denied = GetLastError() == ERROR_ACCESS_DENIED;
            let _ = CloseHandle(h);
            return denied;
        }
        let _ = CloseHandle(h);
        let mut need_len = 0u32;
        let _ = GetTokenInformation(tok, TokenIntegrityLevel, None, 0, &mut need_len);
        if need_len == 0 {
            let _ = CloseHandle(tok);
            return false;
        }
        let mut buf = vec![0u64; (need_len as usize).div_ceil(8)];
        let buf_bytes = (buf.len() * 8) as u32;
        let ok = GetTokenInformation(
            tok,
            TokenIntegrityLevel,
            Some(buf.as_mut_ptr() as *mut _),
            buf_bytes,
            &mut need_len,
        )
        .is_ok();
        let _ = CloseHandle(tok);
        if !ok || (need_len as usize) < std::mem::size_of::<TOKEN_MANDATORY_LABEL>() {
            return false;
        }
        let label = &*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL);
        if label.Label.Sid.0.is_null() {
            return false;
        }
        let cnt = *GetSidSubAuthorityCount(label.Label.Sid);
        if cnt == 0 {
            return false;
        }
        let rid = *GetSidSubAuthority(label.Label.Sid, (cnt - 1) as u32);
        rid >= 0x3000
    }
}

pub(super) fn combine_handoff_flags(handoff_hwnd: HWND, extra_flags: &str) -> String {
    let extra = extra_flags.trim();
    if handoff_hwnd.0.is_null() {
        extra.to_string()
    } else if extra.is_empty() {
        format!("--handoff-hwnd {}", handoff_hwnd.0 as isize)
    } else {
        format!("{extra} --handoff-hwnd {}", handoff_hwnd.0 as isize)
    }
}

pub fn restart_as_admin() -> bool {
    restart_as_admin_with_flags("")
}

pub fn restart_as_admin_for_hwnd_with_flags(handoff_hwnd: HWND, extra_flags: &str) -> bool {
    restart_as_admin_with_flags(&combine_handoff_flags(handoff_hwnd, extra_flags))
}

pub fn restart_as_admin_for_handoff(
    handoff_hwnd: Option<HWND>,
    wait_pid: Option<u32>,
    extra_flags: &str,
) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let pid = wait_pid.unwrap_or_else(std::process::id);
    let combined = match handoff_hwnd {
        Some(h) if !h.0.is_null() => combine_handoff_flags(h, extra_flags),
        _ => extra_flags.trim().to_string(),
    };
    let arg_str = if combined.is_empty() {
        format!("--replace-existing --wait-pid {pid}")
    } else {
        format!("--replace-existing --wait-pid {pid} {combined}")
    };
    let op = to_wide("runas");
    let file = to_wide(&exe.to_string_lossy());
    let params = to_wide(&arg_str);
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

pub fn restart_as_admin_with_flags(extra_flags: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let extra = extra_flags.trim();
    let arg_str = if extra.is_empty() {
        format!("--replace-existing --wait-pid {}", std::process::id())
    } else {
        format!("--replace-existing --wait-pid {} {}", std::process::id(), extra)
    };
    let op = to_wide("runas");
    let file = to_wide(&exe.to_string_lossy());
    let params = to_wide(&arg_str);
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

pub fn restart_same_privilege() -> bool {
    restart_same_privilege_with_flags("")
}

pub fn restart_same_privilege_for_hwnd(handoff_hwnd: HWND) -> bool {
    restart_same_privilege_for_hwnd_with_flags(handoff_hwnd, "")
}

pub fn restart_same_privilege_for_hwnd_with_flags(handoff_hwnd: HWND, extra_flags: &str) -> bool {
    restart_same_privilege_with_flags(&combine_handoff_flags(handoff_hwnd, extra_flags))
}

pub fn restart_same_privilege_with_flags(extra_flags: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    launch_exe_same_privilege_with_flags(&exe, extra_flags)
}

pub fn launch_exe_same_privilege_for_hwnd_with_flags(
    exe: &Path,
    handoff_hwnd: HWND,
    extra_flags: &str,
) -> bool {
    launch_exe_same_privilege_with_flags(exe, &combine_handoff_flags(handoff_hwnd, extra_flags))
}

pub fn launch_exe_same_privilege_with_flags(exe: &Path, extra_flags: &str) -> bool {
    let extra = extra_flags.trim();
    let arg_str = if extra.is_empty() {
        format!("--replace-existing --wait-pid {}", std::process::id())
    } else {
        format!("--replace-existing --wait-pid {} {}", std::process::id(), extra)
    };
    let op = to_wide("open");
    let file = to_wide(&exe.to_string_lossy());
    let params = to_wide(&arg_str);
    let dir_wide = exe.parent().map(|p| to_wide(&p.to_string_lossy()));
    let dir_ptr = dir_wide
        .as_ref()
        .map(|w| PCWSTR(w.as_ptr()))
        .unwrap_or(PCWSTR::null());
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params.as_ptr()),
            dir_ptr,
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

pub fn launch_installer_same_privilege(installer: &Path, args: &str) -> bool {
    let op = to_wide("open");
    let file = to_wide(&installer.to_string_lossy());
    let params = to_wide(args);
    let dir_wide = installer.parent().map(|p| to_wide(&p.to_string_lossy()));
    let dir_ptr = dir_wide
        .as_ref()
        .map(|w| PCWSTR(w.as_ptr()))
        .unwrap_or(PCWSTR::null());
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params.as_ptr()),
            dir_ptr,
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

pub fn pick_update_exe_file(owner: HWND, zh: bool) -> Option<PathBuf> {
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let mut file_buf = [0u16; 520];
    let filter = to_wide(if zh {
        "Batten 可执行文件 (*.exe)\0*.exe\0所有文件 (*.*)\0*.*\0\0"
    } else {
        "Batten Executable (*.exe)\0*.exe\0All Files (*.*)\0*.*\0\0"
    });
    let title = to_wide(if zh {
        "选择 Batten 更新安装包 (.exe)"
    } else {
        "Select Batten Update Executable (.exe)"
    });
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut ofn).as_bool() } {
        let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let path = String::from_utf16_lossy(&file_buf[..len]);
        if !path.trim().is_empty() {
            return Some(PathBuf::from(path));
        }
    }
    None
}

pub fn pick_notif_sound_wav_file(owner: HWND, zh: bool) -> Option<PathBuf> {
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let mut file_buf = [0u16; 520];
    let filter = to_wide(if zh {
        "WAV 音频文件 (*.wav)\0*.wav\0所有文件 (*.*)\0*.*\0\0"
    } else {
        "WAV Audio (*.wav)\0*.wav\0All Files (*.*)\0*.*\0\0"
    });
    let title = to_wide(if zh {
        "选择自定义提示音 (.wav)"
    } else {
        "Select Custom Notification Sound (.wav)"
    });
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut ofn).as_bool() } {
        let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let path = String::from_utf16_lossy(&file_buf[..len]);
        if !path.trim().is_empty() {
            return Some(PathBuf::from(path));
        }
    }
    None
}

pub fn restart_as_standard_user() -> bool {
    restart_as_standard_user_with_flags("")
}

pub fn restart_as_standard_user_for_hwnd_with_flags(handoff_hwnd: HWND, extra_flags: &str) -> bool {
    restart_as_standard_user_with_flags(&combine_handoff_flags(handoff_hwnd, extra_flags))
}

pub(super) unsafe fn duplicate_primary_token_for_pid(pid: u32) -> Option<HANDLE> {
    use windows::Win32::Security::{TOKEN_DUPLICATE, TOKEN_QUERY};
    use windows::Win32::System::Threading::OpenProcessToken;

    #[link(name = "advapi32")]
    extern "system" {
        fn DuplicateTokenEx(
            hExistingToken: HANDLE,
            dwDesiredAccess: u32,
            lpTokenAttributes: *const std::ffi::c_void,
            ImpersonationLevel: i32,
            TokenType: i32,
            phNewToken: *mut HANDLE,
        ) -> BOOL;
    }

    if pid == 0 {
        return None;
    }
    let Ok(h_proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return None;
    };
    let mut h_tok = HANDLE::default();
    let tok_ok = OpenProcessToken(h_proc, TOKEN_DUPLICATE | TOKEN_QUERY, &mut h_tok).is_ok();
    let _ = CloseHandle(h_proc);
    if !tok_ok || h_tok.0.is_null() {
        return None;
    }
    let mut h_primary = HANDLE::default();
    // TOKEN_ASSIGN_PRIMARY | TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_SESSIONID
    let desired = 0x0001 | 0x0002 | 0x0008 | 0x0080 | 0x0100;
    let dup_ok = DuplicateTokenEx(
        h_tok,
        desired,
        std::ptr::null(),
        2, // SecurityImpersonation
        1, // TokenPrimary
        &mut h_primary,
    )
    .as_bool();
    let _ = CloseHandle(h_tok);
    if dup_ok && !h_primary.0.is_null() {
        Some(h_primary)
    } else {
        None
    }
}

pub(super) unsafe fn create_process_with_primary_token(primary_token: HANDLE, cmdline: &str) -> bool {
    use windows::Win32::System::Threading::{PROCESS_INFORMATION, STARTUPINFOW};

    #[link(name = "advapi32")]
    extern "system" {
        fn CreateProcessWithTokenW(
            hToken: HANDLE,
            dwLogonFlags: u32,
            lpApplicationName: PCWSTR,
            lpCommandLine: PWSTR,
            dwCreationFlags: u32,
            lpEnvironment: *const std::ffi::c_void,
            lpCurrentDirectory: PCWSTR,
            lpStartupInfo: *const STARTUPINFOW,
            lpProcessInformation: *mut PROCESS_INFORMATION,
        ) -> BOOL;
    }

    if primary_token.0.is_null() {
        return false;
    }
    let mut cmd = to_wide(cmdline);
    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    let ok = CreateProcessWithTokenW(
        primary_token,
        0,
        PCWSTR::null(),
        PWSTR(cmd.as_mut_ptr()),
        0,
        std::ptr::null(),
        PCWSTR::null(),
        &si,
        &mut pi,
    )
    .as_bool();
    if ok {
        if !pi.hThread.0.is_null() {
            let _ = CloseHandle(pi.hThread);
        }
        if !pi.hProcess.0.is_null() {
            let _ = CloseHandle(pi.hProcess);
        }
    }
    ok
}

pub fn restart_as_standard_user_with_flags(extra_flags: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    unsafe {
        let shell = GetShellWindow();
        if shell.0.is_null() {
            return false;
        }
        let mut shell_pid = 0u32;
        GetWindowThreadProcessId(shell, Some(&mut shell_pid));
        let Some(h_primary) = duplicate_primary_token_for_pid(shell_pid) else {
            return false;
        };
        let extra = extra_flags.trim();
        let arg_str = if extra.is_empty() {
            format!("\"{}\" --replace-existing --wait-pid {}", exe.display(), std::process::id())
        } else {
            format!(
                "\"{}\" --replace-existing --wait-pid {} {}",
                exe.display(),
                std::process::id(),
                extra
            )
        };
        let ok = create_process_with_primary_token(h_primary, &arg_str);
        let _ = CloseHandle(h_primary);
        ok
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileManagerOverride {
    pub exe_path: String,
    pub exe_key: String,
    pub display_name: String,
    pub home_args: Option<String>,
    pub folder_args: Option<String>,
}

pub(super) fn expand_percent_env_vars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if !var_name.is_empty() && !var_name.contains(['\\', '/', '"', ' ']) {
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
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Parses a Windows shell registry `command` value into `(exe_path, remaining_args)`.
pub fn parse_registry_command_line(raw: &str) -> Option<(String, Option<String>)> {
    let expanded = expand_percent_env_vars(raw.trim());
    let s = expanded.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(after_quote) = s.strip_prefix('"') {
        let close = after_quote.find('"')?;
        let exe = after_quote[..close].trim().to_string();
        if exe.is_empty() {
            return None;
        }
        let rem = after_quote[close + 1..].trim();
        let args = if rem.is_empty() {
            None
        } else {
            Some(rem.to_string())
        };
        return Some((exe, args));
    }
    let lower = s.to_ascii_lowercase();
    if let Some(exe_idx) = lower.find(".exe") {
        let split_at = exe_idx + 4;
        if s[split_at..].is_empty()
            || s[split_at..].chars().next().is_some_and(|c| c.is_whitespace())
        {
            let exe = s[..split_at].trim().to_string();
            let rem = s[split_at..].trim();
            let args = if rem.is_empty() {
                None
            } else {
                Some(rem.to_string())
            };
            return Some((exe, args));
        }
    }
    let (exe, rem) = match s.split_once(char::is_whitespace) {
        Some((e, r)) => (e.trim().to_string(), r.trim()),
        None => (s.to_string(), ""),
    };
    if exe.is_empty() {
        return None;
    }
    Some((
        exe,
        if rem.is_empty() {
            None
        } else {
            Some(rem.to_string())
        },
    ))
}

/// Expands a registry folder command template (e.g. `"%1"`, `%V`, `--open "%L"`) with `folder`.
pub fn expand_folder_command_args(template: Option<&str>, folder: &str) -> String {
    let quoted = format!("\"{folder}\"");
    let Some(raw) = template.map(str::trim).filter(|t| !t.is_empty()) else {
        return quoted;
    };
    let mut replaced = raw.to_string();
    let mut did_replace = false;
    for tok in ["\"%1\"", "\"%V\"", "\"%v\"", "\"%L\"", "\"%l\""] {
        if replaced.contains(tok) {
            replaced = replaced.replace(tok, &quoted);
            did_replace = true;
        }
    }
    for tok in ["%1", "%V", "%v", "%L", "%l"] {
        if replaced.contains(tok) {
            replaced = replaced.replace(tok, &quoted);
            did_replace = true;
        }
    }
    if did_replace {
        replaced
    } else {
        format!("{replaced} {quoted}")
    }
}

/// Checks whether `path` refers to the built-in Windows File Explorer shortcut or AUMID.
pub fn is_file_explorer_shortcut_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.eq_ignore_ascii_case("Microsoft.Windows.Explorer") {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.ends_with("\\file explorer.lnk")
        || lower == "file explorer.lnk"
        || trimmed.ends_with("\\文件资源管理器.lnk")
        || trimmed == "文件资源管理器.lnk"
}

pub(super) fn read_hkcu_default_sz(subkey: &str) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY, REG_EXPAND_SZ, REG_VALUE_TYPE};
    let sub_w = to_wide(subkey);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut val_type = REG_VALUE_TYPE::default();
        let mut bytes: u32 = 0;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR::null(),
            None,
            Some(&mut val_type),
            None,
            Some(&mut bytes),
        )
        .is_ok();
        let out = if ok
            && bytes >= 2
            && (val_type == REG_SZ || val_type == REG_EXPAND_SZ)
        {
            let mut buf = vec![0u16; (bytes as usize + 1) / 2 + 1];
            let mut sz = (buf.len() * 2) as u32;
            if RegQueryValueExW(
                hkey,
                PCWSTR::null(),
                None,
                Some(&mut val_type),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut sz),
            )
            .is_ok()
            {
                let u16_len = ((sz as usize) / 2).min(buf.len());
                let nul_end = buf[..u16_len]
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(u16_len);
                let s = String::from_utf16_lossy(&buf[..nul_end]).trim().to_string();
                if s.is_empty() {
                    None
                } else {
                    Some(s)
                }
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(hkey);
        out
    }
}

pub(super) fn is_third_party_file_manager_exe(exe_path: &str) -> bool {
    let p = Path::new(exe_path);
    if !p.is_file() {
        return false;
    }
    let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let lower = fname.to_ascii_lowercase();
    lower.ends_with(".exe")
        && !matches!(
            lower.as_str(),
            "explorer.exe"
                | "cmd.exe"
                | "rundll32.exe"
                | "conhost.exe"
                | "powershell.exe"
                | "pwsh.exe"
                | "wscript.exe"
        )
}

pub(super) fn capitalize_stem_display_name(exe_path: &str) -> String {
    let stem = Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Explorer");
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {
            format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
        }
        Some(_) => stem.to_string(),
        None => "Explorer".to_string(),
    }
}

/// Detects whether a third-party file manager (e.g. Arke, Files, DOpus, OneCommander)
/// has overridden File Explorer or `Folder\shell\open` under `HKCU\Software\Classes`.
pub fn detect_file_manager_override() -> Option<FileManagerOverride> {
    let clsid_cmd = read_hkcu_default_sz(
        "Software\\Classes\\CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\\shell\\opennewwindow\\command",
    )
    .or_else(|| {
        read_hkcu_default_sz(
            "Software\\Classes\\CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\\shell\\open\\command",
        )
    });
    let folder_cmd = read_hkcu_default_sz("Software\\Classes\\Folder\\shell\\open\\command")
        .or_else(|| read_hkcu_default_sz("Software\\Classes\\Directory\\shell\\open\\command"));

    let parsed_clsid = clsid_cmd
        .as_deref()
        .and_then(parse_registry_command_line)
        .filter(|(exe, _)| is_third_party_file_manager_exe(exe));
    let parsed_folder = folder_cmd
        .as_deref()
        .and_then(parse_registry_command_line)
        .filter(|(exe, _)| is_third_party_file_manager_exe(exe));

    let (exe_path, primary_args) = parsed_clsid.clone().or_else(|| parsed_folder.clone())?;
    let exe_key = Path::new(&exe_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("explorer.exe")
        .to_ascii_lowercase();
    let display_name = capitalize_stem_display_name(&exe_path);

    let has_folder_placeholder = |s: &str| {
        s.contains("%1")
            || s.contains("%V")
            || s.contains("%v")
            || s.contains("%L")
            || s.contains("%l")
    };
    let home_args = primary_args.filter(|a| !has_folder_placeholder(a));
    let folder_args = parsed_folder
        .filter(|(f_exe, _)| f_exe.eq_ignore_ascii_case(&exe_path))
        .and_then(|(_, f_args)| f_args)
        .or_else(|| Some("\"%1\"".to_string()));

    Some(FileManagerOverride {
        exe_path,
        exe_key,
        display_name,
        home_args,
        folder_args,
    })
}

pub(super) struct ComStaGuard(pub(super) bool);

impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

pub(crate) unsafe fn acquire_explorer_shell_dispatch_in_com() -> Option<IShellDispatch2> {
    use core::ffi::c_void;
    use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl};

    #[repr(C)]
    struct ShellBrowserVtbl {
        base: IUnknown_Vtbl,
        _get_window: usize,
        _context_sensitive_help: usize,
        _insert_menus_sb: usize,
        _set_menu_sb: usize,
        _remove_menus_sb: usize,
        _set_status_text_sb: usize,
        _enable_modeless_sb: usize,
        _translate_accelerator_sb: usize,
        _browse_object: usize,
        _get_view_state_stream: usize,
        _get_control_window: usize,
        _send_control_msg: usize,
        query_active_shell_view:
            unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
        _on_view_window_active: usize,
        _set_toolbar_items: usize,
    }

    #[repr(C)]
    struct ShellViewVtbl {
        base: IUnknown_Vtbl,
        _get_window: usize,
        _context_sensitive_help: usize,
        _translate_accelerator: usize,
        _enable_modeless: usize,
        _ui_activate: usize,
        _refresh: usize,
        _create_view_window: usize,
        _destroy_view_window: usize,
        _get_current_info: usize,
        _add_property_sheet_pages: usize,
        _save_view_state: usize,
        _select_item: usize,
        get_item_object:
            unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void) -> HRESULT,
    }

    const IID_ISHELLBROWSER: GUID = GUID::from_u128(0x000214e2_0000_0000_c000_000000000046);

    let shell_windows =
        CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()?;
    let empty = VARIANT::default();
    let mut desktop_hwnd = 0i32;
    let desktop_disp = shell_windows
        .FindWindowSW(
            &empty,
            &empty,
            SWC_DESKTOP,
            &mut desktop_hwnd,
            SWFO_NEEDDISPATCH,
        )
        .ok()?;
    let sp = desktop_disp.cast::<IServiceProvider>().ok()?;
    let mut browser_raw: *mut c_void = std::ptr::null_mut();
    let hr = (Interface::vtable(&sp).QueryService)(
        sp.as_raw(),
        &SID_STopLevelBrowser,
        &IID_ISHELLBROWSER,
        &mut browser_raw,
    );
    if hr.is_err() || browser_raw.is_null() {
        return None;
    }
    let browser = IUnknown::from_raw(browser_raw);

    let mut view_raw: *mut c_void = std::ptr::null_mut();
    let bvtbl = &*(*(browser.as_raw() as *const *const ShellBrowserVtbl));
    let hr = (bvtbl.query_active_shell_view)(browser.as_raw(), &mut view_raw);
    if hr.is_err() || view_raw.is_null() {
        return None;
    }
    let view = IUnknown::from_raw(view_raw);

    // IShellView::GetItemObject(SVGIO_BACKGROUND) requires IDispatch::IID on the desktop view;
    // requesting IShellFolderViewDual::IID directly returns E_NOINTERFACE.
    let mut view_disp_raw: *mut c_void = std::ptr::null_mut();
    let vvtbl = &*(*(view.as_raw() as *const *const ShellViewVtbl));
    let hr = (vvtbl.get_item_object)(
        view.as_raw(),
        SVGIO_BACKGROUND.0 as u32,
        &IDispatch::IID,
        &mut view_disp_raw,
    );
    if hr.is_err() || view_disp_raw.is_null() {
        return None;
    }
    let view_disp = IDispatch::from_raw(view_disp_raw);
    let view_dual: IShellFolderViewDual = view_disp.cast().ok()?;
    let app_disp = view_dual.Application().ok()?;
    app_disp.cast::<IShellDispatch2>().ok()
}

/// Executes a target via the desktop Explorer's `IShellDispatch2::ShellExecute`
/// so launched apps & COM verbs run cleanly at Medium IL with HKCU class visibility.
pub(super) fn shell_exec_via_explorer_with_show(
    target: &str,
    args: Option<&str>,
    dir: Option<&str>,
    verb: Option<&str>,
    show_cmd: i32,
) -> bool {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let com_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _com_guard = ComStaGuard(com_hr.is_ok());
        let Some(shell_disp) = acquire_explorer_shell_dispatch_in_com() else {
            return false;
        };
        let v_args = args.map(VARIANT::from).unwrap_or_default();
        let v_dir = dir.map(VARIANT::from).unwrap_or_default();
        let v_verb = verb.map(VARIANT::from).unwrap_or_default();
        let v_show = VARIANT::from(show_cmd);
        shell_disp
            .ShellExecute(&BSTR::from(target), &v_args, &v_dir, &v_verb, &v_show)
            .is_ok()
    }
}

pub fn shell_exec_via_explorer(
    target: &str,
    args: Option<&str>,
    dir: Option<&str>,
    verb: Option<&str>,
) -> bool {
    shell_exec_via_explorer_with_show(target, args, dir, verb, SW_SHOWNORMAL.0)
}

pub fn shell_exec_via_explorer_hidden(
    target: &str,
    args: Option<&str>,
    dir: Option<&str>,
    verb: Option<&str>,
) -> bool {
    shell_exec_via_explorer_with_show(target, args, dir, verb, SW_HIDE.0)
}

/// Launches the active file manager (third-party override if present, else File Explorer).
pub fn open_default_file_manager() -> bool {
    if let Some(ov) = detect_file_manager_override() {
        let dir = Path::new(&ov.exe_path)
            .parent()
            .filter(|p| p.is_dir())
            .map(|p| p.to_string_lossy().to_string());
        if (is_current_process_elevated()
            && shell_exec_via_explorer(
                &ov.exe_path,
                ov.home_args.as_deref(),
                dir.as_deref(),
                None,
            ))
            || try_shell_open_raw(&ov.exe_path, ov.home_args.as_deref())
        {
            return true;
        }
    }
    if is_current_process_elevated() && shell_exec_via_explorer("explorer.exe", None, None, None) {
        return true;
    }
    try_shell_open_raw("explorer.exe", None)
}

pub(crate) fn is_deelevatable_protocol_uri(target: &str) -> bool {
    let lower = target.trim().to_ascii_lowercase();
    lower.starts_with("ms-")
        || lower.starts_with("http://")
        || lower.starts_with("https://")
}

pub(crate) fn run_dialog_fallback_command() -> Option<(String, &'static str)> {
    let system_root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)?;
    let rundll32 = system_root.join("System32").join("rundll32.exe");
    let shell32 = system_root.join("System32").join("shell32.dll");
    if !rundll32.is_file() || !shell32.is_file() {
        return None;
    }
    // Invoke `shell32.dll,#61` (`RunFileDlg`) via rundll32 directly when Explorer COM is
    // unavailable so third-party `Folder\shell\open` overrides do not swallow `shell:::{...}`.
    Some((rundll32.to_string_lossy().into_owned(), "shell32.dll,#61"))
}

pub(crate) const EXPLORER_TRAY_CMD_FILE_RUN: usize = 401;

fn post_explorer_tray_command(cmd_id: usize) -> bool {
    let Some(tray_hwnd) = find_explorer_shell_tray() else {
        return false;
    };
    unsafe {
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(tray_hwnd, Some(&mut pid));
        if pid != 0 {
            let _ = AllowSetForegroundWindow(pid);
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        PostMessageW(tray_hwnd, WM_COMMAND, WPARAM(cmd_id), LPARAM(0)).is_ok()
    }
}

fn with_explorer_shell_dispatch<T: windows::core::Interface>(
    f: impl FnOnce(&T) -> bool,
) -> bool {
    if find_explorer_shell_tray().is_none() {
        return false;
    }
    unsafe {
        let com_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _com_guard = ComStaGuard(com_hr.is_ok());
        // Only use genuine out-of-proc Explorer COM; an in-proc CLSID_Shell fallback under
        // elevation returns S_OK without performing FileRun/ToggleDesktop.
        acquire_explorer_shell_dispatch_in_com()
            .and_then(|d| d.cast::<T>().ok())
            .is_some_and(|iface| f(&iface))
    }
}

/// Opens the native Windows Run (`Win+R`) dialog via Explorer tray `WM_COMMAND`,
/// falling back to Explorer COM (`IShellDispatch::FileRun`) or de-elevated `rundll32.exe shell32.dll,#61`.
pub fn shell_open_run_dialog() -> bool {
    if post_explorer_tray_command(EXPLORER_TRAY_CMD_FILE_RUN) {
        return true;
    }
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    if with_explorer_shell_dispatch::<IShellDispatch>(|d| unsafe { d.FileRun() }.is_ok()) {
        return true;
    }
    run_dialog_fallback_command()
        .is_some_and(|(exe, args)| shell_open_deelevated(&exe, Some(args)))
}

/// Toggles the desktop via Explorer COM (`IShellDispatch4::ToggleDesktop`), returning `false`
/// if Explorer's tray or COM interface is unavailable.
pub fn shell_toggle_desktop() -> bool {
    with_explorer_shell_dispatch::<IShellDispatch4>(|d4| unsafe { d4.ToggleDesktop() }.is_ok())
}

/// Launches a protocol URI (`ntqq-notification://...`, `ms-settings:...`, etc.) at Medium IL
/// via desktop Explorer when running elevated, falling back to `ShellExecuteW`.
pub fn shell_open_uri_deelevated(uri: &str) -> bool {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return false;
    }
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    if is_current_process_elevated()
        && (shell_exec_via_explorer(trimmed, None, None, Some("open"))
            || shell_exec_via_explorer(trimmed, None, None, None))
    {
        return true;
    }
    try_shell_open_raw(trimmed, None)
}

/// Launches `target` at Medium IL via Explorer when elevated, falling back to `ShellExecuteW`.
pub fn shell_open_deelevated(target: &str, args: Option<&str>) -> bool {
    shell_open_deelevated_in_dir(target, args, None)
}

/// Launches `target` in an optional `working_dir` at Medium IL via Explorer when elevated, falling back to `ShellExecuteW`.
pub fn shell_open_deelevated_in_dir(
    target: &str,
    args: Option<&str>,
    working_dir: Option<&str>,
) -> bool {
    shell_open_deelevated_in_dir_with_show(target, args, working_dir, false)
}

/// Launches `target` hidden (`SW_HIDE`) in an optional `working_dir` at Medium IL via Explorer when elevated,
/// falling back to `ShellExecuteW`. Intended for background helper daemons (e.g. IME watchdogs/servers).
pub fn shell_open_deelevated_hidden(
    target: &str,
    args: Option<&str>,
    working_dir: Option<&str>,
) -> bool {
    shell_open_deelevated_in_dir_with_show(target, args, working_dir, true)
}

pub(super) fn shell_open_deelevated_in_dir_with_show(
    target: &str,
    args: Option<&str>,
    working_dir: Option<&str>,
    hidden: bool,
) -> bool {
    if !hidden && args.is_none() && is_file_explorer_shortcut_path(target) {
        return open_default_file_manager();
    }
    let resolved_dir = working_dir
        .map(str::trim)
        .filter(|d| !d.is_empty() && Path::new(d).is_dir())
        .map(str::to_string)
        .or_else(|| {
            Path::new(target)
                .parent()
                .filter(|p| p.is_dir())
                .map(|p| p.to_string_lossy().to_string())
        });
    let lower = target.to_ascii_lowercase();
    if is_current_process_elevated() && !target.contains("://") && !lower.starts_with("ms-") {
        let ok = if hidden {
            shell_exec_via_explorer_hidden(target, args, resolved_dir.as_deref(), None)
        } else {
            shell_exec_via_explorer(target, args, resolved_dir.as_deref(), None)
        };
        if ok {
            return true;
        }
    }
    try_shell_open_raw_in_dir_with_show(
        target,
        args,
        resolved_dir.as_deref(),
        if hidden { SW_HIDE } else { SW_SHOWNORMAL },
    )
}

pub(super) fn try_shell_open_raw(target: &str, args: Option<&str>) -> bool {
    let dir = Path::new(target)
        .parent()
        .filter(|p| p.is_dir())
        .map(|p| p.to_string_lossy().to_string());
    try_shell_open_raw_in_dir(target, args, dir.as_deref())
}

pub(super) fn try_shell_open_raw_in_dir(
    target: &str,
    args: Option<&str>,
    working_dir: Option<&str>,
) -> bool {
    try_shell_open_raw_in_dir_with_show(target, args, working_dir, SW_SHOWNORMAL)
}

pub(super) fn try_shell_open_raw_in_dir_with_show(
    target: &str,
    args: Option<&str>,
    working_dir: Option<&str>,
    show_cmd: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD,
) -> bool {
    let op = to_wide("open");
    let file = to_wide(target);
    let params = args.map(to_wide);
    let dir = working_dir
        .map(str::trim)
        .filter(|d| !d.is_empty() && Path::new(d).is_dir())
        .map(to_wide);
    unsafe {
        if show_cmd != SW_HIDE {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
        }
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            params.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            dir.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            show_cmd,
        );
        (res.0 as isize) > 32
    }
}

pub fn try_shell_open(target: &str, args: Option<&str>) -> bool {
    if args.is_none() && is_file_explorer_shortcut_path(target) {
        return open_default_file_manager();
    }
    if args.is_none() && is_deelevatable_protocol_uri(target) {
        return shell_open_uri_deelevated(target);
    }
    try_shell_open_raw(target, args)
}

pub fn shell_open(target: &str, args: Option<&str>) {
    let _ = try_shell_open(target, args);
}

pub fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    use windows::Win32::Foundation::{GlobalFree, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_UNICODETEXT_U32: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return false;
        }
        if EmptyClipboard().is_err() {
            let _ = CloseClipboard();
            return false;
        }
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hmem);
        let ok = SetClipboardData(CF_UNICODETEXT_U32, HANDLE(hmem.0)).is_ok();
        if !ok {
            let _ = GlobalFree(HGLOBAL(hmem.0));
        }
        let _ = CloseClipboard();
        ok
    }
}

pub fn read_text_from_clipboard(hwnd: HWND) -> Option<String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT_U32: u32 = 13;
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return None;
        }
        let result = (|| {
            let hdata = GetClipboardData(CF_UNICODETEXT_U32).ok()?;
            if hdata.0.is_null() {
                return None;
            }
            let hmem = HGLOBAL(hdata.0);
            let byte_sz = GlobalSize(hmem);
            let max_u16 = (byte_sz / std::mem::size_of::<u16>()).clamp(1, 4096);
            let ptr = GlobalLock(hmem) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let slice = std::slice::from_raw_parts(ptr, max_u16);
            let len = slice.iter().position(|&c| c == 0).unwrap_or(max_u16);
            let text = String::from_utf16_lossy(&slice[..len]);
            let _ = GlobalUnlock(hmem);
            Some(text)
        })();
        let _ = CloseClipboard();
        result
    }
}

pub fn shell_open_folder(folder: &Path) {
    let folder_str = folder.to_string_lossy().to_string();
    if is_current_process_elevated()
        && shell_exec_via_explorer(&folder_str, None, None, Some("open"))
    {
        return;
    }
    if let Some(ov) = detect_file_manager_override() {
        let expanded = expand_folder_command_args(ov.folder_args.as_deref(), &folder_str);
        let dir = Path::new(&ov.exe_path)
            .parent()
            .filter(|p| p.is_dir())
            .map(|p| p.to_string_lossy().to_string());
        if is_current_process_elevated()
            && shell_exec_via_explorer(&ov.exe_path, Some(&expanded), dir.as_deref(), None)
        {
            return;
        }
        if try_shell_open_raw(&ov.exe_path, Some(&expanded)) {
            return;
        }
    }
    shell_open(&folder_str, None);
}

pub fn shell_reveal_in_file_manager(path: &Path) {
    if path.to_string_lossy().starts_with("appsfolder:") {
        shell_open_deelevated("explorer.exe", Some("shell:AppsFolder"));
        return;
    }
    if path.is_dir() {
        shell_open_folder(path);
        return;
    }
    if detect_file_manager_override().is_none() && path.exists() {
        let arg = format!("/select,\"{}\"", path.to_string_lossy());
        if is_current_process_elevated()
            && shell_exec_via_explorer("explorer.exe", Some(&arg), None, None)
        {
            return;
        }
        if try_shell_open_raw("explorer.exe", Some(&arg)) {
            return;
        }
    }
    if let Some(parent) = path.parent() {
        if parent.is_dir() {
            shell_open_folder(parent);
            return;
        }
    }
    shell_open(&path.to_string_lossy(), None);
}

pub fn shell_run_as_admin(target: &str) -> bool {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("appsfolder:") {
        return shell_activate_aumid(trimmed);
    }
    let op = to_wide("runas");
    let file = to_wide(trimmed);
    let dir = Path::new(trimmed)
        .parent()
        .filter(|p| p.is_dir())
        .map(|p| to_wide(&p.to_string_lossy()));
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            dir.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}

pub fn shell_show_properties(path: &Path) -> bool {
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW};
    let path_str = path.to_string_lossy();
    if path_str.trim().is_empty() {
        return false;
    }
    let verb = to_wide("properties");
    let file = to_wide(path_str.as_ref());
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let com_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _com_guard = ComStaGuard(com_hr.is_ok());
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_INVOKEIDLIST,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut sei).is_ok()
    }
}

pub fn shell_activate_aumid(aumid_or_prefixed: &str) -> bool {
    shell_activate_aumid_with_args(aumid_or_prefixed, None)
}

pub fn shell_activate_aumid_with_args(aumid_or_prefixed: &str, args: Option<&str>) -> bool {
    use windows::Win32::System::Com::CLSCTX_LOCAL_SERVER;
    use windows::Win32::UI::Shell::{
        ApplicationActivationManager, IApplicationActivationManager, AO_NONE,
    };
    let aumid = aumid_or_prefixed
        .trim()
        .strip_prefix("appsfolder:")
        .unwrap_or(aumid_or_prefixed.trim());
    if aumid.is_empty() {
        return false;
    }
    let trimmed_args = args.map(str::trim).filter(|s| !s.is_empty());
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let com_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _com_guard = ComStaGuard(com_hr.is_ok());
        if let Ok(mgr) = CoCreateInstance::<_, IApplicationActivationManager>(
            &ApplicationActivationManager,
            None,
            CLSCTX_LOCAL_SERVER,
        ) {
            let aumid_w = to_wide(aumid);
            let args_w = trimmed_args.map(to_wide);
            let args_ptr = args_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
            if mgr
                .ActivateApplication(PCWSTR(aumid_w.as_ptr()), args_ptr, AO_NONE)
                .is_ok()
            {
                return true;
            }
        }
    }
    let arg = format!("shell:AppsFolder\\{aumid}");
    shell_open_deelevated("explorer.exe", Some(&arg))
}

pub fn launch_app_or_shortcut(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("appsfolder:") {
        return shell_activate_aumid(trimmed);
    }
    shell_open_deelevated(trimmed, None)
}

pub(super) fn current_user_sid_string() -> Option<String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{
        GetTokenInformation, TokenUser, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return None;
        }
        let mut buf =
            [0u64; (std::mem::size_of::<TOKEN_USER>() + SECURITY_MAX_SID_SIZE as usize).div_ceil(8)];
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            std::mem::size_of_val(&buf) as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        if !ok || (ret_len as usize) < std::mem::size_of::<TOKEN_USER>() {
            return None;
        }
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_pw = PWSTR::null();
        if ConvertSidToStringSidW(tu.User.Sid, &mut sid_pw).is_err() || sid_pw.0.is_null() {
            return None;
        }
        let s = sid_pw.to_string().ok();
        let _ = LocalFree(HLOCAL(sid_pw.0.cast()));
        s
    }
}

pub fn find_user_account_picture_path() -> Option<PathBuf> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    if let Some(sid) = current_user_sid_string() {
        let subkey = format!(
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AccountPicture\\Users\\{sid}"
        );
        let sub_w = to_wide(&subkey);
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey)
                .is_ok()
            {
                for val_name in ["Image96", "Image192", "Image208", "Image48", "Image40"] {
                    let vn_w = to_wide(val_name);
                    let mut buf = [0u16; 520];
                    let mut bytes = (buf.len() * 2) as u32;
                    if RegGetValueW(
                        hkey,
                        None,
                        PCWSTR(vn_w.as_ptr()),
                        RRF_RT_REG_SZ,
                        None,
                        Some(buf.as_mut_ptr().cast()),
                        Some(&mut bytes),
                    )
                    .is_ok()
                    {
                        let n = (bytes as usize / 2).saturating_sub(1).min(buf.len());
                        let p = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
                        if p.is_file() {
                            let _ = RegCloseKey(hkey);
                            return Some(p);
                        }
                    }
                }
                let _ = RegCloseKey(hkey);
            }
        }
    }
    if let Some(pd) = std::env::var_os("ProgramData").map(PathBuf::from) {
        let dir = pd.join("Microsoft").join("User Account Pictures");
        for file in ["user-192.png", "user-48.png", "user.png"] {
            let p = dir.join(file);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}
