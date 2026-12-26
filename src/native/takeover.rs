use super::*;

pub(super) static NATIVE_HIDDEN: AtomicBool = AtomicBool::new(false);
pub(super) static NATIVE_PREV_STATE: AtomicI32 = AtomicI32::new(-1);
pub(super) static APPBAR_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
pub(super) static APPBAR_EXPLORER_PID: AtomicU32 = AtomicU32::new(0);
pub(super) static MAIN_HWND_RAW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
pub(super) static LAST_SHELL_TRAY: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
pub(super) static NATIVE_HIDE_HOOK: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
pub(super) static NATIVE_HOOK_TID: AtomicU32 = AtomicU32::new(0);
pub(super) static WATCHED_EXPLORER_PID: AtomicU32 = AtomicU32::new(0);
pub(super) static HOTKEY_RESYNC_NEEDED: AtomicBool = AtomicBool::new(false);
pub(super) static EMERGENCY_RESTORE_SIGNALED: AtomicBool = AtomicBool::new(false);
pub(super) static TRACKED_NATIVE_TASKBARS: [AtomicIsize; 8] = [const { AtomicIsize::new(0) }; 8];
pub(super) static READY_EXPLORER_PID: AtomicU32 = AtomicU32::new(0);
pub(super) static LAST_RESTARTED_EXPLORER_PID: AtomicU32 = AtomicU32::new(0);
pub(super) static LAST_EXPLORER_RESTART_UNIX: AtomicU64 = AtomicU64::new(0);

const XAML_BRIDGE_CLASS: &str = "Windows.UI.Composition.DesktopWindowContentBridge";
const EXPLORER_YOUNG_THRESHOLD_MS: u64 = 25_000;
const TAKEOVER_DEFER_MAX_WAIT_MS: u64 = 20_000;
const EXPLORER_RESTART_COOLDOWN_SECS: u64 = 60;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NativeTaskbarUiHealth {
    pub has_xaml_bridge: bool,
    pub xaml_bridge_non_empty: bool,
    pub has_visible_classic_layout: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplorerTakeoverReadiness {
    Ready,
    WaitingForShellTray,
    WaitingForXamlBridge {
        explorer_pid: u32,
        explorer_age_ms: Option<u64>,
    },
    ReadyAfterTimeout {
        explorer_pid: u32,
        explorer_age_ms: Option<u64>,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct ExplorerRestartOutcome {
    restarted: bool,
    new_pid: u32,
    bridge_restored: bool,
    used_token_fallback: bool,
    skipped_reason: Option<&'static str>,
}

pub fn clear_ready_explorer_pid() {
    READY_EXPLORER_PID.store(0, Ordering::SeqCst);
}

pub fn pause_native_takeover_for_explorer_restart() {
    NATIVE_HIDDEN.store(false, Ordering::SeqCst);
    uninstall_native_taskbar_watcher();
    invalidate_appbar_registration();
    clear_ready_explorer_pid();
    reset_reshow_guard();
}

pub(super) fn pid_is_explorer_exe(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .is_ok();
        let _ = CloseHandle(h);
        if !ok || len == 0 {
            return false;
        }
        let path_str = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&path_str)
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe"))
    }
}

pub fn explorer_process_age_ms(pid: u32) -> Option<u64> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = GetProcessTimes(h, &mut creation, &mut exit, &mut kernel, &mut user).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        let now = GetSystemTimeAsFileTime();
        let ft_u64 = |ft: FILETIME| -> u64 {
            ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
        };
        let created_100ns = ft_u64(creation);
        let now_100ns = ft_u64(now);
        Some(now_100ns.saturating_sub(created_100ns) / 10_000)
    }
}

pub fn inspect_native_taskbar_ui_health(hwnd: HWND) -> NativeTaskbarUiHealth {
    if hwnd.0.is_null() || !unsafe { IsWindow(hwnd).as_bool() } {
        return NativeTaskbarUiHealth::default();
    }
    struct UiHealthScan {
        root: HWND,
        health: NativeTaskbarUiHealth,
    }
    unsafe extern "system" fn scan_child(ch: HWND, lparam: LPARAM) -> BOOL {
        let scan = &mut *(lparam.0 as *mut UiHealthScan);
        let mut cls = [0u16; 96];
        let len = GetClassNameW(ch, &mut cls);
        if len <= 0 {
            return BOOL(1);
        }
        let cname = String::from_utf16_lossy(&cls[..len as usize]);
        if cname == XAML_BRIDGE_CLASS {
            scan.health.has_xaml_bridge = true;
            let mut rc = RECT::default();
            if GetWindowRect(ch, &mut rc).is_ok()
                && (rc.right - rc.left) > 0
                && (rc.bottom - rc.top) > 0
            {
                scan.health.xaml_bridge_non_empty = true;
            }
        } else if (cname == "ReBarWindow32" || cname == "TrayNotifyWnd")
            && GetParent(ch).ok() == Some(scan.root)
        {
            let mut rc = RECT::default();
            if GetWindowRect(ch, &mut rc).is_ok()
                && (rc.right - rc.left) > 0
                && (rc.bottom - rc.top) > 0
            {
                scan.health.has_visible_classic_layout = true;
            }
        }
        BOOL(1)
    }
    let mut scan = UiHealthScan {
        root: hwnd,
        health: NativeTaskbarUiHealth::default(),
    };
    unsafe {
        let _ = EnumChildWindows(
            hwnd,
            Some(scan_child),
            LPARAM(&mut scan as *mut UiHealthScan as isize),
        );
    }
    scan.health
}

pub(super) fn native_taskbar_is_blank_win11(
    is_win11: bool,
    is_visible: bool,
    health: NativeTaskbarUiHealth,
) -> bool {
    is_win11 && is_visible && !health.has_xaml_bridge && !health.has_visible_classic_layout
}

#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate_takeover_readiness(
    is_win11: bool,
    has_primary_tray: bool,
    explorer_pid: u32,
    ready_cached_pid: u32,
    primary_health: NativeTaskbarUiHealth,
    secondary_all_have_bridge: bool,
    explorer_age_ms: Option<u64>,
    waited_ms: u64,
) -> ExplorerTakeoverReadiness {
    if !has_primary_tray {
        return ExplorerTakeoverReadiness::WaitingForShellTray;
    }
    if !is_win11 {
        return ExplorerTakeoverReadiness::Ready;
    }
    if explorer_pid != 0 && explorer_pid == ready_cached_pid {
        return ExplorerTakeoverReadiness::Ready;
    }
    if primary_health.has_xaml_bridge {
        if primary_health.xaml_bridge_non_empty
            && (secondary_all_have_bridge || waited_ms >= 1500)
        {
            ExplorerTakeoverReadiness::Ready
        } else if !primary_health.xaml_bridge_non_empty && waited_ms < 2500 {
            ExplorerTakeoverReadiness::WaitingForXamlBridge {
                explorer_pid,
                explorer_age_ms,
            }
        } else if !secondary_all_have_bridge && waited_ms < 1500 {
            ExplorerTakeoverReadiness::WaitingForXamlBridge {
                explorer_pid,
                explorer_age_ms,
            }
        } else {
            ExplorerTakeoverReadiness::Ready
        }
    } else if primary_health.has_visible_classic_layout
        && (waited_ms >= 1000 || explorer_age_ms.is_some_and(|age| age >= 5000))
    {
        ExplorerTakeoverReadiness::ReadyAfterTimeout {
            explorer_pid,
            explorer_age_ms,
        }
    } else if waited_ms >= TAKEOVER_DEFER_MAX_WAIT_MS
        || explorer_age_ms.is_some_and(|age| age >= EXPLORER_YOUNG_THRESHOLD_MS)
        || (explorer_age_ms.is_none() && waited_ms >= 6000)
    {
        ExplorerTakeoverReadiness::ReadyAfterTimeout {
            explorer_pid,
            explorer_age_ms,
        }
    } else {
        ExplorerTakeoverReadiness::WaitingForXamlBridge {
            explorer_pid,
            explorer_age_ms,
        }
    }
}

pub fn probe_explorer_takeover_readiness(waited_ms: u64) -> ExplorerTakeoverReadiness {
    let Some(tray) = find_explorer_shell_tray() else {
        return ExplorerTakeoverReadiness::WaitingForShellTray;
    };
    let pid = explorer_tray_pid(tray);
    let primary_health = inspect_native_taskbar_ui_health(tray);
    let secondary_all_have_bridge = find_native_taskbars()
        .into_iter()
        .filter(|&h| h != tray)
        .all(|h| inspect_native_taskbar_ui_health(h).has_xaml_bridge);
    let age_ms = (pid != 0).then(|| explorer_process_age_ms(pid)).flatten();
    let readiness = evaluate_takeover_readiness(
        os_capabilities().is_win11,
        true,
        pid,
        READY_EXPLORER_PID.load(Ordering::Acquire),
        primary_health,
        secondary_all_have_bridge,
        age_ms,
        waited_ms,
    );
    if readiness == ExplorerTakeoverReadiness::Ready && pid != 0 {
        READY_EXPLORER_PID.store(pid, Ordering::Release);
    }
    readiness
}

