use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM};
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, OpenEventW, OpenProcess, SetEvent, WaitForMultipleObjects,
    WaitForSingleObject, PROCESS_SYNCHRONIZE, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::Shell::{ABS_ALWAYSONTOP, ABS_AUTOHIDE};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetShellWindow, GetWindowThreadProcessId, SendMessageTimeoutW, SetWindowPos,
    HWND_TOPMOST, SMTO_ABORTIFHUNG, SMTO_BLOCK, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, WM_NULL,
};

use super::crash_diag;
use super::to_wide;

pub const JOURNAL_VERSION: u32 = 1;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const HANG_FAILURE_THRESHOLD: u32 = 2;
const PROBE_INTERVAL_MS: u32 = 1500;
const SEND_TIMEOUT_MS: u32 = 1500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskbarRecoveryJournal {
    pub version: u32,
    pub owner_pid: u32,
    pub prev_autohide_state: i32,
    pub had_visible_taskbars: bool,
    pub timestamp_unix: u64,
}

impl TaskbarRecoveryJournal {
    pub fn new(owner_pid: u32, prev_autohide_state: i32, had_visible_taskbars: bool) -> Self {
        let timestamp_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Self {
            version: JOURNAL_VERSION,
            owner_pid,
            prev_autohide_state: sanitize_autohide_state(prev_autohide_state),
            had_visible_taskbars,
            timestamp_unix,
        }
    }
}

pub fn sanitize_autohide_state(state: i32) -> i32 {
    state & ((ABS_AUTOHIDE | ABS_ALWAYSONTOP) as i32)
}

pub fn recovery_journal_path() -> PathBuf {
    crate::config::Config::config_dir().join("taskbar-recovery.toml")
}

