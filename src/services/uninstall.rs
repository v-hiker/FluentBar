use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_DWORD, REG_EXPAND_SZ,
    REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK,
    MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, SW_SHOWNORMAL,
};

use crate::i18n::Lang;
use crate::native::{shell_open_uri_deelevated, to_wide};
use crate::services::indexer::IndexStore;
use crate::taskbar::{resolve_lnk_args_and_aumid, resolve_lnk_target};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct AppUninstallTarget {
    pub display_name: String,
    pub path: Option<PathBuf>,
    pub exe_path: Option<PathBuf>,
    pub aumid: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct UninstallRegEntry {
    pub display_name: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub install_location: String,
    pub display_icon: String,
    pub windows_installer: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct UninstallClues {
    pub display_name: String,
    pub exe_path: Option<String>,
    pub exe_dirs: Vec<String>,
    pub exe_stem: Option<String>,
}

struct ComAptGuard(bool);

impl Drop for ComAptGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

pub fn extract_validated_pfn(aumid: &str) -> Option<String> {
    let family = aumid.split_once('!')?.0.trim();
    if family.is_empty() || family.len() > 128 || !family.contains('_') {
        return None;
    }
    if family
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        Some(family.to_string())
    } else {
        None
    }
}

pub fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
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
            return out;
        }
    }
    out.push_str(rest);
    out
}

pub fn strip_icon_index(raw: &str) -> &str {
    let t = raw.trim();
    if let Some((head, tail)) = t.rsplit_once(',') {
        let tail_t = tail.trim();
        if !tail_t.is_empty()
            && tail_t
                .strip_prefix('-')
                .unwrap_or(tail_t)
                .chars()
                .all(|c| c.is_ascii_digit())
        {
            return head.trim();
        }
    }
    t
}

pub fn normalize_win_path(raw: &str) -> String {
    let expanded = expand_env_vars(raw.trim());
    let mut s = expanded.trim().trim_matches('"').trim().replace('/', "\\");
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s.to_lowercase()
}

pub fn is_generic_install_dir(norm_dir: &str) -> bool {
    if norm_dir.is_empty() || norm_dir.len() <= 3 {
        return true;
    }
    let trimmed = norm_dir.trim_end_matches('\\');
    let suffix = if trimmed.len() >= 3 && trimmed.as_bytes()[1] == b':' {
        &trimmed[2..]
    } else {
        trimmed
    };
    if matches!(
        suffix,
        "\\program files"
            | "\\program files (x86)"
            | "\\windows"
            | "\\windows\\system32"
            | "\\windows\\syswow64"
            | "\\programdata"
            | "\\users"
    ) {
        return true;
    }
    if suffix.starts_with("\\users\\") {
        let rel = &suffix["\\users\\".len()..];
        if !rel.contains('\\') {
            return true;
        }
        if let Some((_, sub)) = rel.split_once('\\') {
            return matches!(
                sub,
                "appdata"
                    | "appdata\\local"
                    | "appdata\\roaming"
                    | "appdata\\local\\programs"
                    | "desktop"
                    | "downloads"
                    | "documents"
            );
        }
    }
    false
}