pub(super) fn should_defer_hiding_native_bar(hwnd: HWND) -> bool {
    if !os_capabilities().is_win11 {
        return false;
    }
    let pid = explorer_tray_pid(hwnd);
    if pid != 0 && READY_EXPLORER_PID.load(Ordering::Acquire) == pid {
        return false;
    }
    let health = inspect_native_taskbar_ui_health(hwnd);
    if health.has_xaml_bridge {
        if pid != 0 && find_explorer_shell_tray() == Some(hwnd) {
            READY_EXPLORER_PID.store(pid, Ordering::Release);
        }
        return false;
    }
    if health.has_visible_classic_layout {
        return false;
    }
    pid != 0 && explorer_process_age_ms(pid).is_some_and(|age| age < EXPLORER_YOUNG_THRESHOLD_MS)
}

pub(super) fn can_auto_restart_explorer(
    target_pid: u32,
    last_restarted_pid: u32,
    now_unix: u64,
    last_restart_unix: u64,
) -> Result<(), &'static str> {
    if target_pid == 0 {
        return Err("missing_explorer_pid");
    }
    if last_restarted_pid == target_pid {
        return Err("same_pid_already_restarted");
    }
    if last_restart_unix != 0
        && now_unix.saturating_sub(last_restart_unix) < EXPLORER_RESTART_COOLDOWN_SECS
    {
        return Err("cooldown_active");
    }
    Ok(())
}

fn explorer_restart_marker_path() -> PathBuf {
    crate::config::Config::config_dir().join("explorer-restart.state")
}

fn read_explorer_restart_marker() -> Option<(u32, u64)> {
    let text = std::fs::read_to_string(explorer_restart_marker_path()).ok()?;
    let mut lines = text.lines();
    let pid = lines.next()?.trim().parse::<u32>().ok()?;
    let ts = lines.next()?.trim().parse::<u64>().ok()?;
    Some((pid, ts))
}

fn write_explorer_restart_marker(pid: u32, unix_secs: u64) {
    let path = explorer_restart_marker_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, format!("{pid}\n{unix_secs}\n"));
}