pub fn write_recovery_journal_to(
    path: &Path,
    journal: &TaskbarRecoveryJournal,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut sanitized = journal.clone();
    sanitized.version = JOURNAL_VERSION;
    sanitized.prev_autohide_state = sanitize_autohide_state(sanitized.prev_autohide_state);
    let body = toml::to_string_pretty(&sanitized)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

    let tmp_name = format!(
        "{}.{}.tmp",
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("taskbar-recovery.toml"),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    {
        let mut f = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&tmp_path)?;
        if let Err(err) = f.write_all(body.as_bytes()).and_then(|_| f.sync_all()) {
            drop(f);
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
    }
    let tmp_w = to_wide(&tmp_path.to_string_lossy());
    let dst_w = to_wide(&path.to_string_lossy());
    let moved = unsafe {
        MoveFileExW(
            PCWSTR(tmp_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .is_ok()
    };
    if moved {
        return Ok(());
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

pub fn read_recovery_journal_from(path: &Path) -> Option<TaskbarRecoveryJournal> {
    let text = fs::read_to_string(path).ok()?;
    let mut journal: TaskbarRecoveryJournal = toml::from_str(&text).ok()?;
    if journal.version != JOURNAL_VERSION {
        return None;
    }
    journal.prev_autohide_state = sanitize_autohide_state(journal.prev_autohide_state);
    Some(journal)
}

pub fn remove_recovery_journal_at(path: &Path) {
    let _ = fs::remove_file(path);
}

pub fn write_recovery_journal(prev_autohide_state: i32, had_visible_taskbars: bool) -> bool {
    let pid = unsafe { GetCurrentProcessId() };
    let journal = TaskbarRecoveryJournal::new(pid, prev_autohide_state, had_visible_taskbars);
    write_recovery_journal_to(&recovery_journal_path(), &journal).is_ok()
}

pub fn read_recovery_journal() -> Option<TaskbarRecoveryJournal> {
    read_recovery_journal_from(&recovery_journal_path())
}

pub fn clear_recovery_journal() {
    remove_recovery_journal_at(&recovery_journal_path());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayHangAction {
    None,
    YieldToExplorer,
    Reclaimed,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TrayHangTracker {
    consecutive_failures: u32,
    yielded: bool,
}

impl TrayHangTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_probe(&mut self, responsive: bool) -> TrayHangAction {
        if responsive {
            self.consecutive_failures = 0;
            if self.yielded {
                self.yielded = false;
                return TrayHangAction::Reclaimed;
            }
            return TrayHangAction::None;
        }
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        if !self.yielded && self.consecutive_failures >= HANG_FAILURE_THRESHOLD {
            self.yielded = true;
            return TrayHangAction::YieldToExplorer;
        }
        TrayHangAction::None
    }
}

pub struct WatchdogHandle {
    exit_event: HANDLE,
    child_pid: u32,
}

impl WatchdogHandle {
    pub fn signal_clean_exit(&mut self) {
        if !self.exit_event.0.is_null() {
            unsafe {
                let _ = SetEvent(self.exit_event);
                let _ = CloseHandle(self.exit_event);
            }
            self.exit_event = HANDLE::default();
        }
    }

    pub fn abandon_for_recovery(&mut self) {
        if !self.exit_event.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.exit_event);
            }
            self.exit_event = HANDLE::default();
        }
    }

    #[allow(dead_code)]
    pub fn child_pid(&self) -> u32 {
        self.child_pid
    }
}

impl Drop for WatchdogHandle {
    fn drop(&mut self) {
        self.signal_clean_exit();
    }
}

pub fn spawn_watchdog() -> Option<WatchdogHandle> {
    if cfg!(test) {
        return None;
    }
    let pid = unsafe { GetCurrentProcessId() };
    let event_name = format!("Local\\BattenWatchdogExit_{pid}");
    let ev_w = to_wide(&event_name);
    let exit_event = unsafe { CreateEventW(None, true, false, PCWSTR(ev_w.as_ptr())).ok()? };
    if exit_event.0.is_null() {
        return None;
    }
    let Ok(exe) = std::env::current_exe() else {
        unsafe {
            let _ = CloseHandle(exit_event);
        }
        return None;
    };
    let child = std::process::Command::new(exe)
        .args([
            "--watchdog",
            "--parent-pid",
            &pid.to_string(),
            "--exit-event",
            &event_name,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    match child {
        Ok(c) => Some(WatchdogHandle {
            exit_event,
            child_pid: c.id(),
        }),
        Err(_) => {
            unsafe {
                let _ = CloseHandle(exit_event);
            }
            None
        }
    }
}

pub fn parse_watchdog_args(args: &[String]) -> Option<(u32, String)> {
    let mut parent_pid: Option<u32> = None;
    let mut exit_event: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--parent-pid" => {
                if let Some(v) = args.get(i + 1) {
                    parent_pid = v.parse::<u32>().ok().filter(|&p| p != 0);
                    i += 2;
                    continue;
                }
            }
            "--exit-event" => {
                if let Some(v) = args.get(i + 1).filter(|s| !s.is_empty()) {
                    exit_event = Some(v.clone());
                    i += 2;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    Some((parent_pid?, exit_event?))
}

unsafe fn find_shell_tray_for_pid(target_pid: u32) -> Option<HWND> {
    let cls = to_wide("Shell_TrayWnd");
    let mut cur = HWND::default();
    loop {
        cur = FindWindowExW(None, cur, PCWSTR(cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
        if cur.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(cur, Some(&mut pid));
        if pid == target_pid {
            return Some(cur);
        }
    }
}

unsafe fn find_explorer_shell_tray_hwnd(parent_pid: u32) -> Option<HWND> {
    let mut shell_pid = 0u32;
    let desktop = GetShellWindow();
    if !desktop.0.is_null() {
        GetWindowThreadProcessId(desktop, Some(&mut shell_pid));
    }
    let cls = to_wide("Shell_TrayWnd");
    let mut cur = HWND::default();
    let mut fallback = None;
    loop {
        cur = FindWindowExW(None, cur, PCWSTR(cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
        if cur.0.is_null() {
            return fallback;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(cur, Some(&mut pid));
        if pid == 0 || pid == parent_pid {
            continue;
        }
        if shell_pid != 0 && pid == shell_pid {
            return Some(cur);
        }
        if fallback.is_none() {
            fallback = Some(cur);
        }
    }
}

unsafe fn yield_tray_zorder_to_explorer(parent_pid: u32) -> bool {
    let Some(proxy) = find_shell_tray_for_pid(parent_pid) else {
        return false;
    };
    let Some(explorer) = find_explorer_shell_tray_hwnd(parent_pid) else {
        return false;
    };
    if proxy == explorer {
        return false;
    }
    let _ = SetWindowPos(
        explorer,
        HWND_TOPMOST,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
    );
    let _ = SetWindowPos(
        proxy,
        explorer,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
    );
    true
}

fn replay_crash_recovery(parent_pid: u32) {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
    crash_diag::init_crash_log_path();
    let journal = read_recovery_journal();
    let prev_state = journal.as_ref().map(|j| j.prev_autohide_state);
    crash_diag::log_watchdog_event(&format!(
        "parent pid={parent_pid} exited without clean signal; restoring native taskbar (journal_prev={prev_state:?})"
    ));
    super::restore_explorer_state_from_watchdog(prev_state);
    super::restore_native_taskbar_now();
    let _ = crate::taskbar::tray::TrayProxy::repopulate_native_tray();
    if com_ok {
        unsafe { CoUninitialize() };
    }
}

pub fn run_watchdog_main(args: &[String]) -> i32 {
    let Some((parent_pid, exit_event_name)) = parse_watchdog_args(args) else {
        return 2;
    };
    crash_diag::init_crash_log_path();
    let ev_w = to_wide(&exit_event_name);
    let exit_event = unsafe {
        OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(ev_w.as_ptr())).unwrap_or_default()
    };
    if exit_event.0.is_null() {
        return 2;
    }
    let parent_handle =
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid).unwrap_or_default() };
    if parent_handle.0.is_null() {
        let signaled = unsafe { WaitForSingleObject(exit_event, 0) } == WAIT_OBJECT_0;
        unsafe {
            let _ = CloseHandle(exit_event);
        }
        if !signaled {
            replay_crash_recovery(parent_pid);
        }
        return 0;
    }

    let handles = [exit_event, parent_handle];
    let mut tracker = TrayHangTracker::new();
    loop {
        let wr = unsafe { WaitForMultipleObjects(&handles, false, PROBE_INTERVAL_MS) };
        if wr == WAIT_OBJECT_0 {
            break;
        }
        if wr.0 == WAIT_OBJECT_0.0 + 1 {
            let signaled = unsafe { WaitForSingleObject(exit_event, 0) } == WAIT_OBJECT_0;
            if !signaled {
                replay_crash_recovery(parent_pid);
            }
            break;
        }
        if wr == WAIT_TIMEOUT {
            let responsive = unsafe {
                if let Some(proxy) = find_shell_tray_for_pid(parent_pid) {
                    let mut res = 0usize;
                    SendMessageTimeoutW(
                        proxy,
                        WM_NULL,
                        WPARAM(0),
                        LPARAM(0),
                        SMTO_ABORTIFHUNG | SMTO_BLOCK,
                        SEND_TIMEOUT_MS,
                        Some(&mut res),
                    )
                    .0 != 0
                } else {
                    true
                }
            };
            match tracker.record_probe(responsive) {
                TrayHangAction::YieldToExplorer => {
                    let yielded = unsafe { yield_tray_zorder_to_explorer(parent_pid) };
                    crash_diag::log_watchdog_event(&format!(
                        "parent pid={parent_pid} tray proxy unresponsive; yield_zorder={yielded}"
                    ));
                }
                TrayHangAction::Reclaimed => {
                    crash_diag::log_watchdog_event(&format!(
                        "parent pid={parent_pid} tray proxy responsive again"
                    ));
                }
                TrayHangAction::None => {}
            }
        } else {
            break;
        }
    }

    unsafe {
        let _ = CloseHandle(parent_handle);
        let _ = CloseHandle(exit_event);
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_journal_roundtrips_atomically_and_sanitizes_bits() {
        let dir = crate::test_support::TempTestDir::new("batten_journal_test");
        let path = dir.path().join("taskbar-recovery.toml");

        let dirty_state = (ABS_AUTOHIDE | ABS_ALWAYSONTOP) as i32 | 0x00F0_0000u32 as i32;
        let j = TaskbarRecoveryJournal::new(4321, dirty_state, true);
        assert_eq!(j.prev_autohide_state, (ABS_AUTOHIDE | ABS_ALWAYSONTOP) as i32);
        write_recovery_journal_to(&path, &j).expect("write journal");

        let loaded = read_recovery_journal_from(&path).expect("read journal");
        assert_eq!(loaded, j);
        assert!(!dir
            .path()
            .join(format!("taskbar-recovery.toml.{}.tmp", std::process::id()))
            .exists());

        // Corrupt version is rejected safely
        fs::write(
            &path,
            "version = 99\nowner_pid = 1\nprev_autohide_state = 2\nhad_visible_taskbars = true\ntimestamp_unix = 0\n",
        )
        .unwrap();
        assert!(read_recovery_journal_from(&path).is_none());

        remove_recovery_journal_at(&path);
        assert!(!path.exists());
    }

    #[test]
    fn tray_hang_tracker_yields_after_two_failures_and_reclaims_once_responsive() {
        let mut t = TrayHangTracker::new();
        assert_eq!(t.record_probe(true), TrayHangAction::None);
        assert_eq!(t.record_probe(false), TrayHangAction::None);
        assert_eq!(t.record_probe(false), TrayHangAction::YieldToExplorer);
        // Repeated failures while yielded do not spam YieldToExplorer
        assert_eq!(t.record_probe(false), TrayHangAction::None);
        assert_eq!(t.record_probe(true), TrayHangAction::Reclaimed);
        assert_eq!(t.record_probe(true), TrayHangAction::None);
    }

    #[test]
    fn parse_watchdog_args_validates_required_flags() {
        let ok = vec![
            "batten.exe".into(),
            "--watchdog".into(),
            "--parent-pid".into(),
            "12345".into(),
            "--exit-event".into(),
            "Local\\BattenWatchdogExit_12345".into(),
        ];
        assert_eq!(
            parse_watchdog_args(&ok),
            Some((12345, "Local\\BattenWatchdogExit_12345".to_string()))
        );
        let bad = vec!["--watchdog".into(), "--parent-pid".into(), "0".into()];
        assert_eq!(parse_watchdog_args(&bad), None);
    }

    #[test]
    fn abandon_for_recovery_leaves_exit_event_unsignaled_after_drop() {
        use windows::Win32::Foundation::WAIT_TIMEOUT;
        let pid = unsafe { GetCurrentProcessId() };
        let event_name = format!("Local\\BattenWatchdogTestAbandon_{pid}_{}", std::process::id());
        let ev_w = to_wide(&event_name);
        let ev_handle = unsafe {
            CreateEventW(None, true, false, PCWSTR(ev_w.as_ptr())).expect("create test event")
        };
        let observer = unsafe {
            OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(ev_w.as_ptr()))
                .expect("open observer event")
        };
        let mut wh = WatchdogHandle {
            exit_event: ev_handle,
            child_pid: 0,
        };
        wh.abandon_for_recovery();
        drop(wh);
        let wait_res = unsafe { WaitForSingleObject(observer, 0) };
        unsafe {
            let _ = CloseHandle(observer);
        }
        assert_eq!(wait_res, WAIT_TIMEOUT);
    }
}