fn normalize_msi_args(program: &str, args: &str) -> String {
    let fname = Path::new(program)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if fname != "msiexec.exe" && fname != "msiexec" {
        return args.trim().to_string();
    }

    let mut out = String::with_capacity(args.len() + 2);
    let mut i = 0usize;
    let bytes = args.as_bytes();
    while i < bytes.len() {
        let at_tok_start = i == 0 || bytes[i - 1].is_ascii_whitespace();
        if at_tok_start
            && (bytes[i] == b'/' || bytes[i] == b'-')
            && i + 1 < bytes.len()
            && bytes[i + 1].eq_ignore_ascii_case(&b'i')
        {
            let next = bytes.get(i + 2).copied();
            if next.is_none()
                || next.is_some_and(|c| c.is_ascii_whitespace() || c == b'{' || c == b':')
            {
                out.push('/');
                out.push('X');
                i += 2;
                continue;
            }
        }
        let ch = args[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out.trim().to_string()
}

pub fn parse_uninstall_command(raw: &str) -> Option<(String, String)> {
    let expanded = expand_env_vars(raw);
    let trimmed = expanded.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (program, args_raw) = if let Some(after_quote) = trimmed.strip_prefix('"') {
        let end_q = after_quote.find('"')?;
        let prog = after_quote[..end_q].trim();
        let rest = after_quote[end_q + 1..].trim();
        (prog.to_string(), rest.to_string())
    } else {
        let lower = trimmed.to_ascii_lowercase();
        let mut ext_candidates: Vec<usize> = Vec::new();
        for ext in [".exe", ".msi", ".bat", ".cmd"] {
            let mut search_from = 0usize;
            while let Some(rel) = lower[search_from..].find(ext) {
                let end = search_from + rel + ext.len();
                let next_ok = trimmed
                    .as_bytes()
                    .get(end)
                    .is_none_or(|b| b.is_ascii_whitespace());
                if next_ok {
                    ext_candidates.push(end);
                }
                search_from = end;
            }
        }
        ext_candidates.sort_unstable();
        if let Some(split_at) = ext_candidates
            .iter()
            .copied()
            .find(|&idx| Path::new(trimmed[..idx].trim()).exists())
            .or_else(|| ext_candidates.first().copied())
        {
            (
                trimmed[..split_at].trim().to_string(),
                trimmed[split_at..].trim().to_string(),
            )
        } else if let Some((head, tail)) = trimmed.split_once(char::is_whitespace) {
            (head.trim().to_string(), tail.trim().to_string())
        } else {
            (trimmed.to_string(), String::new())
        }
    };

    if program.is_empty() {
        return None;
    }
    let normalized_args = normalize_msi_args(&program, &args_raw);
    Some((program, normalized_args))
}

fn normalize_display_name(raw: &str) -> String {
    let lower = raw.trim().to_lowercase();
    let stripped = lower
        .trim_end_matches("(x64)")
        .trim_end_matches("(x86)")
        .trim_end_matches("(64-bit)")
        .trim_end_matches("(32-bit)")
        .trim();
    stripped.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_generic_exe_stem(stem: &str) -> bool {
    matches!(
        stem,
        "app"
            | "main"
            | "launcher"
            | "client"
            | "update"
            | "updater"
            | "setup"
            | "run"
            | "start"
            | "bin"
            | "host"
            | "helper"
            | "index"
    )
}

pub(crate) fn build_uninstall_clues(target: &AppUninstallTarget) -> UninstallClues {
    let exe_norm = target
        .exe_path
        .as_ref()
        .map(|p| normalize_win_path(&p.to_string_lossy()))
        .filter(|s| !s.is_empty());

    let mut exe_dirs = Vec::new();
    let mut exe_stem = None;
    if let Some(ref ep) = exe_norm {
        let p = Path::new(ep);
        exe_stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase());
        if let Some(parent) = p.parent() {
            let parent_norm = normalize_win_path(&parent.to_string_lossy());
            if !parent_norm.is_empty() && !is_generic_install_dir(&parent_norm) {
                exe_dirs.push(parent_norm.clone());
                let leaf = parent
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if leaf == "bin" || leaf == "app" || leaf.starts_with("app-") {
                    if let Some(grand) = parent.parent() {
                        let grand_norm = normalize_win_path(&grand.to_string_lossy());
                        if !grand_norm.is_empty() && !is_generic_install_dir(&grand_norm) {
                            exe_dirs.push(grand_norm);
                        }
                    }
                }
            }
        }
    }

    UninstallClues {
        display_name: target.display_name.clone(),
        exe_path: exe_norm,
        exe_dirs,
        exe_stem,
    }
}

pub(crate) fn score_uninstall_entry(entry: &UninstallRegEntry, clues: &UninstallClues) -> i32 {
    let mut score = 0i32;
    let icon_norm = normalize_win_path(strip_icon_index(&entry.display_icon));
    let install_loc_norm = normalize_win_path(&entry.install_location);
    let raw_cmd = if !entry.uninstall_string.trim().is_empty() {
        &entry.uninstall_string
    } else {
        &entry.quiet_uninstall_string
    };
    let parsed_uninst_dir = parse_uninstall_command(raw_cmd).and_then(|(prog, _)| {
        let norm_prog = normalize_win_path(&prog);
        Path::new(&norm_prog)
            .parent()
            .map(|p| normalize_win_path(&p.to_string_lossy()))
            .filter(|d| !d.is_empty() && !is_generic_install_dir(d))
    });

    if let Some(ref exe) = clues.exe_path {
        if !icon_norm.is_empty() && icon_norm == *exe {
            score += 120;
        }
        if !install_loc_norm.is_empty() && !is_generic_install_dir(&install_loc_norm) {
            let prefix = format!("{install_loc_norm}\\");
            if exe == &install_loc_norm || exe.starts_with(&prefix) {
                score += 100;
            }
        }
        if let Some(ref ud) = parsed_uninst_dir {
            let ud_prefix = format!("{ud}\\");
            if exe.starts_with(&ud_prefix) || clues.exe_dirs.iter().any(|d| d == ud) {
                score += 90;
            }
        }
    }

    let entry_name = normalize_display_name(&entry.display_name);
    let clue_name = normalize_display_name(&clues.display_name);
    if !entry_name.is_empty() && !clue_name.is_empty() {
        if entry_name == clue_name {
            score += 80;
        } else if clue_name.len() >= 3
            && (entry_name.starts_with(&format!("{clue_name} "))
                || entry_name.starts_with(&format!("{clue_name}-"))
                || clue_name.starts_with(&format!("{entry_name} "))
                || clue_name.starts_with(&format!("{entry_name}-")))
        {
            score += 55;
        }
    }

    if let Some(ref stem) = clues.exe_stem {
        if stem.len() >= 4 && !is_generic_exe_stem(stem) {
            let icon_stem = Path::new(&icon_norm)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase());
            let name_matches_stem = entry_name
                .split(|c: char| !c.is_alphanumeric())
                .any(|tok| tok == stem);
            if icon_stem.as_deref() == Some(stem.as_str()) || name_matches_stem {
                score += 35;
            }
        }
    }

    score
}

pub(crate) fn select_best_uninstall_entry<'a>(
    entries: &'a [UninstallRegEntry],
    clues: &UninstallClues,
) -> Option<&'a UninstallRegEntry> {
    let mut scored: Vec<(i32, &'a UninstallRegEntry)> = entries
        .iter()
        .filter(|e| {
            !e.display_name.trim().is_empty()
                && (!e.uninstall_string.trim().is_empty()
                    || !e.quiet_uninstall_string.trim().is_empty())
        })
        .map(|e| (score_uninstall_entry(e, clues), e))
        .filter(|(s, _)| *s >= 80)
        .collect();

    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.windows_installer.cmp(&a.1.windows_installer))
            .then_with(|| a.1.display_name.len().cmp(&b.1.display_name.len()))
    });

    let (top_score, top_entry) = scored.first().copied()?;
    if let Some((second_score, second_entry)) = scored.get(1).copied() {
        let cmd1 = if !top_entry.uninstall_string.trim().is_empty() {
            top_entry.uninstall_string.trim()
        } else {
            top_entry.quiet_uninstall_string.trim()
        };
        let cmd2 = if !second_entry.uninstall_string.trim().is_empty() {
            second_entry.uninstall_string.trim()
        } else {
            second_entry.quiet_uninstall_string.trim()
        };
        if !cmd1.eq_ignore_ascii_case(cmd2) && top_score < 100 && (top_score - second_score) < 15 {
            return None;
        }
    }
    Some(top_entry)
}