fn restart_explorer_for_blank_taskbar(old_pid: u32) -> ExplorerRestartOutcome {
    use std::time::{SystemTime, UNIX_EPOCH};

    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Err(reason) = can_auto_restart_explorer(
        old_pid,
        LAST_RESTARTED_EXPLORER_PID.load(Ordering::Acquire),
        now_unix,
        LAST_EXPLORER_RESTART_UNIX.load(Ordering::Acquire),
    ) {
        return ExplorerRestartOutcome {
            skipped_reason: Some(reason),
            ..Default::default()
        };
    }
    #[cfg(not(test))]
    if let Some((file_pid, file_ts)) = read_explorer_restart_marker() {
        if let Err(reason) = can_auto_restart_explorer(old_pid, file_pid, now_unix, file_ts) {
            return ExplorerRestartOutcome {
                skipped_reason: Some(reason),
                ..Default::default()
            };
        }
    }
    if !pid_is_explorer_exe(old_pid) {
        return ExplorerRestartOutcome {
            skipped_reason: Some("not_explorer_exe"),
            ..Default::default()
        };
    }
    if find_our_shell_tray().is_some() {
        return ExplorerRestartOutcome {
            skipped_reason: Some("our_proxy_still_alive"),
            ..Default::default()
        };
    }

    LAST_RESTARTED_EXPLORER_PID.store(old_pid, Ordering::Release);
    LAST_EXPLORER_RESTART_UNIX.store(now_unix, Ordering::Release);
    #[cfg(not(test))]
    write_explorer_restart_marker(old_pid, now_unix);

    let primary_tok = unsafe { shell_exec::duplicate_primary_token_for_pid(old_pid) };
    let term_ok = unsafe {
        if let Ok(h_proc) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, old_pid) {
            let killed = TerminateProcess(h_proc, 1).is_ok();
            if killed {
                let _ = WaitForSingleObject(h_proc, 2500);
            }
            let _ = CloseHandle(h_proc);
            killed
        } else {
            false
        }
    };
    if !term_ok {
        if let Some(tok) = primary_tok {
            close_handle_safe(tok);
        }
        return ExplorerRestartOutcome {
            skipped_reason: Some("terminate_failed"),
            ..Default::default()
        };
    }

    clear_ready_explorer_pid();
    LAST_SHELL_TRAY.store(0, Ordering::SeqCst);

    let mut auto_spawned = false;
    for _ in 0..20 {
        let cur_pid = explorer_shell_pid();
        if cur_pid != 0 && cur_pid != old_pid && pid_is_explorer_exe(cur_pid) {
            auto_spawned = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    let mut used_token_fallback = false;
    if !auto_spawned {
        used_token_fallback = true;
        let explorer_path = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("explorer.exe");
        if let Some(tok) = primary_tok {
            let cmd = format!("\"{}\"", explorer_path.display());
            let _ = unsafe { shell_exec::create_process_with_primary_token(tok, &cmd) };
        } else if !shell_exec::is_current_process_elevated() {
            let _ = std::process::Command::new(&explorer_path).spawn();
        }
    }
    if let Some(tok) = primary_tok {
        close_handle_safe(tok);
    }

    let mut new_pid = 0u32;
    let mut bridge_restored = false;
    for _ in 0..45 {
        if let Some(new_tray) = find_explorer_shell_tray() {
            let cand_pid = explorer_tray_pid(new_tray);
            if cand_pid != 0 && cand_pid != old_pid {
                new_pid = cand_pid;
                let health = inspect_native_taskbar_ui_health(new_tray);
                if health.has_xaml_bridge || health.has_visible_classic_layout {
                    bridge_restored = true;
                    READY_EXPLORER_PID.store(cand_pid, Ordering::SeqCst);
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    ExplorerRestartOutcome {
        restarted: true,
        new_pid,
        bridge_restored,
        used_token_fallback,
        skipped_reason: None,
    }
}

pub(super) fn sync_tracked_native_taskbars(snap: &[(isize, bool)]) {
    let mut slot = 0usize;
    for &(raw, was_vis) in snap {
        if was_vis && raw != 0 && slot < TRACKED_NATIVE_TASKBARS.len() {
            TRACKED_NATIVE_TASKBARS[slot].store(raw, Ordering::Relaxed);
            slot += 1;
        }
    }
    while slot < TRACKED_NATIVE_TASKBARS.len() {
        TRACKED_NATIVE_TASKBARS[slot].store(0, Ordering::Relaxed);
        slot += 1;
    }
}

pub fn init_emergency_restore_event() -> Option<HANDLE> {
    // Existing releases signal this same event during a taskbar handoff.
    let name = to_wide("Local\\FluentBar_EmergencyRestore");
    unsafe {
        let h = CreateEventW(None, true, false, PCWSTR(name.as_ptr())).ok()?;
        if WaitForSingleObject(h, 0) == WAIT_OBJECT_0 {
            EMERGENCY_RESTORE_SIGNALED.store(true, Ordering::SeqCst);
        }
        Some(h)
    }
}

pub fn is_emergency_restore_signaled(ev: Option<HANDLE>) -> bool {
    if EMERGENCY_RESTORE_SIGNALED.load(Ordering::Acquire) {
        return true;
    }
    if let Some(h) = ev {
        if unsafe { WaitForSingleObject(h, 0) == WAIT_OBJECT_0 } {
            EMERGENCY_RESTORE_SIGNALED.store(true, Ordering::SeqCst);
            return true;
        }
    }
    false
}

pub fn close_handle_safe(h: HANDLE) {
    if !h.0.is_null() {
        unsafe {
            let _ = CloseHandle(h);
        }
    }
}

pub(super) struct HookThreadState {
    pub(super) tid: std::sync::Arc<AtomicU32>,
    pub(super) cancel: std::sync::Arc<AtomicBool>,
    pub(super) active: std::sync::Arc<AtomicBool>,
    pub(super) handle: Option<std::thread::JoinHandle<()>>,
}

pub(super) static HOOK_STATE: Mutex<Option<HookThreadState>> = Mutex::new(None);

pub(super) struct ReshowGuard {
    pub(super) stamps: VecDeque<Instant>,
    pub(super) backoff_until: Option<Instant>,
}

pub(super) static RESHOW_GUARD: Mutex<ReshowGuard> = Mutex::new(ReshowGuard {
    stamps: VecDeque::new(),
    backoff_until: None,
});

pub(super) fn reset_reshow_guard() {
    if let Ok(mut g) = RESHOW_GUARD.lock() {
        g.stamps.clear();
        g.backoff_until = None;
    }
}

pub(super) fn reshow_guard_allow_hide() -> bool {
    let now = Instant::now();
    let Ok(mut g) = RESHOW_GUARD.lock() else {
        return true;
    };
    if let Some(until) = g.backoff_until {
        if now < until {
            return false;
        }
        g.backoff_until = None;
        g.stamps.clear();
    }
    while let Some(&front) = g.stamps.front() {
        if now.duration_since(front) > Duration::from_secs(1) {
            g.stamps.pop_front();
        } else {
            break;
        }
    }
    g.stamps.push_back(now);
    if g.stamps.len() > 12 {
        g.backoff_until = Some(now + Duration::from_secs(2));
        return false;
    }
    true
}

pub fn explorer_shell_pid() -> u32 {
    unsafe {
        let shell = GetShellWindow();
        if !shell.0.is_null() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(shell, Some(&mut pid));
            if pid != 0 {
                return pid;
            }
        }
        if let Some(tray) = find_explorer_shell_tray() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(tray, Some(&mut pid));
            return pid;
        }
    }
    0
}

pub(super) unsafe extern "system" fn native_tray_show_hook(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _tid: u32,
    _time: u32,
) {
    if !NATIVE_HIDDEN.load(Ordering::Relaxed)
        || id_object != OBJID_WINDOW.0
        || id_child != 0
        || hwnd.0.is_null()
        || is_our_window(hwnd)
    {
        return;
    }
    let mut cls = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut cls);
    if len <= 0 {
        return;
    }
    let cname = String::from_utf16_lossy(&cls[..len as usize]);
    if (cname == "Shell_TrayWnd" || cname == "Shell_SecondaryTrayWnd")
        && IsWindowVisible(hwnd).as_bool()
        && reshow_guard_allow_hide()
    {
        record_and_hide_native_taskbar(hwnd);
    }
}

pub fn install_native_taskbar_watcher() {
    let pid = explorer_shell_pid();
    if pid == 0 {
        return;
    }
    let prev_pid = WATCHED_EXPLORER_PID.load(Ordering::SeqCst);
    let prev_hook = NATIVE_HIDE_HOOK.load(Ordering::SeqCst);
    if prev_pid == pid && prev_hook != 0 {
        return;
    }
    uninstall_native_taskbar_watcher();
    unsafe {
        let hook = SetWinEventHook(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_SHOW,
            None,
            Some(native_tray_show_hook),
            pid,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if !hook.0.is_null() {
            NATIVE_HIDE_HOOK.store(hook.0 as isize, Ordering::SeqCst);
            NATIVE_HOOK_TID.store(GetCurrentThreadId(), Ordering::SeqCst);
            WATCHED_EXPLORER_PID.store(pid, Ordering::SeqCst);
        }
    }
}

pub fn uninstall_native_taskbar_watcher() {
    let cur = NATIVE_HIDE_HOOK.load(Ordering::SeqCst);
    if cur == 0 {
        WATCHED_EXPLORER_PID.store(0, Ordering::SeqCst);
        NATIVE_HOOK_TID.store(0, Ordering::SeqCst);
        return;
    }
    let owner_tid = NATIVE_HOOK_TID.load(Ordering::SeqCst);
    let cur_tid = unsafe { GetCurrentThreadId() };
    if owner_tid == 0 || owner_tid == cur_tid {
        unsafe {
            if UnhookWinEvent(HWINEVENTHOOK(cur as *mut _)).as_bool() {
                NATIVE_HIDE_HOOK.store(0, Ordering::SeqCst);
                NATIVE_HOOK_TID.store(0, Ordering::SeqCst);
                WATCHED_EXPLORER_PID.store(0, Ordering::SeqCst);
            }
        }
    } else {
        let target = HWND(MAIN_HWND_RAW.load(Ordering::Relaxed) as *mut _);
        if !target.0.is_null() {
            unsafe {
                let _ = PostMessageW(target, WM_APP_UNHOOK_NATIVE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

pub(super) fn record_and_hide_native_taskbar(hwnd: HWND) {
    if should_defer_hiding_native_bar(hwnd) {
        return;
    }
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return;
        }
        if let Ok(mut g) = NATIVE_PREV_VISIBLE.lock() {
            let raw = hwnd.0 as isize;
            if !g.iter().any(|&(h, _)| h == raw) {
                g.push((raw, true));
            }
        }
        let _ = ShowWindowAsync(hwnd, SW_HIDE);
    }
}

pub fn enforce_native_taskbar_hidden() {
    if !NATIVE_HIDDEN.load(Ordering::Relaxed) || EMERGENCY_RESTORE_SIGNALED.load(Ordering::Acquire) {
        return;
    }
    install_native_taskbar_watcher();
    // Scheduled checks also recover windows whose show events were rate-limited.
    for h in find_native_taskbars() {
        record_and_hide_native_taskbar(h);
    }
}

pub(super) fn is_explorer_shell_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() || is_our_window(hwnd) {
        return false;
    }
    unsafe {
        let mut title = [0u16; 64];
        let tlen = GetWindowTextW(hwnd, &mut title);
        if tlen > 0 && String::from_utf16_lossy(&title[..tlen as usize]) == "FluentBarTrayProxy" {
            return false;
        }
        let mut wpid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut wpid));
        if wpid == 0 {
            return false;
        }
        let shell_hwnd = GetShellWindow();
        if !shell_hwnd.0.is_null() {
            let mut spid = 0u32;
            GetWindowThreadProcessId(shell_hwnd, Some(&mut spid));
            if spid != 0 {
                return wpid == spid;
            }
        }
        window_exe_name(hwnd).as_deref() == Some("explorer.exe")
    }
}

pub fn find_explorer_shell_tray() -> Option<HWND> {
    unsafe {
        let cls = to_wide("Shell_TrayWnd");
        let mut cur = HWND::default();
        loop {
            cur = FindWindowExW(HWND::default(), cur, PCWSTR(cls.as_ptr()), PCWSTR::null())
                .unwrap_or_default();
            if cur.0.is_null() {
                break;
            }
            if is_explorer_shell_window(cur) {
                LAST_SHELL_TRAY.store(cur.0 as isize, Ordering::SeqCst);
                return Some(cur);
            }
        }
        let cached = LAST_SHELL_TRAY.load(Ordering::SeqCst);
        if cached != 0 {
            let h = HWND(cached as *mut _);
            if IsWindow(h).as_bool() && is_explorer_shell_window(h) {
                return Some(h);
            }
        }
    }
    None
}

pub(super) fn explorer_tray_pid(tray: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(tray, Some(&mut pid)) };
    pid
}

pub(super) unsafe fn has_reachable_explorer_shell_tray() -> bool {
    if find_explorer_shell_tray().is_none() {
        return false;
    }
    let cls = to_wide("Shell_TrayWnd");
    let top = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
    !top.0.is_null() && !is_our_window(top)
}

pub(super) fn is_secondary_tray_monitor_active(
    taskbar_monitor_prop: isize,
    active_monitors: &[isize],
) -> bool {
    if taskbar_monitor_prop == 0 || active_monitors.is_empty() {
        return true;
    }
    active_monitors.contains(&taskbar_monitor_prop)
}

pub(super) fn active_monitor_handles() -> Vec<isize> {
    let mut list = Vec::<isize>::new();
    unsafe extern "system" fn cb(hmon: HMONITOR, _hdc: HDC, _rc: *mut RECT, data: LPARAM) -> BOOL {
        let out = &mut *(data.0 as *mut Vec<isize>);
        if !hmon.0.is_null() {
            out.push(hmon.0 as isize);
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(cb),
            LPARAM(&mut list as *mut Vec<isize> as isize),
        );
    }
    list
}

pub(super) unsafe fn secondary_tray_is_active(
    hwnd: HWND,
    active_monitors: &[isize],
    treat_visible_as_active: bool,
) -> bool {
    if treat_visible_as_active && IsWindowVisible(hwnd).as_bool() {
        return true;
    }
    let prop_w = to_wide("TaskbarMonitor");
    let prop = GetPropW(hwnd, PCWSTR(prop_w.as_ptr()));
    is_secondary_tray_monitor_active(prop.0 as isize, active_monitors)
}

unsafe fn is_stale_secondary_tray(hwnd: HWND, active_monitors: &[isize]) -> bool {
    let mut cls = [0u16; 48];
    let len = GetClassNameW(hwnd, &mut cls);
    if len <= 0 {
        return false;
    }
    let cname = String::from_utf16_lossy(&cls[..len as usize]);
    cname == "Shell_SecondaryTrayWnd" && !secondary_tray_is_active(hwnd, active_monitors, false)
}

pub(crate) fn find_native_taskbars() -> Vec<HWND> {
    let mut hwnds = Vec::new();
    let active_monitors = active_monitor_handles();
    unsafe {
        let primary_cls = to_wide("Shell_TrayWnd");
        let mut cur = HWND::default();
        loop {
            cur = FindWindowExW(HWND::default(), cur, PCWSTR(primary_cls.as_ptr()), PCWSTR::null())
                .unwrap_or_default();
            if cur.0.is_null() {
                break;
            }
            if is_explorer_shell_window(cur) {
                LAST_SHELL_TRAY.store(cur.0 as isize, Ordering::SeqCst);
                hwnds.push(cur);
            }
        }
        let sec_cls = to_wide("Shell_SecondaryTrayWnd");
        let mut scur = HWND::default();
        loop {
            scur = FindWindowExW(HWND::default(), scur, PCWSTR(sec_cls.as_ptr()), PCWSTR::null())
                .unwrap_or_default();
            if scur.0.is_null() {
                break;
            }
            if is_explorer_shell_window(scur) && secondary_tray_is_active(scur, &active_monitors, true) {
                hwnds.push(scur);
            }
        }
    }
    hwnds
}

pub fn native_taskbar_preview_area(mon: &MonitorDesc) -> RECT {
    let work_area = mon.work_area();
    for hwnd in find_native_taskbars() {
        unsafe {
            if MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize != mon.handle {
                continue;
            }
            let mut taskbar = RECT::default();
            if GetWindowRect(hwnd, &mut taskbar).is_ok() {
                return reserve_native_taskbar_space(mon.bounds, work_area, taskbar);
            }
        }
    }
    work_area
}

pub(super) fn reserve_native_taskbar_space(bounds: RECT, mut work_area: RECT, taskbar: RECT) -> RECT {
    let width = taskbar.right - taskbar.left;
    let height = taskbar.bottom - taskbar.top;
    if width <= 0 || height <= 0 {
        return work_area;
    }

    // An auto-hidden taskbar may slide out of the work area without reserving its full thickness.
    if width >= height {
        if taskbar.top + height / 2 < bounds.top + (bounds.bottom - bounds.top) / 2 {
            work_area.top = work_area.top.max(bounds.top + height);
        } else {
            work_area.bottom = work_area.bottom.min(bounds.bottom - height);
        }
    } else if taskbar.left + width / 2 < bounds.left + (bounds.right - bounds.left) / 2 {
        work_area.left = work_area.left.max(bounds.left + width);
    } else {
        work_area.right = work_area.right.min(bounds.right - width);
    }
    work_area
}

pub fn monitor_bounds_for_rect(rc: RECT) -> RECT {
    unsafe {
        let hmon = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
        if !hmon.0.is_null() {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool()
                && mi.rcMonitor.right > mi.rcMonitor.left
                && mi.rcMonitor.bottom > mi.rcMonitor.top
            {
                return mi.rcMonitor;
            }
        }
    }
    rc
}

pub(super) fn is_our_window(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid == windows::Win32::System::Threading::GetCurrentProcessId()
    }
}

pub(super) unsafe fn is_our_chrome_window(hwnd: HWND) -> bool {
    is_our_window(hwnd) && win_class_str(hwnd) != "FluentBarSettingsV3"
}

pub fn find_our_shell_tray() -> Option<HWND> {
    unsafe {
        let cls = to_wide("Shell_TrayWnd");
        let mut cur = HWND::default();
        loop {
            cur = FindWindowExW(HWND::default(), cur, PCWSTR(cls.as_ptr()), PCWSTR::null())
                .unwrap_or_default();
            if cur.0.is_null() {
                break;
            }
            if is_our_window(cur) {
                return Some(cur);
            }
        }
    }
    None
}

#[repr(C)]
pub(super) struct AppBarData32 {
    pub(super) cb_size: u32,
    pub(super) hwnd: u32,
    pub(super) u_callback_message: u32,
    pub(super) u_edge: u32,
    pub(super) rc: RECT,
    pub(super) l_param: i64,
}

#[repr(C)]
pub(super) struct AppBarMessage32 {
    pub(super) abd: AppBarData32,
    pub(super) dw_message: u32,
    pub(super) _pad1: u32,
    pub(super) h_shared_memory: u64,
    pub(super) dw_source_process_id: u32,
    pub(super) _pad2: u32,
}

const _: () = assert!(
    std::mem::size_of::<AppBarData32>() == 40 && std::mem::size_of::<AppBarMessage32>() == 64
);

pub(super) fn send_explorer_appbar_state(dw_message: u32, l_param: i64) -> Option<usize> {
    let tray = find_explorer_shell_tray()?;
    let mut tray_pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(tray, Some(&mut tray_pid));
    }
    let src_pid = if tray_pid != 0 {
        tray_pid
    } else {
        unsafe { GetCurrentProcessId() }
    };
    let msg = AppBarMessage32 {
        abd: AppBarData32 {
            cb_size: std::mem::size_of::<AppBarData32>() as u32,
            hwnd: tray.0 as usize as u32,
            u_callback_message: 0,
            u_edge: 0,
            rc: RECT::default(),
            l_param,
        },
        dw_message,
        _pad1: 0,
        h_shared_memory: 0,
        dw_source_process_id: src_pid,
        _pad2: 0,
    };
    let cds = COPYDATASTRUCT {
        dwData: 0,
        cbData: std::mem::size_of::<AppBarMessage32>() as u32,
        lpData: &msg as *const _ as *mut _,
    };
    let mut res = 0usize;
    let ok = unsafe {
        SendMessageTimeoutW(
            tray,
            WM_COPYDATA,
            WPARAM(tray.0 as usize),
            LPARAM(&cds as *const _ as isize),
            SMTO_ABORTIFHUNG,
            1200,
            Some(&mut res),
        )
    };
    if ok.0 != 0 {
        Some(res)
    } else {
        None
    }
}

