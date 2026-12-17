use super::*;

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

pub(super) static IME_RESTART_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

pub(super) struct ImeRestartGuard;

impl ImeRestartGuard {
    pub(super) fn try_acquire() -> Option<Self> {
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

pub(super) struct ComStaInitGuard(pub(super) bool);

impl ComStaInitGuard {
    pub(super) fn enter() -> Self {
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

pub(super) fn exe_file_name_from_path(path: &str) -> String {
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

pub(super) fn read_reg_string_value(root: HKEY, sub: &str, value_name: Option<&str>) -> Option<String> {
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

pub(super) fn push_unique_dir(dirs: &mut Vec<String>, seen: &mut HashSet<String>, raw: &str) {
    let expanded = expand_env_vars_in_path(raw);
    if !is_safe_ime_install_root(&expanded) {
        return;
    }
    let norm = normalize_windows_path_for_prefix(&expanded);
    if seen.insert(norm) {
        dirs.push(expanded);
    }
}

pub(super) fn push_unique_path(paths: &mut Vec<String>, seen: &mut HashSet<String>, raw: &str) {
    let expanded = expand_env_vars_in_path(raw);
    if expanded.trim().is_empty() {
        return;
    }
    let norm = normalize_windows_path_for_prefix(&expanded);
    if seen.insert(norm) {
        paths.push(expanded);
    }
}

pub(super) fn read_com_inproc_server_paths(clsid: &GUID) -> Vec<String> {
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

pub(super) fn scan_uninstall_roots_for_ime(ime_desc: &str) -> Vec<String> {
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

pub(super) struct ImeDiscoveryResult {
    pub(super) install_roots: Vec<String>,
    pub(super) version_dirs: Vec<String>,
    pub(super) preferred_servers: Vec<String>,
    pub(super) inproc_paths: Vec<String>,
}

pub(super) fn discover_ime_install_info(prof: &ImeProfileInfo) -> ImeDiscoveryResult {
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

pub(super) fn collect_exes_in_dir(dir: &Path, out: &mut Vec<String>, seen: &mut HashSet<String>) {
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

pub(super) fn scan_ime_install_exes(install_roots: &[String], version_dirs: &[String]) -> Vec<String> {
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
pub(super) struct SessionProcInfo {
    pub(super) pid: u32,
    pub(super) ppid: u32,
    pub(super) exe_name: String,
    pub(super) full_path: String,
}

pub(super) fn snapshot_current_session_processes() -> Vec<SessionProcInfo> {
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

pub(super) fn collect_matching_ime_processes(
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

pub(super) fn terminate_and_wait_processes(procs: &[SessionProcInfo], wait_budget: Duration) -> (usize, usize) {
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

pub(super) fn is_windows_builtin_ime(prof: &ImeProfileInfo, inproc_paths: &[String]) -> bool {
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

pub(super) fn builtin_ime_exe_names(lang_id: u16) -> &'static [&'static str] {
    match lang_id {
        0x0804 | 0x1004 => &["ChsIME.exe", "TextInputHost.exe"],
        0x0404 | 0x0C04 | 0x1404 => &["ChtIME.exe", "TextInputHost.exe"],
        0x0411 => &["IMJPUEX.exe", "TextInputHost.exe"],
        0x0412 => &["IMKRMIG.exe", "TextInputHost.exe"],
        _ => &["TextInputHost.exe"],
    }
}

pub(super) fn ensure_ctfmon_running() -> Option<String> {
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

pub(super) fn bounce_active_tsf_profile(prof: &ImeProfileInfo) -> bool {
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