unsafe fn read_reg_string(hkey: HKEY, val_name: &str) -> Option<String> {
    let val_w = to_wide(val_name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let res = RegQueryValueExW(hkey, PCWSTR(val_w.as_ptr()), None, Some(&mut ty), None, Some(&mut size));
    if res.is_err() || size == 0 || (ty != REG_SZ && ty != REG_EXPAND_SZ) {
        return None;
    }
    let mut buf = vec![0u16; (size as usize / 2) + 2];
    let mut actual = (buf.len() * 2) as u32;
    if RegQueryValueExW(
        hkey,
        PCWSTR(val_w.as_ptr()),
        None,
        Some(&mut ty),
        Some(buf.as_mut_ptr().cast()),
        Some(&mut actual),
    )
    .is_err()
    {
        return None;
    }
    let words = (actual as usize / 2).min(buf.len());
    let end = buf[..words].iter().position(|&c| c == 0).unwrap_or(words);
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

unsafe fn read_reg_dword(hkey: HKEY, val_name: &str) -> Option<u32> {
    let val_w = to_wide(val_name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut data = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let res = RegQueryValueExW(
        hkey,
        PCWSTR(val_w.as_ptr()),
        None,
        Some(&mut ty),
        Some((&mut data as *mut u32).cast()),
        Some(&mut size),
    );
    if res.is_ok() && ty == REG_DWORD {
        Some(data)
    } else {
        None
    }
}

fn scan_uninstall_hive(root: HKEY, subkey: &str, access: REG_SAM_FLAGS, out: &mut Vec<UninstallRegEntry>) {
    let root_w = to_wide(subkey);
    unsafe {
        let mut hroot = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(root_w.as_ptr()), 0, access, &mut hroot).is_err() {
            return;
        }
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 260];
            let mut name_len = name_buf.len() as u32;
            let res = RegEnumKeyExW(
                hroot,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if res.is_err() {
                break;
            }
            idx += 1;
            let child = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let child_w = to_wide(&child);
            let mut hsub = HKEY::default();
            if RegOpenKeyExW(hroot, PCWSTR(child_w.as_ptr()), 0, access, &mut hsub).is_err() {
                continue;
            }
            let sys_comp = read_reg_dword(hsub, "SystemComponent").unwrap_or(0) == 1;
            let no_remove = read_reg_dword(hsub, "NoRemove").unwrap_or(0) == 1;
            let has_parent = read_reg_string(hsub, "ParentKeyName").is_some();
            if !sys_comp && !no_remove && !has_parent {
                let display_name = read_reg_string(hsub, "DisplayName").unwrap_or_default();
                let uninstall_string = read_reg_string(hsub, "UninstallString").unwrap_or_default();
                let quiet_uninstall_string =
                    read_reg_string(hsub, "QuietUninstallString").unwrap_or_default();
                if !display_name.is_empty()
                    && (!uninstall_string.is_empty() || !quiet_uninstall_string.is_empty())
                {
                    out.push(UninstallRegEntry {
                        display_name,
                        uninstall_string,
                        quiet_uninstall_string,
                        install_location: read_reg_string(hsub, "InstallLocation")
                            .unwrap_or_default(),
                        display_icon: read_reg_string(hsub, "DisplayIcon").unwrap_or_default(),
                        windows_installer: read_reg_dword(hsub, "WindowsInstaller").unwrap_or(0)
                            == 1,
                    });
                }
            }
            let _ = RegCloseKey(hsub);
        }
        let _ = RegCloseKey(hroot);
    }
}

pub(crate) fn scan_uninstall_registry() -> Vec<UninstallRegEntry> {
    const SUB: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut entries = Vec::new();
    scan_uninstall_hive(HKEY_LOCAL_MACHINE, SUB, KEY_READ | KEY_WOW64_64KEY, &mut entries);
    scan_uninstall_hive(HKEY_LOCAL_MACHINE, SUB, KEY_READ | KEY_WOW64_32KEY, &mut entries);
    scan_uninstall_hive(HKEY_CURRENT_USER, SUB, KEY_READ, &mut entries);
    entries
}

fn confirm_yes_no(title: &str, body: &str, warning: bool) -> bool {
    let title_w = to_wide(title);
    let body_w = to_wide(body);
    let icon = if warning { MB_ICONWARNING } else { MB_ICONINFORMATION };
    let res = unsafe {
        MessageBoxW(
            HWND::default(),
            PCWSTR(body_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_YESNO | icon | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND,
        )
    };
    res == IDYES
}

fn show_info_ok(title: &str, body: &str) {
    let title_w = to_wide(title);
    let body_w = to_wide(body);
    unsafe {
        let _ = MessageBoxW(
            HWND::default(),
            PCWSTR(body_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND,
        );
    }
}

fn prompt_open_settings_fallback(title: &str, body: &str, error: bool) {
    let title_w = to_wide(title);
    let body_w = to_wide(body);
    let icon = if error { MB_ICONERROR } else { MB_ICONINFORMATION };
    let res = unsafe {
        MessageBoxW(
            HWND::default(),
            PCWSTR(body_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_YESNO | icon | MB_TOPMOST | MB_SETFOREGROUND,
        )
    };
    if res == IDYES {
        let _ = shell_open_uri_deelevated("ms-settings:appsfeatures");
    }
}

enum UwpRemoveResult {
    Removed,
    NotFound,
    NonRemovable,
    Failed(String),
}

fn uninstall_uwp_package(pfn: &str) -> UwpRemoveResult {
    let ps_exe = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .map(|r| r.join("System32\\WindowsPowerShell\\v1.0\\powershell.exe"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("powershell.exe"));

    const SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
$pfn = $env:FLUENTBAR_UNINSTALL_PFN
$pkgs = @(Get-AppxPackage | Where-Object { $_.PackageFamilyName -ieq $pfn })
if ($pkgs.Count -eq 0) { exit 2 }
if ($pkgs | Where-Object { $_.NonRemovable }) { exit 3 }
foreach ($p in $pkgs) { Remove-AppxPackage -Package $p.PackageFullName -ErrorAction Stop }
exit 0"#;

    let mut cmd = Command::new(ps_exe);
    cmd.creation_flags(CREATE_NO_WINDOW)
        .env("FLUENTBAR_UNINSTALL_PFN", pfn)
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", SCRIPT]);

    match cmd.output() {
        Ok(out) => match out.status.code() {
            Some(0) => UwpRemoveResult::Removed,
            Some(2) => UwpRemoveResult::NotFound,
            Some(3) => UwpRemoveResult::NonRemovable,
            code => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let msg = if !err.is_empty() {
                    err
                } else {
                    format!("exit code {:?}", code)
                };
                UwpRemoveResult::Failed(msg)
            }
        },
        Err(e) => UwpRemoveResult::Failed(e.to_string()),
    }
}

pub fn launch_app_uninstall(
    mut target: AppUninstallTarget,
    lang: Lang,
    index: Arc<Mutex<IndexStore>>,
    notify_hwnd: HWND,
) {
    let notify_raw = notify_hwnd.0 as isize;
    std::thread::Builder::new()
        .name("fluentbar-uninstall".into())
        .spawn(move || {
            let _com = ComAptGuard(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() });
            let notify = HWND(notify_raw as *mut _);
            let is_zh = lang == Lang::ZhCn;

            if let Some(ref p) = target.path {
                let p_str = p.to_string_lossy();
                if let Some(aumid) = p_str.strip_prefix("appsfolder:") {
                    if target.aumid.is_none() {
                        target.aumid = Some(aumid.to_string());
                    }
                } else if p
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                {
                    if target.exe_path.is_none() {
                        if let Some(resolved) = resolve_lnk_target(p) {
                            let rp = PathBuf::from(expand_env_vars(&resolved));
                            target.exe_path = Some(rp);
                        }
                    }
                    if target.aumid.is_none() {
                        let (_, aumid) = resolve_lnk_args_and_aumid(p);
                        target.aumid = aumid;
                    }
                } else if target.exe_path.is_none() {
                    target.exe_path = Some(p.clone());
                }
            }

            if let Some(ref aumid) = target.aumid {
                if let Some(pfn) = extract_validated_pfn(aumid) {
                    let title = if is_zh { "卸载应用" } else { "Uninstall App" };
                    let body = if is_zh {
                        format!(
                            "确定要直接卸载“{}”吗？\n\n此 Windows 应用及其本地数据将被移除。",
                            target.display_name
                        )
                    } else {
                        format!(
                            "Uninstall \"{}\" directly?\n\nThis Windows app and its local app data will be removed.",
                            target.display_name
                        )
                    };
                    if !confirm_yes_no(title, &body, true) {
                        return;
                    }
                    match uninstall_uwp_package(&pfn) {
                        UwpRemoveResult::Removed => {
                            IndexStore::trigger_apps_refresh(&index, Some(notify));
                            return;
                        }
                        UwpRemoveResult::NonRemovable => {
                            let msg = if is_zh {
                                format!("“{}”为 Windows 系统核心应用，系统不允许直接卸载。", target.display_name)
                            } else {
                                format!("\"{}\" is a protected Windows system app and cannot be uninstalled.", target.display_name)
                            };
                            show_info_ok(title, &msg);
                            return;
                        }
                        UwpRemoveResult::NotFound => {
                            // Fall through to Win32 Uninstall registry lookup if package wasn't found via Appx
                        }
                        UwpRemoveResult::Failed(err) => {
                            let msg = if is_zh {
                                format!(
                                    "无法直接卸载“{}”：\n{}\n\n是否打开 Windows「已安装的应用」设置进行管理？",
                                    target.display_name, err
                                )
                            } else {
                                format!(
                                    "Failed to uninstall \"{}\":\n{}\n\nOpen Windows Installed Apps settings instead?",
                                    target.display_name, err
                                )
                            };
                            prompt_open_settings_fallback(title, &msg, true);
                            return;
                        }
                    }
                }
            }

            let clues = build_uninstall_clues(&target);
            let entries = scan_uninstall_registry();
            if let Some(entry) = select_best_uninstall_entry(&entries, &clues) {
                let (raw_cmd, is_quiet_only) = if !entry.uninstall_string.trim().is_empty() {
                    (entry.uninstall_string.as_str(), false)
                } else {
                    (entry.quiet_uninstall_string.as_str(), true)
                };
                if let Some((program, args)) = parse_uninstall_command(raw_cmd) {
                    let title = if is_zh { "卸载应用" } else { "Uninstall App" };
                    let body = if is_zh {
                        if is_quiet_only {
                            format!(
                                "即将运行“{}”的卸载程序（此程序仅提供静默卸载）：\n\n是否确认立即卸载？",
                                entry.display_name
                            )
                        } else {
                            format!(
                                "确定要启动“{}”的卸载程序吗？",
                                entry.display_name
                            )
                        }
                    } else if is_quiet_only {
                        format!(
                            "\"{}\" only provides a silent uninstaller.\n\nProceed with uninstalling it now?",
                            entry.display_name
                        )
                    } else {
                        format!(
                            "Launch the uninstaller for \"{}\"?",
                            entry.display_name
                        )
                    };
                    if !confirm_yes_no(title, &body, true) {
                        return;
                    }

                    let op_w = to_wide("open");
                    let prog_w = to_wide(&program);
                    let args_w = (!args.is_empty()).then(|| to_wide(&args));
                    let dir_w = Path::new(&program)
                        .parent()
                        .filter(|p| p.is_dir())
                        .map(|p| to_wide(&p.to_string_lossy()));

                    let mut sei = SHELLEXECUTEINFOW {
                        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                        fMask: SEE_MASK_NOCLOSEPROCESS,
                        hwnd: HWND::default(),
                        lpVerb: PCWSTR(op_w.as_ptr()),
                        lpFile: PCWSTR(prog_w.as_ptr()),
                        lpParameters: args_w.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
                        lpDirectory: dir_w.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
                        nShow: SW_SHOWNORMAL.0,
                        ..Default::default()
                    };

                    let ok = unsafe { ShellExecuteExW(&mut sei).is_ok() };
                    if ok {
                        if !sei.hProcess.is_invalid() {
                            unsafe {
                                let _ = WaitForSingleObject(sei.hProcess, 300_000);
                                let _ = CloseHandle(sei.hProcess);
                            }
                        }
                        IndexStore::trigger_apps_refresh(&index, Some(notify));
                        // NSIS/Inno installers often copy themselves to %TEMP% and exit early; refresh once more.
                        std::thread::sleep(std::time::Duration::from_secs(4));
                        IndexStore::trigger_apps_refresh(&index, Some(notify));
                    } else {
                        let last_err = windows::core::Error::from_win32().code();
                        if last_err != ERROR_CANCELLED.to_hresult() {
                            let msg = if is_zh {
                                format!(
                                    "无法启动“{}”的卸载程序。\n\n是否打开 Windows「已安装的应用」设置进行卸载？",
                                    entry.display_name
                                )
                            } else {
                                format!(
                                    "Could not launch the uninstaller for \"{}\".\n\nOpen Windows Installed Apps settings instead?",
                                    entry.display_name
                                )
                            };
                            prompt_open_settings_fallback(title, &msg, true);
                        }
                    }
                    return;
                }
            }

            let title = if is_zh { "卸载应用" } else { "Uninstall App" };
            let msg = if is_zh {
                format!(
                    "未找到“{}”的已注册卸载程序（可能是绿色便携应用或系统内置组件）。\n\n是否打开 Windows「已安装的应用」设置？",
                    target.display_name
                )
            } else {
                format!(
                    "No registered uninstaller was found for \"{}\" (it may be a portable app or built-in component).\n\nOpen Windows Installed Apps settings?",
                    target.display_name
                )
            };
            prompt_open_settings_fallback(title, &msg, false);
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pfn_validation_blocks_injection_and_accepts_valid_families() {
        assert_eq!(
            extract_validated_pfn("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
            Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe".to_string())
        );
        assert_eq!(
            extract_validated_pfn("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"),
            Some("5319275A.WhatsAppDesktop_cv1g1gvanyjgm".to_string())
        );
        assert!(extract_validated_pfn("NoBangAtAll_8wekyb3d8bbwe").is_none());
        assert!(extract_validated_pfn("Bad;Calc.exe_8wekyb3d8bbwe!App").is_none());
        assert!(extract_validated_pfn("Bad&whoami_8wekyb3d8bbwe!App").is_none());
        assert!(extract_validated_pfn("Bad$env_8wekyb3d8bbwe!App").is_none());
        assert!(extract_validated_pfn("Bad Space_8wekyb3d8bbwe!App").is_none());
        assert!(extract_validated_pfn("NoUnderscore!App").is_none());
    }

    #[test]
    fn env_expansion_and_command_parsing_work() {
        std::env::set_var("FLUENTBAR_TEST_ENV_DIR", "C:\\TestDir");
        assert_eq!(
            expand_env_vars("%FLUENTBAR_TEST_ENV_DIR%\\uninst.exe /S"),
            "C:\\TestDir\\uninst.exe /S"
        );
        assert_eq!(
            expand_env_vars("%FLUENTBAR_NONEXISTENT_XYZ%\\a.exe"),
            "%FLUENTBAR_NONEXISTENT_XYZ%\\a.exe"
        );

        let (p1, a1) = parse_uninstall_command(r#""C:\Program Files\Demo\Uninstall.exe" --uninstall --force"#).unwrap();
        assert_eq!(p1, r"C:\Program Files\Demo\Uninstall.exe");
        assert_eq!(a1, "--uninstall --force");

        let (p2, a2) = parse_uninstall_command("MsiExec.exe /I{12345678-1234-1234-1234-1234567890AB}").unwrap();
        assert_eq!(p2, "MsiExec.exe");
        assert_eq!(a2, "/X{12345678-1234-1234-1234-1234567890AB}");

        let (p3, a3) = parse_uninstall_command("msiexec /i {ABCD-EF} /qb").unwrap();
        assert_eq!(p3, "msiexec");
        assert_eq!(a3, "/X {ABCD-EF} /qb");

        let (p4, a4) = parse_uninstall_command(r"C:\Tools\My App\unins000.exe /SILENT").unwrap();
        assert_eq!(p4, r"C:\Tools\My App\unins000.exe");
        assert_eq!(a4, "/SILENT");
    }

    #[test]
    fn registry_matching_scores_exact_and_rejects_ambiguous() {
        let entries = vec![
            UninstallRegEntry {
                display_name: "Other App".into(),
                uninstall_string: r#""C:\Program Files\Other\unins000.exe""#.into(),
                quiet_uninstall_string: String::new(),
                install_location: r"C:\Program Files".into(), // generic dir must NOT match!
                display_icon: r"C:\Program Files\Other\other.exe,0".into(),
                windows_installer: false,
            },
            UninstallRegEntry {
                display_name: "Demo Editor 2.1 (x64)".into(),
                uninstall_string: r#""C:\Program Files\Demo Editor\Uninstall.exe""#.into(),
                quiet_uninstall_string: String::new(),
                install_location: r"C:\Program Files\Demo Editor".into(),
                display_icon: r"C:\Program Files\Demo Editor\demo.exe,0".into(),
                windows_installer: false,
            },
        ];

        let clues = build_uninstall_clues(&AppUninstallTarget {
            display_name: "Demo Editor".into(),
            path: None,
            exe_path: Some(PathBuf::from(r"C:\Program Files\Demo Editor\demo.exe")),
            aumid: None,
        });

        let picked = select_best_uninstall_entry(&entries, &clues).unwrap();
        assert_eq!(picked.display_name, "Demo Editor 2.1 (x64)");

        // Ambiguity guard: two identically-scored distinct entries under threshold 100
        let ambig = vec![
            UninstallRegEntry {
                display_name: "Foo".into(),
                uninstall_string: r#""C:\A\uninst.exe""#.into(),
                quiet_uninstall_string: String::new(),
                install_location: String::new(),
                display_icon: String::new(),
                windows_installer: false,
            },
            UninstallRegEntry {
                display_name: "Foo".into(),
                uninstall_string: r#""C:\B\uninst.exe""#.into(),
                quiet_uninstall_string: String::new(),
                install_location: String::new(),
                display_icon: String::new(),
                windows_installer: false,
            },
        ];
        let name_only = UninstallClues {
            display_name: "Foo".into(),
            ..Default::default()
        };
        assert!(select_best_uninstall_entry(&ambig, &name_only).is_none());
    }
}