pub(super) fn with_proxy_aside<F: FnOnce() -> R, R>(f: F) -> R {
    unsafe {
        let cls = to_wide("Shell_TrayWnd");
        let first = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
        let aside = if !first.0.is_null() && is_our_window(first) {
            let _ = SetWindowPos(
                first,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
            Some(first)
        } else {
            None
        };
        let out = f();
        if let Some(proxy) = aside {
            if !is_screenshot_overlay_active() {
                let _ = SetWindowPos(
                    proxy,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
        out
    }
}

struct SharedWin32Event(HANDLE);

// Event waits and signaling are supported across threads. The Arc keeps the handle
// open through both the wait and the worker's final signal, including after a timeout.
unsafe impl Send for SharedWin32Event {}
unsafe impl Sync for SharedWin32Event {}

impl Drop for SharedWin32Event {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

struct SignalOnDrop(Arc<SharedWin32Event>);

impl Drop for SignalOnDrop {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(self.0.0) };
    }
}

pub(super) fn run_bounded_appbar_op<T: Send + 'static, F: FnOnce() -> T + Send + 'static>(
    thread_name: &str,
    timeout_ms: u64,
    work: F,
) -> Option<T> {
    let deadline = Instant::now().checked_add(Duration::from_millis(timeout_ms))?;
    let ev = Arc::new(SharedWin32Event(
        unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok()?,
    ));
    let worker_ev = Arc::clone(&ev);
    let (tx, rx) = std::sync::mpsc::sync_channel::<T>(1);
    let _ = std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || {
            let _signal = SignalOnDrop(worker_ev);
            let _ = tx.send(work());
        })
        .ok()?;

    loop {
        if let Ok(val) = rx.try_recv() {
            return Some(val);
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return rx.try_recv().ok();
        }
        let rem_ms = rem.as_nanos().div_ceil(1_000_000).min(u128::from(u32::MAX - 1)) as u32;
        let wait_res = unsafe {
            MsgWaitForMultipleObjectsEx(Some(&[ev.0]), rem_ms, QS_SENDMESSAGE, MWMO_INPUTAVAILABLE)
        };
        if wait_res == WAIT_OBJECT_0 || wait_res == WAIT_TIMEOUT {
            return rx.try_recv().ok();
        }
        if wait_res.0 == WAIT_OBJECT_0.0 + 1 {
            // Let Win32 deliver inbound sent messages while leaving posted messages queued.
            unsafe {
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);
            }
        } else {
            return rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok();
        }
    }
}

pub(super) unsafe fn sh_appbar_msg_bounded(msg: u32, tray: HWND, lparam: isize, timeout_ms: u64) -> Option<usize> {
    let raw = tray.0 as isize;
    if !has_reachable_explorer_shell_tray() {
        return None;
    }
    run_bounded_appbar_op("batten-appbar-msg", timeout_ms, move || {
        if !has_reachable_explorer_shell_tray() {
            return None;
        }
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: HWND(raw as *mut _),
            lParam: LPARAM(lparam),
            ..Default::default()
        };
        Some(SHAppBarMessage(msg, &mut abd))
    })
    .flatten()
}

pub(super) static NATIVE_PREV_VISIBLE: Mutex<Vec<(isize, bool)>> = Mutex::new(Vec::new());
pub(super) static NATIVE_ORIG_RESERVED: Mutex<Option<(BarEdge, i32)>> = Mutex::new(None);
pub(super) static APPBAR_LAST_SPEC: Mutex<Option<(isize, BarEdge, RECT)>> = Mutex::new(None);
pub(super) static LAST_TAKEOVER_ERROR: Mutex<Option<String>> = Mutex::new(None);

pub(super) fn set_last_takeover_error(msg: Option<String>) {
    if let Ok(mut g) = LAST_TAKEOVER_ERROR.lock() {
        *g = msg;
    }
}

pub fn last_takeover_error() -> Option<String> {
    LAST_TAKEOVER_ERROR
        .lock()
        .ok()
        .and_then(|g| g.clone())
}

pub(super) fn query_explorer_autohide_state(tray: HWND) -> Option<i32> {
    find_explorer_shell_tray()?;
    if find_our_shell_tray().is_none() {
        unsafe { sh_appbar_msg_bounded(ABM_GETSTATE, tray, 0, 600).map(|v| v as i32) }
            .or_else(|| send_explorer_appbar_state(ABM_GETSTATE, 0).map(|v| v as i32))
    } else {
        send_explorer_appbar_state(ABM_GETSTATE, 0)
            .map(|v| v as i32)
            .or_else(|| {
                with_proxy_aside(|| unsafe {
                    sh_appbar_msg_bounded(ABM_GETSTATE, tray, 0, 600).map(|v| v as i32)
                })
            })
    }
}

pub(super) fn write_explorer_autohide_state(tray: HWND, val: i32) -> bool {
    if find_explorer_shell_tray().is_none() {
        return false;
    }
    if find_our_shell_tray().is_none() {
        let primary = unsafe { sh_appbar_msg_bounded(ABM_SETSTATE, tray, val as isize, 800) };
        if matches!(primary, Some(v) if v != 0) {
            return true;
        }
        let fallback = send_explorer_appbar_state(ABM_SETSTATE, val as i64);
        primary.is_some() || fallback.is_some()
    } else {
        let primary = send_explorer_appbar_state(ABM_SETSTATE, val as i64);
        if matches!(primary, Some(v) if v != 0) {
            return true;
        }
        let fallback = with_proxy_aside(|| unsafe {
            sh_appbar_msg_bounded(ABM_SETSTATE, tray, val as isize, 800)
        });
        primary.is_some() || fallback.is_some()
    }
}

pub(super) fn wait_explorer_autohide_state(tray: HWND, want_auto: bool) -> (bool, Option<i32>) {
    let mut last_rb = None;
    for attempt in 0..6 {
        last_rb = query_explorer_autohide_state(tray);
        if last_rb
            .map(|rb| ((rb & ABS_AUTOHIDE as i32) != 0) == want_auto)
            .unwrap_or(false)
        {
            return (true, last_rb);
        }
        if attempt + 1 < 6 {
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    (false, last_rb)
}

pub fn set_native_taskbar_autohide(enable: bool) -> bool {
    let Some(tray) = find_explorer_shell_tray() else {
        if enable {
            set_last_takeover_error(Some("explorer_shell_tray_not_found".to_string()));
        }
        return false;
    };
    if enable {
        let mut recorded_prev = false;
        let prev_val = if NATIVE_PREV_STATE.load(Ordering::SeqCst) == -1 {
            let cur = if let Some(journal) = watchdog::read_recovery_journal() {
                journal.prev_autohide_state
            } else {
                let Some(q) = query_explorer_autohide_state(tray) else {
                    set_last_takeover_error(Some("query_explorer_autohide_state_failed".to_string()));
                    return false;
                };
                q
            };
            NATIVE_PREV_STATE.store(cur, Ordering::SeqCst);
            recorded_prev = true;
            cur
        } else {
            NATIVE_PREV_STATE.load(Ordering::SeqCst)
        };
        let sent = write_explorer_autohide_state(tray, ABS_AUTOHIDE as i32);
        let (verified, last_rb) = if sent {
            wait_explorer_autohide_state(tray, true)
        } else {
            (false, None)
        };
        if !verified {
            set_last_takeover_error(Some(format!(
                "autohide_verify_failed(sent={sent}, prev={prev_val}, readback={last_rb:?})"
            )));
            let rollback_ok = if prev_val >= 0 {
                let want_prev = (prev_val & ABS_AUTOHIDE as i32) != 0;
                write_explorer_autohide_state(tray, prev_val)
                    && wait_explorer_autohide_state(tray, want_prev).0
            } else {
                false
            };
            if recorded_prev && rollback_ok {
                NATIVE_PREV_STATE.store(-1, Ordering::SeqCst);
            }
            return false;
        }
        true
    } else {
        let prev = NATIVE_PREV_STATE.load(Ordering::SeqCst);
        if prev < 0 {
            return true;
        }
        let sent = write_explorer_autohide_state(tray, prev);
        let want_auto = (prev & ABS_AUTOHIDE as i32) != 0;
        let (verified, _) = if sent {
            wait_explorer_autohide_state(tray, want_auto)
        } else {
            (false, None)
        };
        if verified {
            let _ = NATIVE_PREV_STATE.compare_exchange(prev, -1, Ordering::SeqCst, Ordering::SeqCst);
            true
        } else {
            false
        }
    }
}

pub fn has_active_native_takeover_state() -> bool {
    let has_vis_snap = NATIVE_PREV_VISIBLE
        .lock()
        .map(|g| !g.is_empty())
        .unwrap_or(false);
    NATIVE_HIDDEN.load(Ordering::SeqCst)
        || NATIVE_PREV_STATE.load(Ordering::SeqCst) >= 0
        || APPBAR_HWND.load(Ordering::SeqCst) != 0
        || has_vis_snap
}

pub fn native_workarea_matches_bar(
    orig_reserved: Option<(BarEdge, i32)>,
    style: BarStyle,
    auto_hide: bool,
    edge: BarEdge,
    bar_h_px: i32,
) -> bool {
    if style != BarStyle::Windows11 || auto_hide {
        return false;
    }
    let Some((orig_edge, orig_h)) = orig_reserved else {
        return false;
    };
    orig_edge == edge && (orig_h - bar_h_px).abs() <= 2
}

pub fn probe_and_cache_native_reserved_workarea() -> Option<(BarEdge, i32)> {
    if let Ok(g) = NATIVE_ORIG_RESERVED.lock() {
        if let Some(v) = *g {
            return Some(v);
        }
    }
    if NATIVE_PREV_STATE.load(Ordering::SeqCst) >= 0 {
        return None;
    }
    let tray = find_explorer_shell_tray()?;
    let st = query_explorer_autohide_state(tray)?;
    if (st & ABS_AUTOHIDE as i32) != 0 {
        return None;
    }
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let hmon = unsafe { MonitorFromWindow(tray, MONITOR_DEFAULTTONEAREST) };
    if hmon.0.is_null() || !unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() } {
        return None;
    }
    let b_gap = mi.rcMonitor.bottom - mi.rcWork.bottom;
    let t_gap = mi.rcWork.top - mi.rcMonitor.top;
    let l_gap = mi.rcWork.left - mi.rcMonitor.left;
    let r_gap = mi.rcMonitor.right - mi.rcWork.right;
    let detected = if (24..=160).contains(&b_gap) && t_gap == 0 && l_gap == 0 && r_gap == 0 {
        Some((BarEdge::Bottom, b_gap))
    } else if (24..=160).contains(&t_gap) && b_gap == 0 && l_gap == 0 && r_gap == 0 {
        Some((BarEdge::Top, t_gap))
    } else if (24..=240).contains(&l_gap) && r_gap == 0 && t_gap == 0 && b_gap == 0 {
        Some((BarEdge::Left, l_gap))
    } else if (24..=240).contains(&r_gap) && l_gap == 0 && t_gap == 0 && b_gap == 0 {
        Some((BarEdge::Right, r_gap))
    } else {
        None
    };
    if let (Some(v), Ok(mut g)) = (detected, NATIVE_ORIG_RESERVED.lock()) {
        *g = Some(v);
    }
    detected
}

pub fn should_preserve_native_workarea(
    style: BarStyle,
    auto_hide: bool,
    edge: BarEdge,
    bar_h_px: i32,
) -> bool {
    native_workarea_matches_bar(
        probe_and_cache_native_reserved_workarea(),
        style,
        auto_hide,
        edge,
        bar_h_px,
    )
}

pub(super) fn merge_takeover_visibility_snap(
    prev: &[(isize, bool)],
    current: &[(isize, bool)],
    primary_raw: Option<isize>,
) -> Vec<(isize, bool)> {
    let mut snap = current.to_vec();
    if !snap.is_empty() && snap.iter().all(|&(_, v)| !v) {
        // Seamless `--replace-existing` handoff: prior instance already hid Explorer's bars.
        for (_, v) in &mut snap {
            *v = true;
        }
    }
    for &(raw, was_vis) in prev {
        if !was_vis || raw == 0 {
            continue;
        }
        if let Some(entry) = snap.iter_mut().find(|(r, _)| *r == raw) {
            entry.1 = true;
        } else {
            snap.push((raw, true));
        }
    }
    if let Some(primary) = primary_raw {
        for (raw, vis) in &mut snap {
            if *raw == primary {
                *vis = true;
            }
        }
    }
    snap
}

pub(super) fn merge_restore_targets(
    prev_snap: &[(isize, bool)],
    live_bars: &[isize],
    primary_raw: Option<isize>,
    last_tray_raw: isize,
    force_untracked: bool,
) -> Vec<isize> {
    let mut targets = Vec::<isize>::new();
    let mut push_unique = |raw: isize| {
        if raw != 0 && !targets.contains(&raw) {
            targets.push(raw);
        }
    };
    for &(raw, was_vis) in prev_snap {
        if was_vis {
            push_unique(raw);
        }
    }
    if force_untracked {
        for &raw in live_bars {
            push_unique(raw);
        }
        push_unique(last_tray_raw);
    }
    if let Some(primary) = primary_raw {
        push_unique(primary);
    }
    targets
}

pub fn set_native_taskbar_visible(visible: bool) -> bool {
    set_native_taskbar_visible_ex(visible, true)
}

pub fn set_native_taskbar_visible_ex(visible: bool, enable_autohide: bool) -> bool {
    if visible {
        return restore_native_taskbar_inner_ex(true, None, false, true);
    }
    set_last_takeover_error(None);
    reset_reshow_guard();
    if EMERGENCY_RESTORE_SIGNALED.load(Ordering::Acquire) {
        set_last_takeover_error(Some("emergency_restore_signaled".to_string()));
        return false;
    }
    let found = find_native_taskbars();
    if found.is_empty() {
        set_last_takeover_error(Some("explorer_taskbar_not_found".to_string()));
        return false;
    }
    let primary_tray = find_explorer_shell_tray();
    let active_monitors = active_monitor_handles();
    let existing_prev: Vec<(isize, bool)> = NATIVE_PREV_VISIBLE
        .lock()
        .ok()
        .map(|g| {
            g.iter()
                .copied()
                .filter(|&(raw, was_vis)| {
                    if !was_vis || raw == 0 {
                        return false;
                    }
                    let h = HWND(raw as *mut _);
                    unsafe { IsWindow(h).as_bool() && !is_stale_secondary_tray(h, &active_monitors) }
                })
                .collect()
        })
        .unwrap_or_default();
    let raw_snap: Vec<(isize, bool)> = found
        .iter()
        .map(|h| (h.0 as isize, unsafe { IsWindowVisible(*h).as_bool() }))
        .collect();
    let snap = merge_takeover_visibility_snap(
        &existing_prev,
        &raw_snap,
        primary_tray.map(|h| h.0 as isize),
    );
    if enable_autohide {
        if !set_native_taskbar_autohide(true) {
            return false;
        }
    } else if NATIVE_PREV_STATE.load(Ordering::SeqCst) >= 0 {
        let _ = set_native_taskbar_autohide(false);
    }
    #[cfg(not(test))]
    {
        let journal_state = if enable_autohide {
            let s = NATIVE_PREV_STATE.load(Ordering::SeqCst);
            if s >= 0 { s } else { ABS_ALWAYSONTOP as i32 }
        } else {
            ABS_ALWAYSONTOP as i32
        };
        let had_vis = snap.iter().any(|&(_, v)| v);
        if !watchdog::write_recovery_journal(journal_state, had_vis) {
            set_last_takeover_error(Some("recovery_journal_write_failed".to_string()));
            if enable_autohide {
                let _ = set_native_taskbar_autohide(false);
            }
            return false;
        }
    }
    // Record snapshot and install watcher BEFORE dispatching SW_HIDE, and avoid blocking
    // the UI thread with synchronous sleep/IsWindowVisible polling (which deadlocks
    // Explorer's synchronous WM_SETTINGCHANGE(SPI_SETWORKAREA) broadcast to our windows).
    sync_tracked_native_taskbars(&snap);
    if let Ok(mut g) = NATIVE_PREV_VISIBLE.lock() {
        *g = snap;
    }
    NATIVE_HIDDEN.store(true, Ordering::SeqCst);
    install_native_taskbar_watcher();

    let mut dispatched_any = false;
    let mut primary_failed = false;
    let mut last_err = windows::Win32::Foundation::WIN32_ERROR(0);
    for h in &found {
        let ok = unsafe {
            ShowWindowAsync(*h, SW_HIDE).as_bool() || !IsWindowVisible(*h).as_bool()
        };
        if ok {
            dispatched_any = true;
        } else {
            last_err = unsafe { windows::Win32::Foundation::GetLastError() };
            if Some(*h) == primary_tray {
                primary_failed = true;
            }
        }
    }
    if !dispatched_any || primary_failed {
        set_last_takeover_error(Some(format!(
            "show_window_async_failed(gle={:?})",
            last_err
        )));
        let _ = restore_native_taskbar_inner(false);
        return false;
    }
    true
}

pub(super) fn restore_native_taskbar_inner(force_untracked: bool) -> bool {
    restore_native_taskbar_inner_ex(force_untracked, None, false, false)
}

pub fn restore_native_taskbar_shielded(shield_bottom_hwnd: Option<HWND>) -> bool {
    let _ = set_native_taskbar_autohide(false);
    let _ = unregister_appbar();
    restore_native_taskbar_inner_ex(true, shield_bottom_hwnd, shield_bottom_hwnd.is_some(), true)
}

pub fn promote_native_taskbars_topmost() {
    for hwnd in find_native_taskbars() {
        unsafe {
            if IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() {
                let _ = SetWindowPos(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                );
            }
        }
    }
}

pub(super) fn native_tray_rect_on_screen(hwnd: HWND) -> bool {
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc).is_err() } {
        return false;
    }
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w < 100 || h < 24 {
        return false;
    }
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if hmon.0.is_null() || !unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() } {
        return true;
    }
    let b = mi.rcMonitor;
    rc.right > b.left + 20 && rc.left < b.right - 20 && rc.bottom > b.top + 20 && rc.top < b.bottom - 20
}

pub(super) unsafe fn reveal_window_stage_a(hwnd: HWND, insert_after: HWND) -> u32 {
    let mut last_gle = 0u32;
    if !ShowWindowAsync(hwnd, SW_SHOW).as_bool() {
        let gle = windows::Win32::Foundation::GetLastError().0;
        if gle != 0 {
            last_gle = gle;
        }
    }
    if SetWindowPos(
        hwnd,
        insert_after,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS,
    )
    .is_err()
    {
        let gle = windows::Win32::Foundation::GetLastError().0;
        if gle != 0 {
            last_gle = gle;
        }
    }
    last_gle
}

pub(super) unsafe fn reveal_window_stage_b_sync(hwnd: HWND, insert_after: HWND) {
    if IsWindow(hwnd).as_bool() && !IsWindowVisible(hwnd).as_bool() {
        let _ = SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNA);
        }
        if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
    }
}

pub(super) fn restore_native_taskbar_inner_ex(
    force_untracked: bool,
    shield_bottom_hwnd: Option<HWND>,
    wait_for_xaml_paint: bool,
    allow_explorer_restart: bool,
) -> bool {
    NATIVE_HIDDEN.store(false, Ordering::SeqCst);
    uninstall_native_taskbar_watcher();
    let active_monitors = active_monitor_handles();
    let prev_snap: Vec<(isize, bool)> = NATIVE_PREV_VISIBLE
        .lock()
        .ok()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default()
        .into_iter()
        .filter(|&(raw, _)| {
            if raw == 0 {
                return false;
            }
            let h = HWND(raw as *mut _);
            unsafe { IsWindow(h).as_bool() && !is_stale_secondary_tray(h, &active_monitors) }
        })
        .collect();

    let primary_tray = find_explorer_shell_tray();
    let live_bars: Vec<isize> = if force_untracked {
        find_native_taskbars()
            .into_iter()
            .map(|h| h.0 as isize)
            .collect()
    } else {
        Vec::new()
    };
    let hidden_primary_raw = primary_tray
        .filter(|h| unsafe { IsWindow(*h).as_bool() && !IsWindowVisible(*h).as_bool() })
        .map(|h| h.0 as isize);
    let cached_last_tray = LAST_SHELL_TRAY.load(Ordering::SeqCst);
    let target_raws = merge_restore_targets(
        &prev_snap,
        &live_bars,
        hidden_primary_raw,
        cached_last_tray,
        force_untracked,
    );
    let targets: Vec<HWND> = target_raws
        .into_iter()
        .map(|raw| HWND(raw as *mut _))
        .filter(|&h| unsafe { IsWindow(h).as_bool() && !is_stale_secondary_tray(h, &active_monitors) })
        .collect();

    // Restore autohide state BEFORE revealing Shell_TrayWnd so Explorer lands on-screen cleanly.
    let auto_ok = set_native_taskbar_autohide(false);
    let shield = shield_bottom_hwnd.filter(|h| unsafe { !h.0.is_null() && IsWindow(*h).as_bool() });
    let mut last_gle = 0u32;

    for hwnd in &targets {
        let insert_after = shield.unwrap_or(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST);
        let gle = unsafe { reveal_window_stage_a(*hwnd, insert_after) };
        if gle != 0 {
            last_gle = gle;
        }
    }

    let mut escalated = false;
    let mut all_bars_ok = true;
    let mut unverified_raws: Vec<isize> = Vec::new();
    if !targets.is_empty() {
        let max_polls = if wait_for_xaml_paint { 15 } else { 8 };
        let sleep_ms = if wait_for_xaml_paint { 12 } else { 10 };
        for _ in 0..max_polls {
            let vis_pending = targets
                .iter()
                .any(|h| unsafe { IsWindow(*h).as_bool() && !IsWindowVisible(*h).as_bool() });
            let pos_pending = wait_for_xaml_paint
                && primary_tray
                    .filter(|h| targets.contains(h) && unsafe { IsWindow(*h).as_bool() })
                    .is_some_and(|h| !native_tray_rect_on_screen(h));
            if !vis_pending && !pos_pending {
                break;
            }
            std::thread::sleep(Duration::from_millis(sleep_ms));
        }

        // Stage B bounded synchronous escalation for bars that stayed hidden after Stage A.
        let pending_raws: Vec<isize> = targets
            .iter()
            .filter(|h| unsafe { IsWindow(**h).as_bool() && !IsWindowVisible(**h).as_bool() })
            .map(|h| h.0 as isize)
            .collect();
        if !pending_raws.is_empty() {
            escalated = true;
            let shield_raw = shield.map(|h| h.0 as isize).unwrap_or(0);
            let _ = run_bounded_appbar_op("batten-restore-reveal", 600, move || unsafe {
                let insert_after = if shield_raw != 0 && IsWindow(HWND(shield_raw as *mut _)).as_bool() {
                    HWND(shield_raw as *mut _)
                } else {
                    windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST
                };
                for raw in pending_raws {
                    reveal_window_stage_b_sync(HWND(raw as *mut _), insert_after);
                }
            });
            for _ in 0..10 {
                let still_hidden = targets
                    .iter()
                    .any(|h| unsafe { IsWindow(*h).as_bool() && !IsWindowVisible(*h).as_bool() });
                if !still_hidden {
                    break;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        }

        if wait_for_xaml_paint {
            for _ in 0..4 {
                unsafe {
                    let _ = DwmFlush();
                }
            }
        }
        for hwnd in &targets {
            if unsafe { IsWindow(*hwnd).as_bool() && !IsWindowVisible(*hwnd).as_bool() } {
                all_bars_ok = false;
                unverified_raws.push(hwnd.0 as isize);
            }
        }
    }
    if !prev_snap.is_empty() && !unverified_raws.is_empty() {
        let remaining: Vec<(isize, bool)> = prev_snap
            .into_iter()
            .filter(|(raw, was_vis)| *was_vis && unverified_raws.contains(raw))
            .collect();
        if !remaining.is_empty() {
            sync_tracked_native_taskbars(&remaining);
            if let Ok(mut g) = NATIVE_PREV_VISIBLE.lock() {
                *g = remaining;
            }
        }
    } else if all_bars_ok {
        sync_tracked_native_taskbars(&[]);
        if let Ok(mut g) = NATIVE_ORIG_RESERVED.lock() {
            *g = None;
        }
    }

    let journal_cleared = if all_bars_ok && auto_ok {
        #[cfg(not(test))]
        watchdog::clear_recovery_journal();
        true
    } else {
        false
    };

    let current_primary = primary_tray.or_else(find_explorer_shell_tray);
    let mut xaml_bridge_ok = true;
    let mut explorer_restarted = false;
    let mut new_explorer_pid = 0u32;
    let mut restart_used_token_fallback = false;
    let mut restart_skip: Option<&'static str> = None;
    let mut blank_win11 = current_primary.is_some_and(|h| unsafe {
        IsWindow(h).as_bool()
            && IsWindowVisible(h).as_bool()
            && native_taskbar_is_blank_win11(
                os_capabilities().is_win11,
                true,
                inspect_native_taskbar_ui_health(h),
            )
    });
    if blank_win11 {
        xaml_bridge_ok = false;
        if allow_explorer_restart && all_bars_ok && !cfg!(test) {
            if let Some(tray_h) = current_primary {
                let exp_pid = explorer_tray_pid(tray_h);
                if explorer_process_age_ms(exp_pid).is_some_and(|age| age < 15_000) {
                    for _ in 0..20 {
                        let h = inspect_native_taskbar_ui_health(tray_h);
                        if !native_taskbar_is_blank_win11(
                            os_capabilities().is_win11,
                            unsafe { IsWindowVisible(tray_h).as_bool() },
                            h,
                        ) {
                            blank_win11 = false;
                            xaml_bridge_ok = true;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                if blank_win11 && find_our_shell_tray().is_none() {
                    let outcome = restart_explorer_for_blank_taskbar(exp_pid);
                    explorer_restarted = outcome.restarted;
                    new_explorer_pid = outcome.new_pid;
                    restart_used_token_fallback = outcome.used_token_fallback;
                    restart_skip = outcome.skipped_reason;
                    if outcome.bridge_restored {
                        xaml_bridge_ok = true;
                    }
                }
            }
        }
    }

    #[cfg(not(test))]
    if !all_bars_ok || !auto_ok || escalated || force_untracked || !xaml_bridge_ok || explorer_restarted {
        let unverified_hex: Vec<String> =
            unverified_raws.iter().map(|r| format!("0x{:X}", r)).collect();
        crash_diag::log_restore_event(&format!(
            "force_untracked={} shield={} targets={} all_bars_ok={} auto_ok={} escalated={} last_gle={} unverified={:?} journal_cleared={} xaml_bridge={} explorer_restarted={} new_explorer_pid={} token_fallback={} restart_skip={:?}",
            force_untracked,
            shield.is_some(),
            targets.len(),
            all_bars_ok,
            auto_ok,
            escalated,
            last_gle,
            unverified_hex,
            journal_cleared,
            xaml_bridge_ok,
            explorer_restarted,
            new_explorer_pid,
            restart_used_token_fallback,
            restart_skip
        ));
    }
    #[cfg(test)]
    let _ = (
        last_gle,
        escalated,
        journal_cleared,
        allow_explorer_restart,
        xaml_bridge_ok,
        explorer_restarted,
        new_explorer_pid,
        restart_used_token_fallback,
        restart_skip,
    );

    all_bars_ok && auto_ok
}

pub fn is_appbar_registered() -> bool {
    APPBAR_HWND.load(Ordering::SeqCst) != 0
}

pub fn invalidate_appbar_registration() {
    APPBAR_HWND.store(0, Ordering::SeqCst);
    APPBAR_EXPLORER_PID.store(0, Ordering::SeqCst);
    if let Ok(mut g) = APPBAR_LAST_SPEC.lock() {
        *g = None;
    }
}

pub fn appbar_workarea_intact(edge: BarEdge, rect: RECT) -> bool {
    let thickness = if edge.is_vertical() {
        (rect.right - rect.left).max(1)
    } else {
        (rect.bottom - rect.top).max(1)
    };
    let hmon = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() } {
        return true;
    }
    match edge {
        BarEdge::Bottom => (mi.rcMonitor.bottom - mi.rcWork.bottom - thickness).abs() <= 2,
        BarEdge::Top => (mi.rcWork.top - mi.rcMonitor.top - thickness).abs() <= 2,
        BarEdge::Left => (mi.rcWork.left - mi.rcMonitor.left - thickness).abs() <= 2,
        BarEdge::Right => (mi.rcMonitor.right - mi.rcWork.right - thickness).abs() <= 2,
    }
}

pub fn register_appbar(hwnd: HWND, edge: BarEdge, rect: RECT) -> bool {
    let Some(tray) = find_explorer_shell_tray() else {
        return false;
    };
    let tray_pid = explorer_tray_pid(tray);
    let explorer_pid = if tray_pid != 0 {
        tray_pid
    } else {
        explorer_shell_pid()
    };
    let hwnd_raw = hwnd.0 as isize;
    let prev = APPBAR_HWND.load(Ordering::SeqCst);
    let prev_pid = APPBAR_EXPLORER_PID.load(Ordering::SeqCst);
    let explorer_restarted = prev_pid != 0 && explorer_pid != 0 && prev_pid != explorer_pid;
    let thickness = if edge.is_vertical() {
        (rect.right - rect.left).max(1)
    } else {
        (rect.bottom - rect.top).max(1)
    };
    let hmon = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let has_mon = unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() };
    let desired_rect = if has_mon {
        match edge {
            BarEdge::Bottom => RECT {
                left: mi.rcMonitor.left,
                top: mi.rcMonitor.bottom - thickness,
                right: mi.rcMonitor.right,
                bottom: mi.rcMonitor.bottom,
            },
            BarEdge::Top => RECT {
                left: mi.rcMonitor.left,
                top: mi.rcMonitor.top,
                right: mi.rcMonitor.right,
                bottom: mi.rcMonitor.top + thickness,
            },
            BarEdge::Left => RECT {
                left: mi.rcMonitor.left,
                top: mi.rcMonitor.top,
                right: mi.rcMonitor.left + thickness,
                bottom: mi.rcMonitor.bottom,
            },
            BarEdge::Right => RECT {
                left: mi.rcMonitor.right - thickness,
                top: mi.rcMonitor.top,
                right: mi.rcMonitor.right,
                bottom: mi.rcMonitor.bottom,
            },
        }
    } else {
        rect
    };
    let monitor_rect = mi.rcMonitor;

    if prev == hwnd_raw && prev_pid != 0 && (explorer_pid == 0 || prev_pid == explorer_pid) {
        let same_spec = APPBAR_LAST_SPEC
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|(h, e, r)| h == hwnd_raw && e == edge && r == desired_rect);
        if same_spec && (!has_mon || appbar_workarea_intact(edge, desired_rect)) {
            return true;
        }
    }

    if explorer_restarted {
        invalidate_appbar_registration();
    }
    with_proxy_aside(|| unsafe {
        if !explorer_restarted && prev != 0 && prev != hwnd_raw && !unregister_appbar_inner() {
            return false;
        }
        if find_explorer_shell_tray().is_none() || !has_reachable_explorer_shell_tray() {
            return false;
        }
        let need_new = APPBAR_HWND.load(Ordering::SeqCst) != hwnd_raw
            || prev_pid == 0
            || (explorer_pid != 0 && prev_pid != explorer_pid);
        let result = run_bounded_appbar_op("batten-appbar-register", 800, move || {
            let u_edge = match edge {
                BarEdge::Bottom => ABE_BOTTOM,
                BarEdge::Top => ABE_TOP,
                BarEdge::Left => ABE_LEFT,
                BarEdge::Right => ABE_RIGHT,
            };
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: HWND(hwnd_raw as *mut _),
                uCallbackMessage: WM_APP_BAR_CB,
                uEdge: u_edge,
                rc: desired_rect,
                lParam: LPARAM(0),
            };
            if need_new {
                if !has_reachable_explorer_shell_tray() {
                    return false;
                }
                if SHAppBarMessage(ABM_NEW, &mut abd) != 0 {
                    APPBAR_HWND.store(hwnd_raw, Ordering::SeqCst);
                    APPBAR_EXPLORER_PID.store(explorer_pid, Ordering::SeqCst);
                    if let Ok(mut g) = APPBAR_LAST_SPEC.lock() {
                        *g = None;
                    }
                } else if prev != hwnd_raw || explorer_restarted {
                    return false;
                }
            }
            if has_mon {
                abd.rc = monitor_rect;
            }
            if !has_reachable_explorer_shell_tray() {
                return false;
            }
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            if has_mon {
                if edge.is_vertical() {
                    abd.rc.top = monitor_rect.top;
                    abd.rc.bottom = monitor_rect.bottom;
                } else {
                    abd.rc.left = monitor_rect.left;
                    abd.rc.right = monitor_rect.right;
                }
            }
            match edge {
                BarEdge::Bottom => {
                    if has_mon {
                        abd.rc.bottom = monitor_rect.bottom;
                    }
                    abd.rc.top = abd.rc.bottom - thickness;
                }
                BarEdge::Top => {
                    if has_mon {
                        abd.rc.top = monitor_rect.top;
                    }
                    abd.rc.bottom = abd.rc.top + thickness;
                }
                BarEdge::Left => {
                    if has_mon {
                        abd.rc.left = monitor_rect.left;
                    }
                    abd.rc.right = abd.rc.left + thickness;
                }
                BarEdge::Right => {
                    if has_mon {
                        abd.rc.right = monitor_rect.right;
                    }
                    abd.rc.left = abd.rc.right - thickness;
                }
            }
            if !has_reachable_explorer_shell_tray() {
                return false;
            }
            SHAppBarMessage(ABM_SETPOS, &mut abd);
            true
        });
        if result != Some(true) {
            return false;
        }
        APPBAR_HWND.store(hwnd_raw, Ordering::SeqCst);
        APPBAR_EXPLORER_PID.store(explorer_pid, Ordering::SeqCst);
        if let Ok(mut g) = APPBAR_LAST_SPEC.lock() {
            *g = Some((hwnd_raw, edge, desired_rect));
        }
        true
    })
}

pub(super) unsafe fn unregister_appbar_inner() -> bool {
    let raw = APPBAR_HWND.load(Ordering::SeqCst);
    if raw == 0 || !IsWindow(HWND(raw as *mut _)).as_bool() {
        invalidate_appbar_registration();
        return true;
    }
    if !has_reachable_explorer_shell_tray() {
        return false;
    }
    let removed = run_bounded_appbar_op("batten-appbar-remove", 600, move || {
        if !has_reachable_explorer_shell_tray() {
            return false;
        }
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: HWND(raw as *mut _),
            ..Default::default()
        };
        SHAppBarMessage(ABM_REMOVE, &mut abd);
        true
    });
    // A timeout leaves the registration recorded so subsequent cleanup can retry.
    if removed != Some(true) {
        return false;
    }
    if APPBAR_HWND.compare_exchange(raw, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        APPBAR_EXPLORER_PID.store(0, Ordering::SeqCst);
        if let Ok(mut g) = APPBAR_LAST_SPEC.lock() {
            *g = None;
        }
    }
    true
}

pub fn unregister_appbar() -> bool {
    let raw = APPBAR_HWND.load(Ordering::SeqCst);
    if raw == 0 || !unsafe { IsWindow(HWND(raw as *mut _)).as_bool() } {
        invalidate_appbar_registration();
        return true;
    }
    if find_explorer_shell_tray().is_none() {
        return false;
    }
    with_proxy_aside(|| unsafe { unregister_appbar_inner() })
}

pub fn broadcast_taskbar_created() {
    unsafe {
        let name = to_wide("TaskbarCreated");
        let msg = RegisterWindowMessageW(PCWSTR(name.as_ptr()));
        if msg != 0 {
            let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn restore_explorer_state_from_watchdog(prev_state: Option<i32>) {
    let sanitized = watchdog::sanitize_autohide_state(
        prev_state.unwrap_or(ABS_ALWAYSONTOP as i32),
    );
    let _ = NATIVE_PREV_STATE.compare_exchange(-1, sanitized, Ordering::SeqCst, Ordering::SeqCst);
}

pub fn restore_native_taskbar_now_verified() -> bool {
    crate::services::notif_takeover::emergency_restore_notif_takeover();
    let _ = unregister_appbar();
    restore_native_taskbar_inner_ex(true, None, false, true)
}

pub fn restore_native_taskbar_now() {
    let _ = restore_native_taskbar_now_verified();
}

pub fn restore_native_taskbar_if_taken_over() {
    if has_active_native_takeover_state() {
        let _ = unregister_appbar();
        let _ = restore_native_taskbar_inner(false);
    }
}

pub struct NativeTaskbarGuard {
    pub(super) armed: bool,
}

impl NativeTaskbarGuard {
    pub fn new() -> Self {
        Self { armed: true }
    }

    pub fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for NativeTaskbarGuard {
    fn drop(&mut self) {
        if self.armed && has_active_native_takeover_state() {
            restore_native_taskbar_if_taken_over();
        }
    }
}

pub(super) unsafe extern "system" fn seh_restore_taskbar_filter(info: *const std::ffi::c_void) -> i32 {
    for slot in &TRACKED_NATIVE_TASKBARS {
        let raw = slot.load(Ordering::Relaxed);
        if raw != 0 {
            let _ = ShowWindowAsync(HWND(raw as *mut _), SW_SHOW);
        }
    }
    let last_tray = LAST_SHELL_TRAY.load(Ordering::Relaxed);
    if last_tray != 0 {
        let _ = ShowWindowAsync(HWND(last_tray as *mut _), SW_SHOW);
    }
    crash_diag::log_seh_exception_no_alloc(info);
    0 // EXCEPTION_CONTINUE_SEARCH
}

pub fn install_panic_restore_hook() {
    crash_diag::init_crash_log_path();
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = unregister_appbar();
        let _ = restore_native_taskbar_inner_ex(true, None, false, false);
        crash_diag::log_panic_info(info);
        prev(info);
    }));
    unsafe {
        if let Ok(hmod) = GetModuleHandleW(windows::core::w!("kernel32.dll")) {
            if let Some(p) = windows::Win32::System::LibraryLoader::GetProcAddress(
                hmod,
                windows::core::s!("SetUnhandledExceptionFilter"),
            ) {
                type FnSetUef = unsafe extern "system" fn(
                    Option<unsafe extern "system" fn(*const std::ffi::c_void) -> i32>,
                ) -> *const std::ffi::c_void;
                let set_uef: FnSetUef = std::mem::transmute(p);
                let _ = set_uef(Some(seh_restore_taskbar_filter));
            }
        }
    }
}
